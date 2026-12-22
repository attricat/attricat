//! Two-step login: a time-based one-time password from an authenticator app
//! (TOTP, RFC 6238) after the password, or a one-time recovery code instead.
//! It belongs to the account, so it applies to password sign-in to every one
//! of its workspaces; a workspace's owners can require it of their members.

use std::sync::OnceLock;

use chrono::{DateTime, Utc};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError,
    sealing::{SEALING_KEY_BYTES, open, seal},
};
use crate::account::SessionDigest;

/// Seconds each code is valid for; authenticator apps assume 30.
pub const TOTP_PERIOD_SECONDS: i64 = 30;
/// Digits in a code; authenticator apps assume 6.
pub const TOTP_DIGITS: usize = 6;
const TOTP_MODULUS: u32 = 1_000_000;
/// Time steps either side of now a code is still accepted from, for a phone
/// whose clock drifts and a person who types slowly.
const TOTP_ALLOWED_DRIFT_STEPS: i64 = 1;
/// 160 bits, the HMAC-SHA1 block the RFC recommends.
const TOTP_SECRET_BYTES: usize = 20;
/// The issuer authenticator apps list the account under.
const TOTP_ISSUER: &str = "Attricat";
/// Recovery codes issued at once.
pub const RECOVERY_CODE_COUNT: usize = 10;
/// Characters in a recovery code: 80 random bits.
const RECOVERY_CODE_CHARS: usize = 16;
/// Characters between hyphens in a recovery code as shown.
const RECOVERY_CODE_GROUP_CHARS: usize = 4;
/// Crockford's base32 in lowercase: no i, l, o or u, so no symbol can be
/// mistaken for another.
const RECOVERY_CODE_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

const ENABLED_ACTION: &str = "auth.two_step.enable";
const DISABLED_ACTION: &str = "auth.two_step.disable";
const RECOVERY_CODES_ACTION: &str = "auth.two_step.recovery_codes.regenerate";
const REQUIREMENT_ACTION: &str = "workspace.two_step_requirement.update";
const RESET_ACTION: &str = "auth.two_step.reset";

static CREDENTIAL_KEY: OnceLock<[u8; SEALING_KEY_BYTES]> = OnceLock::new();

/// Installs the process-wide key that encrypts authenticator secrets
/// (`two_step_credential_key`). Later calls are ignored.
pub fn use_two_step_credential_key(key: [u8; SEALING_KEY_BYTES]) {
    let _ = CREDENTIAL_KEY.set(key);
}

/// Whether this deployment can offer two-step login.
pub fn two_step_available() -> bool {
    CREDENTIAL_KEY.get().is_some()
}

fn credential_key() -> Result<&'static [u8; SEALING_KEY_BYTES], RepositoryError> {
    CREDENTIAL_KEY
        .get()
        .ok_or(RepositoryError::TwoStepUnavailable)
}

fn secret_context(user_id: Uuid) -> String {
    format!("attricat.two_step:{user_id}:totp_secret")
}

attricat_domain::code_enum! {
    /// How a two-step code was proven.
    pub enum TwoStepMethod (UnknownTwoStepMethod: "two-step method") {
        Totp => "totp",
        RecoveryCode => "recovery_code",
    }
}

/// How [`AttricatRepository::two_step_enabled_on`] locks the credential row.
#[derive(Clone, Copy)]
enum CredentialLock {
    Share,
    Update,
}

/// A new authenticator secret, shown once so the person can add it to an app.
pub struct TotpEnrolment {
    /// The secret in base32, for typing into an app.
    pub secret: String,
    /// The `otpauth://` URI a QR code carries.
    pub uri: String,
}

/// The account's two-step login, as its owner sees it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TwoStepStatus {
    pub enabled: bool,
    pub recovery_codes_remaining: i64,
    /// A workspace the account is an active member of requires it, so it
    /// cannot be turned off.
    pub required: bool,
}

/// A workspace's requirement, as its owners see it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TwoStepRequirement {
    pub required: bool,
    /// Active members who have not turned on two-step login.
    pub members_without_two_step: i64,
}

fn random_bytes<const N: usize>() -> Result<[u8; N], RepositoryError> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| RepositoryError::TwoStepUnavailable)?;
    Ok(bytes)
}

/// RFC 4648 base32 without padding, as authenticator apps expect.
fn base32(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(char::from(
                BASE32_ALPHABET[((buffer >> bits) & 0x1f) as usize],
            ));
        }
    }
    if bits > 0 {
        output.push(char::from(
            BASE32_ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize],
        ));
    }
    output
}

fn base32_decode(value: &str) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(value.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for character in value.bytes() {
        let index = BASE32_ALPHABET.iter().position(|&c| c == character)? as u32;
        buffer = (buffer << 5) | index;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(output)
}

/// The code for one time step (RFC 4226 with the RFC 6238 counter).
fn totp_code(secret: &[u8], step: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let digest = hmac::sign(&key, &step.to_be_bytes());
    let digest = digest.as_ref();
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let binary = u32::from_be_bytes([
        digest[offset] & 0x7f,
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]);
    format!("{:0width$}", binary % TOTP_MODULUS, width = TOTP_DIGITS)
}

fn time_step(at: DateTime<Utc>) -> i64 {
    at.timestamp().div_euclid(TOTP_PERIOD_SECONDS)
}

/// The time step whose code `code` is, within the allowed drift of `now`
/// and after `last_used_step`, so no code is accepted twice.
fn matching_step(
    secret: &[u8],
    code: &str,
    now: DateTime<Utc>,
    last_used_step: Option<i64>,
) -> Option<i64> {
    let current = time_step(now);
    (current - TOTP_ALLOWED_DRIFT_STEPS..=current + TOTP_ALLOWED_DRIFT_STEPS)
        .filter(|step| last_used_step.is_none_or(|last| *step > last))
        .find(|step| totp_code(secret, *step) == code)
}

/// The authenticator code for a base32 secret at a time, as an authenticator
/// app shows it. The API never needs it; clients and tests that stand in for
/// an app do.
pub fn totp_code_for(secret: &str, at: DateTime<Utc>) -> Option<String> {
    base32_decode(secret).map(|secret| totp_code(&secret, time_step(at)))
}

/// Whether `code` has the shape of an authenticator code rather than a
/// recovery code.
pub fn is_totp_code(code: &str) -> bool {
    code.len() == TOTP_DIGITS && code.bytes().all(|byte| byte.is_ascii_digit())
}

/// A recovery code as stored: without separators or case.
fn normalized_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

fn recovery_code_digest(code: &str) -> Vec<u8> {
    Sha256::digest(normalized_recovery_code(code).as_bytes()).to_vec()
}

fn new_recovery_code() -> Result<String, RepositoryError> {
    let bytes = random_bytes::<RECOVERY_CODE_CHARS>()?;
    let mut code = String::with_capacity(RECOVERY_CODE_CHARS + RECOVERY_CODE_CHARS / 4);
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 && index % RECOVERY_CODE_GROUP_CHARS == 0 {
            code.push('-');
        }
        // 32 symbols divide 256 evenly, so every symbol is equally likely.
        code.push(char::from(
            RECOVERY_CODE_ALPHABET[usize::from(*byte) % RECOVERY_CODE_ALPHABET.len()],
        ));
    }
    Ok(code)
}

/// The `otpauth://` URI for an account's secret.
fn enrolment_uri(email: &str, secret: &str) -> String {
    // The label is `issuer:account`; apps read a literal colon most widely.
    let account = url::form_urlencoded::byte_serialize(email.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    format!(
        "otpauth://totp/{TOTP_ISSUER}:{account}?secret={secret}&issuer={TOTP_ISSUER}&algorithm=SHA1&digits={TOTP_DIGITS}&period={TOTP_PERIOD_SECONDS}"
    )
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Whether the account has a confirmed authenticator.
    pub async fn two_step_enabled(&self, user_id: Uuid) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM user_totp_credentials WHERE user_id = $1 AND confirmed_at IS NOT NULL)",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Whether the account has a confirmed authenticator, read in the
    /// caller's transaction with its credential row locked: shared for a
    /// check that only relies on it, exclusive for one that goes on to change
    /// it, so two such changes cannot both hold a shared lock and deadlock.
    async fn two_step_enabled_on(
        tx: &mut Transaction<'_, Postgres>,
        user_id: Uuid,
        lock: CredentialLock,
    ) -> Result<bool, RepositoryError> {
        let query = match lock {
            CredentialLock::Share => {
                "SELECT confirmed_at IS NOT NULL FROM user_totp_credentials WHERE user_id = $1 FOR SHARE"
            }
            CredentialLock::Update => {
                "SELECT confirmed_at IS NOT NULL FROM user_totp_credentials WHERE user_id = $1 FOR UPDATE"
            }
        };
        let confirmed: Option<bool> = sqlx::query_scalar(query)
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await?;
        Ok(confirmed.unwrap_or(false))
    }

    /// Whether a live browser session's workspace requires two-step login
    /// and the session, a password one, has not passed it.
    pub async fn session_two_step_pending(
        &self,
        session: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: the secret session digest selects the session and so its workspace
            "SELECT EXISTS (SELECT 1 FROM browser_sessions s JOIN workspaces w ON w.id = s.workspace_id WHERE s.session_digest = $1 AND w.two_step_required AND s.auth_method = $2 AND s.two_step_verified_at IS NULL)",
        )
        .bind(session.as_ref())
        .bind(attricat_domain::states::SessionAuthMethod::LocalPassword.as_str())
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn two_step_status(&self, user_id: Uuid) -> Result<TwoStepStatus, RepositoryError> {
        let (enabled, recovery_codes_remaining, required): (bool, i64, bool) = sqlx::query_as(
            // no-workspace-filter: two-step login belongs to the account, so this asks whether any workspace of the account requires it
            "SELECT EXISTS (SELECT 1 FROM user_totp_credentials WHERE user_id = $1 AND confirmed_at IS NOT NULL), \
                    (SELECT count(*) FROM user_recovery_codes WHERE user_id = $1 AND used_at IS NULL), \
                    EXISTS (SELECT 1 FROM workspace_memberships m JOIN workspaces w ON w.id = m.workspace_id WHERE m.user_id = $1 AND m.state = 'active' AND w.deleted_at IS NULL AND w.two_step_required)",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(TwoStepStatus {
            enabled,
            recovery_codes_remaining,
            required,
        })
    }

    /// Records that this session passed the second step, for a session that
    /// began before the account had one and a workspace now requires it.
    pub async fn verify_session_two_step(
        &self,
        session: &SessionDigest,
        user_id: Uuid,
        code: &str,
    ) -> Result<TwoStepMethod, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let method = Self::verify_two_step_code_on(&mut tx, user_id, code)
            .await?
            .ok_or(RepositoryError::TwoStepCodeInvalid)?;
        Self::mark_session_two_step_on(&mut tx, session, user_id).await?;
        tx.commit().await?;
        Ok(method)
    }

    async fn mark_session_two_step_on(
        tx: &mut Transaction<'_, Postgres>,
        session: &SessionDigest,
        user_id: Uuid,
    ) -> Result<(), RepositoryError> {
        // no-workspace-filter: the secret session digest selects the session and so its workspace
        sqlx::query("UPDATE browser_sessions SET two_step_verified_at = clock_timestamp() WHERE session_digest = $1 AND user_id = $2 AND revoked_at IS NULL AND two_step_verified_at IS NULL")
            .bind(session.as_ref())
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Checks a code for the account in the caller's transaction: an
    /// authenticator code, which is then spent with every earlier one, or an
    /// unused recovery code, which is then used up. Only a confirmed
    /// authenticator counts.
    pub(super) async fn verify_two_step_code_on(
        tx: &mut Transaction<'_, Postgres>,
        user_id: Uuid,
        code: &str,
    ) -> Result<Option<TwoStepMethod>, RepositoryError> {
        let code = code.trim();
        let row: Option<(Vec<u8>, Option<i64>)> = sqlx::query_as(
            "SELECT secret_ciphertext, last_used_step FROM user_totp_credentials WHERE user_id = $1 AND confirmed_at IS NOT NULL FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((ciphertext, last_used_step)) = row else {
            return Ok(None);
        };
        if is_totp_code(code) {
            let secret = Self::open_totp_secret(user_id, &ciphertext)?;
            let Some(step) = matching_step(&secret, code, Utc::now(), last_used_step) else {
                return Ok(None);
            };
            sqlx::query("UPDATE user_totp_credentials SET last_used_step = $2, updated_at = clock_timestamp() WHERE user_id = $1")
                .bind(user_id)
                .bind(step)
                .execute(&mut **tx)
                .await?;
            return Ok(Some(TwoStepMethod::Totp));
        }
        let used = sqlx::query("UPDATE user_recovery_codes SET used_at = clock_timestamp() WHERE user_id = $1 AND code_digest = $2 AND used_at IS NULL")
            .bind(user_id)
            .bind(recovery_code_digest(code))
            .execute(&mut **tx)
            .await?
            .rows_affected()
            == 1;
        Ok(used.then_some(TwoStepMethod::RecoveryCode))
    }

    fn open_totp_secret(user_id: Uuid, ciphertext: &[u8]) -> Result<Vec<u8>, RepositoryError> {
        open(credential_key()?, &secret_context(user_id), ciphertext)
            .and_then(|secret| base32_decode(&secret))
            .ok_or(RepositoryError::TwoStepUnavailable)
    }

    /// Replaces the account's recovery codes in the caller's transaction and
    /// returns them, the only time they are readable.
    async fn issue_recovery_codes_on(
        tx: &mut Transaction<'_, Postgres>,
        user_id: Uuid,
    ) -> Result<Vec<String>, RepositoryError> {
        sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
        let mut codes = Vec::with_capacity(RECOVERY_CODE_COUNT);
        for _ in 0..RECOVERY_CODE_COUNT {
            let code = new_recovery_code()?;
            sqlx::query(
                "INSERT INTO user_recovery_codes (id, user_id, code_digest) VALUES ($1, $2, $3)",
            )
            .bind(Uuid::new_v4())
            .bind(user_id)
            .bind(recovery_code_digest(&code))
            .execute(&mut **tx)
            .await?;
            codes.push(code);
        }
        Ok(codes)
    }
}

impl AttricatRepository {
    /// Starts adding an authenticator: a new secret that signs nobody in
    /// until a code from it is confirmed. A second start replaces the first.
    pub async fn begin_totp_enrolment(
        &self,
        user_id: Uuid,
    ) -> Result<TotpEnrolment, RepositoryError> {
        let key = credential_key()?;
        let secret = base32(&random_bytes::<TOTP_SECRET_BYTES>()?);
        let ciphertext = seal(key, &secret_context(user_id), &secret)
            .ok_or(RepositoryError::TwoStepUnavailable)?;
        let mut tx = self.pool.begin().await?;
        let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
        let replaced = sqlx::query("INSERT INTO user_totp_credentials (user_id, secret_ciphertext) VALUES ($1, $2) ON CONFLICT (user_id) DO UPDATE SET secret_ciphertext = EXCLUDED.secret_ciphertext, last_used_step = NULL, updated_at = clock_timestamp() WHERE user_totp_credentials.confirmed_at IS NULL")
            .bind(user_id)
            .bind(&ciphertext)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if replaced != 1 {
            return Err(RepositoryError::TwoStepAlreadyEnabled);
        }
        tx.commit().await?;
        Ok(TotpEnrolment {
            uri: enrolment_uri(&email, &secret),
            secret,
        })
    }

    /// Turns two-step login on once the person proves the authenticator
    /// works, and returns the first recovery codes. The session that did it
    /// counts as having passed the second step.
    pub async fn confirm_totp_enrolment(
        &self,
        user_id: Uuid,
        code: &str,
        session: Option<&SessionDigest>,
    ) -> Result<Vec<String>, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let row: Option<(Vec<u8>, Option<DateTime<Utc>>)> = sqlx::query_as(
            "SELECT secret_ciphertext, confirmed_at FROM user_totp_credentials WHERE user_id = $1 FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((ciphertext, confirmed_at)) = row else {
            return Err(RepositoryError::TwoStepNotEnabled);
        };
        if confirmed_at.is_some() {
            return Err(RepositoryError::TwoStepAlreadyEnabled);
        }
        let secret = Self::open_totp_secret(user_id, &ciphertext)?;
        let code = code.trim();
        let step = is_totp_code(code)
            .then(|| matching_step(&secret, code, Utc::now(), None))
            .flatten()
            .ok_or(RepositoryError::TwoStepCodeInvalid)?;
        sqlx::query("UPDATE user_totp_credentials SET confirmed_at = clock_timestamp(), last_used_step = $2, updated_at = clock_timestamp() WHERE user_id = $1")
            .bind(user_id)
            .bind(step)
            .execute(&mut *tx)
            .await?;
        let codes = Self::issue_recovery_codes_on(&mut tx, user_id).await?;
        if let Some(session) = session {
            Self::mark_session_two_step_on(&mut tx, session, user_id).await?;
        }
        self.with_workspace_audit_action(
            ENABLED_ACTION,
            json!({ "type": "user", "id": user_id }),
            json!({}),
        )
        .commit_mutation(tx)
        .await?;
        Ok(codes)
    }

    /// Replaces the recovery codes, for someone who proves a current code.
    pub async fn regenerate_recovery_codes(
        &self,
        user_id: Uuid,
        code: &str,
    ) -> Result<Vec<String>, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        if !Self::two_step_enabled_on(&mut tx, user_id, CredentialLock::Update).await? {
            return Err(RepositoryError::TwoStepNotEnabled);
        }
        let method = Self::verify_two_step_code_on(&mut tx, user_id, code)
            .await?
            .ok_or(RepositoryError::TwoStepCodeInvalid)?;
        let codes = Self::issue_recovery_codes_on(&mut tx, user_id).await?;
        self.with_workspace_audit_action(
            RECOVERY_CODES_ACTION,
            json!({ "type": "user", "id": user_id }),
            json!({ "two_step_method": method.as_str() }),
        )
        .commit_mutation(tx)
        .await?;
        Ok(codes)
    }

    /// Turns two-step login off, for someone who proves a current code,
    /// unless a workspace the account belongs to requires it.
    pub async fn disable_two_step(&self, user_id: Uuid, code: &str) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // Owners turning the requirement on lock the workspace first, then
        // the owner's credential, so this takes the same order: a share lock
        // on every workspace of the account, whether it requires two-step
        // login or not, waits for a requirement being turned on and holds
        // one off until this commits.
        let requirements: Vec<bool> = sqlx::query_scalar(
            // no-workspace-filter: two-step login belongs to the account, so this asks whether any workspace of the account requires it
            "SELECT w.two_step_required FROM workspace_memberships m JOIN workspaces w ON w.id = m.workspace_id WHERE m.user_id = $1 AND m.state = 'active' AND w.deleted_at IS NULL ORDER BY w.id FOR SHARE OF w",
        )
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await?;
        if !Self::two_step_enabled_on(&mut tx, user_id, CredentialLock::Update).await? {
            return Err(RepositoryError::TwoStepNotEnabled);
        }
        if requirements.into_iter().any(|required| required) {
            return Err(RepositoryError::TwoStepRequired);
        }
        let method = Self::verify_two_step_code_on(&mut tx, user_id, code)
            .await?
            .ok_or(RepositoryError::TwoStepCodeInvalid)?;
        sqlx::query("DELETE FROM user_totp_credentials WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        self.with_workspace_audit_action(
            DISABLED_ACTION,
            json!({ "type": "user", "id": user_id }),
            json!({ "two_step_method": method.as_str() }),
        )
        .commit_mutation(tx)
        .await
    }

    /// Removes a member's two-step login for the operator, for someone who
    /// lost both their app and their recovery codes. It belongs to the
    /// account, so this changes every workspace it is in.
    pub async fn reset_member_two_step(&self, user_id: Uuid) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspace_memberships WHERE workspace_id = $1 AND user_id = $2)",
        )
        .bind(self.workspace_id())
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
        if !member {
            return Err(RepositoryError::NotFound("member"));
        }
        let removed = sqlx::query("DELETE FROM user_totp_credentials WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if removed == 0 {
            return Err(RepositoryError::TwoStepNotEnabled);
        }
        sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        self.with_workspace_audit_action(
            RESET_ACTION,
            json!({ "type": "user", "id": user_id }),
            super::operator_workspaces::operator_metadata(json!({})),
        )
        .commit_mutation(tx)
        .await
    }

    pub async fn two_step_requirement(&self) -> Result<TwoStepRequirement, RepositoryError> {
        let (required, members_without_two_step): (bool, i64) = sqlx::query_as(
            "SELECT w.two_step_required, (SELECT count(*) FROM workspace_memberships m JOIN users u ON u.id = m.user_id WHERE m.workspace_id = $1 AND m.state = 'active' AND u.kind = 'person' AND NOT EXISTS (SELECT 1 FROM user_totp_credentials t WHERE t.user_id = m.user_id AND t.confirmed_at IS NOT NULL)) FROM workspaces w WHERE w.id = $1 AND w.deleted_at IS NULL",
        )
        .bind(self.workspace_id())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("workspace"))?;
        Ok(TwoStepRequirement {
            required,
            members_without_two_step,
        })
    }

    /// Requires two-step login of every member who signs in with a password,
    /// or stops requiring it. Only an active owner may, and only one who uses
    /// it already may turn it on, so they keep their own access.
    pub async fn set_two_step_requirement(
        &self,
        actor_id: Uuid,
        required: bool,
    ) -> Result<TwoStepRequirement, RepositoryError> {
        let workspace_id = self.workspace_id();
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_for_session_on(&mut tx, workspace_id).await?;
        if !Self::active_owner_on(&mut tx, actor_id, workspace_id).await? {
            return Err(RepositoryError::ActorNotAuthorized);
        }
        if required && !Self::two_step_enabled_on(&mut tx, actor_id, CredentialLock::Share).await? {
            return Err(RepositoryError::TwoStepNotEnabled);
        }
        let previous: bool =
            sqlx::query_scalar("SELECT two_step_required FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?;
        sqlx::query("UPDATE workspaces SET two_step_required = $2, updated_at = clock_timestamp() WHERE id = $1")
            .bind(workspace_id)
            .bind(required)
            .execute(&mut *tx)
            .await?;
        if previous != required {
            self.with_workspace_audit_action(
                REQUIREMENT_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                json!({ "previous": previous, "required": required }),
            )
            .commit_mutation(tx)
            .await?;
        } else {
            tx.commit().await?;
        }
        self.two_step_requirement().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The RFC 6238 appendix B secret, as ASCII.
    const RFC_SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn codes_match_the_rfc_6238_test_vectors() {
        // The RFC lists eight digits; six are the last six of those.
        for (seconds, eight_digits) in [
            (59, "94287082"),
            (1_111_111_109, "07081804"),
            (1_111_111_111, "14050471"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
            (20_000_000_000, "65353130"),
        ] {
            let at = DateTime::from_timestamp(seconds, 0).unwrap();
            assert_eq!(
                totp_code(RFC_SECRET, time_step(at)),
                eight_digits[2..],
                "{seconds}"
            );
        }
    }

    #[test]
    fn a_code_is_accepted_within_one_step_and_never_twice() {
        let now = DateTime::from_timestamp(1_111_111_111, 0).unwrap();
        let step = time_step(now);
        for offset in [-1, 0, 1] {
            let code = totp_code(RFC_SECRET, step + offset);
            assert_eq!(
                matching_step(RFC_SECRET, &code, now, None),
                Some(step + offset)
            );
            assert_eq!(
                matching_step(RFC_SECRET, &code, now, Some(step + offset)),
                None
            );
        }
        let stale = totp_code(RFC_SECRET, step - 2);
        assert_eq!(matching_step(RFC_SECRET, &stale, now, None), None);
        let early = totp_code(RFC_SECRET, step + 2);
        assert_eq!(matching_step(RFC_SECRET, &early, now, None), None);
        // An earlier code than the last one used is refused too.
        let previous = totp_code(RFC_SECRET, step - 1);
        assert_eq!(matching_step(RFC_SECRET, &previous, now, Some(step)), None);
    }

    #[test]
    fn base32_round_trips_and_matches_rfc_4648() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32_decode("MZXW6YTBOI").unwrap(), b"foobar");
        let secret = [0xa5; TOTP_SECRET_BYTES];
        assert_eq!(base32_decode(&base32(&secret)).unwrap(), secret);
        assert!(base32_decode("not base32!").is_none());
    }

    #[test]
    fn recovery_codes_are_grouped_and_compared_without_case_or_separators() {
        let code = new_recovery_code().unwrap();
        assert_eq!(code.len(), RECOVERY_CODE_CHARS + 3);
        assert_eq!(code.matches('-').count(), 3);
        assert!(!is_totp_code(&code));
        assert_eq!(
            recovery_code_digest(&code),
            recovery_code_digest(&format!(" {} ", code.to_uppercase().replace('-', " ")))
        );
        assert_ne!(new_recovery_code().unwrap(), code);
    }

    #[test]
    fn the_enrolment_uri_names_the_issuer_and_account() {
        assert_eq!(
            enrolment_uri("ada+x@example.test", "ABC"),
            "otpauth://totp/Attricat:ada%2Bx%40example.test?secret=ABC&issuer=Attricat&algorithm=SHA1&digits=6&period=30"
        );
    }
}
