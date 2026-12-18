use chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, Postgres, Row, Transaction};
use uuid::Uuid;

use attricat_domain::{
    constants::SESSION_MAX_AGE_HOURS,
    states::{SessionAuthMethod, UserState},
};

use crate::account::{ActionTokenDigest, LifecycleActionPurpose, PasswordHash, SessionDigest};

use crate::{
    activity_metrics::RateLimiterKind,
    constants::{
        CLIENT_LOGIN_FAILURES_PER_WINDOW, LOGIN_ATTEMPTS_PER_WINDOW,
        MAX_SIGN_IN_DEVICES_PER_ACCOUNT, TWO_STEP_FAILURES_PER_WINDOW,
    },
};

use super::{AttricatRepository, RepositoryError, oidc_sign_in::NewOidcSession, stored_code};

/// The `NotFound` subject of a password change whose proven credential was
/// changed by another request first, unlike a membership or workspace that
/// is gone.
pub const STALE_PASSWORD_CREDENTIAL: &str = "active credential";

/// Sign-on starts per client in a window. A whole office can share one address,
/// so this only stops a flood from pushing out other people's sign-ins.
const OIDC_START_ATTEMPTS_PER_WINDOW: i32 = 300;
/// Workspace lookups per client in a window.
const WORKSPACE_DISCOVERY_ATTEMPTS_PER_WINDOW: i32 = 20;
/// Password-reset requests per key in a window.
const PASSWORD_RESET_ATTEMPTS_PER_WINDOW: i32 = 5;

/// A table of per-key attempt counters in 15-minute windows, which
/// `purge_rate_limit_windows_batch` empties of ended windows.
#[derive(Clone, Copy)]
enum RateLimitTable {
    Login,
    PasswordReset,
    /// Workspace discovery and single sign-on starts, kept apart by key.
    WorkspaceDiscovery,
}

impl RateLimitTable {
    /// The table and its counter column.
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Login => ("browser_login_rate_limits", "failures"),
            Self::PasswordReset => ("password_reset_rate_limits", "attempts"),
            Self::WorkspaceDiscovery => ("workspace_discovery_rate_limits", "attempts"),
        }
    }
}

/// Passes a limiter's decision through, counting a rejection.
fn admitted(allowed: bool, limiter: RateLimiterKind) -> bool {
    if !allowed {
        limiter.rejected();
    }
    allowed
}

pub struct LocalLoginCredential {
    pub user_id: Uuid,
    pub password_hash: PasswordHash,
    pub active: bool,
    pub email_verified: bool,
    pub security_version: i32,
    pub credential_version: i32,
}

/// The account versions a password was proven against, which a session
/// issued for it depends on.
pub trait PasswordProof {
    /// The user, its security version and its credential version.
    fn proven_versions(&self) -> (Uuid, i32, i32);
}

impl PasswordProof for LocalLoginCredential {
    fn proven_versions(&self) -> (Uuid, i32, i32) {
        (self.user_id, self.security_version, self.credential_version)
    }
}

/// A new password session's secrets and lifetime.
pub struct NewPasswordSession<'a> {
    pub session: &'a SessionDigest,
    pub csrf: &'a SessionDigest,
    pub expires_at: DateTime<Utc>,
    /// The sign-in proved a two-step code too.
    pub two_step_verified: bool,
}

pub struct ValidBrowserSession {
    pub user_id: Uuid,
    pub workspace_id: Uuid,
    pub csrf_digest: SessionDigest,
    /// The session's workspace is not deleted. With the validated user and
    /// membership this is exactly `is_active_principal`, so callers need no
    /// second round trip; a deleted workspace still authenticates and is
    /// rejected as forbidden.
    pub workspace_active: bool,
    /// The operator suspended the session's workspace.
    pub workspace_suspended: bool,
    /// The session workspace's cache generations.
    pub generations: super::WorkspaceGenerations,
    /// The workspace requires two-step login and this password session has
    /// not passed it, so it may only set it up or prove it.
    pub two_step_pending: bool,
}

pub struct DiscoveredWorkspace {
    pub id: Uuid,
    pub login_identifier: String,
    pub name: String,
    /// Nobody can sign in while the operator has it suspended.
    pub suspended: bool,
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    pub async fn discover_workspace(
        &self,
        login_identifier: &str,
    ) -> Result<Option<DiscoveredWorkspace>, RepositoryError> {
        let row = sqlx::query("SELECT id, login_identifier, name, suspended_at IS NOT NULL AS suspended FROM workspaces WHERE login_identifier = lower(btrim($1)) AND deleted_at IS NULL")
            .bind(login_identifier)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| {
            Ok::<DiscoveredWorkspace, sqlx::Error>(DiscoveredWorkspace {
                id: row.try_get("id")?,
                login_identifier: row.try_get("login_identifier")?,
                name: row.try_get("name")?,
                suspended: row.try_get("suspended")?,
            })
        })
        .transpose()
        .map_err(RepositoryError::from)
    }

    pub async fn workspace_login_identifier(
        &self,
        workspace_id: Uuid,
    ) -> Result<String, RepositoryError> {
        Ok(
            sqlx::query_scalar("SELECT login_identifier FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// The display name people see for the workspace.
    pub async fn workspace_name(&self, workspace_id: Uuid) -> Result<String, RepositoryError> {
        Ok(
            sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Counts one attempt by `key` and returns how many its current window
    /// holds, starting a new window when the last one has ended.
    async fn count_attempt(
        &self,
        table: RateLimitTable,
        key: &SessionDigest,
    ) -> Result<i32, RepositoryError> {
        let (table, counter) = table.names();
        let sql = format!(
            "INSERT INTO {table} AS l (key_digest, window_started_at, {counter}) VALUES ($1, clock_timestamp(), 1) ON CONFLICT (key_digest) DO UPDATE SET {counter} = CASE WHEN l.window_started_at <= clock_timestamp() - interval '15 minutes' THEN 1 ELSE l.{counter} + 1 END, window_started_at = CASE WHEN l.window_started_at <= clock_timestamp() - interval '15 minutes' THEN clock_timestamp() ELSE l.window_started_at END RETURNING {counter}"
        );
        let mut tx = self.pool.begin().await?;
        let attempts = sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(key.as_ref())
            .fetch_one(&mut *tx)
            .await?;
        self.commit_mutation(tx).await?;
        Ok(attempts)
    }

    pub async fn reserve_workspace_discovery_attempt(
        &self,
        key: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        let attempts = self
            .count_attempt(RateLimitTable::WorkspaceDiscovery, key)
            .await?;
        Ok(admitted(
            attempts <= WORKSPACE_DISCOVERY_ATTEMPTS_PER_WINDOW,
            RateLimiterKind::WorkspaceDiscovery,
        ))
    }

    /// Counts a single sign-on start from one client, in the window that
    /// workspace discovery uses; `key` keeps the two apart.
    pub async fn reserve_oidc_start_attempt(
        &self,
        key: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        let attempts = self
            .count_attempt(RateLimitTable::WorkspaceDiscovery, key)
            .await?;
        Ok(admitted(
            attempts <= OIDC_START_ATTEMPTS_PER_WINDOW,
            RateLimiterKind::OidcStart,
        ))
    }

    pub async fn reserve_password_reset_attempt(
        &self,
        key: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        let attempts = self
            .count_attempt(RateLimitTable::PasswordReset, key)
            .await?;
        Ok(admitted(
            attempts <= PASSWORD_RESET_ATTEMPTS_PER_WINDOW,
            RateLimiterKind::PasswordReset,
        ))
    }

    pub async fn local_login_credential(
        &self,
        email: &str,
    ) -> Result<Option<LocalLoginCredential>, RepositoryError> {
        let row = sqlx::query(
            "SELECT credential.user_id, credential.password_hash, user_account.state AS user_state, user_account.email_verified_at, user_account.security_version, credential.credential_version FROM local_password_credentials credential JOIN users user_account ON user_account.id = credential.user_id WHERE user_account.email = lower(btrim($1)) AND user_account.kind = 'person'",
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| {
            Ok::<LocalLoginCredential, RepositoryError>(LocalLoginCredential {
                user_id: row.try_get("user_id")?,
                password_hash: PasswordHash::from_phc(row.try_get::<String, _>("password_hash")?)
                    .map_err(|_| {
                    sqlx::Error::Protocol("stored password hash is invalid".into())
                })?,
                active: stored_code::<UserState>(row.try_get("user_state")?)? == UserState::Active,
                email_verified: row
                    .try_get::<Option<DateTime<Utc>>, _>("email_verified_at")?
                    .is_some(),
                security_version: row.try_get("security_version")?,
                credential_version: row.try_get("credential_version")?,
            })
        })
        .transpose()
    }

    /// The email of the account a password-reset action would change, while
    /// the action is still usable. Reading it consumes nothing; the reset
    /// page shows it so password managers know which login they update.
    pub async fn password_reset_email(
        &self,
        digest: &ActionTokenDigest,
    ) -> Result<Option<String>, RepositoryError> {
        sqlx::query_scalar("SELECT u.email FROM user_lifecycle_action_tokens t JOIN users u ON u.id = t.user_id JOIN local_password_credentials c ON c.user_id = t.user_id WHERE t.token_digest = $1 AND t.purpose = 'password_reset' AND t.consumed_at IS NULL AND t.revoked_at IS NULL AND t.expires_at > clock_timestamp() AND u.state = 'active' AND t.issued_security_version = u.security_version AND t.issued_credential_version = c.credential_version")
            .bind(digest.as_ref())
            .fetch_optional(&self.pool)
            .await
            .map_err(RepositoryError::from)
    }

    /// Atomically consumes a password-reset action, changes the password, and
    /// invalidates every session and outstanding lifecycle action for its user.
    pub async fn consume_password_reset(
        &self,
        digest: &ActionTokenDigest,
        password_hash: &PasswordHash,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let token_user_id: Uuid = sqlx::query_scalar(
            "SELECT user_id FROM user_lifecycle_action_tokens WHERE token_digest = $1 AND purpose = 'password_reset'",
        )
        .bind(digest.as_ref())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("lifecycle token"))?;
        let user =
            sqlx::query("SELECT state, security_version FROM users WHERE id = $1 FOR UPDATE")
                .bind(token_user_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(RepositoryError::NotFound("lifecycle token"))?;
        let token = sqlx::query("SELECT issued_security_version, issued_credential_version, expires_at, consumed_at, revoked_at FROM user_lifecycle_action_tokens WHERE token_digest = $1 AND purpose = 'password_reset' FOR UPDATE")
            .bind(digest.as_ref())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(RepositoryError::NotFound("lifecycle token"))?;
        let credential_version: i32 = sqlx::query_scalar(
            "SELECT credential_version FROM local_password_credentials WHERE user_id = $1 FOR UPDATE",
        )
        .bind(token_user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("lifecycle token"))?;
        let valid = stored_code::<UserState>(user.try_get("state")?)? == UserState::Active
            && token
                .try_get::<Option<DateTime<Utc>>, _>("consumed_at")?
                .is_none()
            && token
                .try_get::<Option<DateTime<Utc>>, _>("revoked_at")?
                .is_none()
            && token.try_get::<DateTime<Utc>, _>("expires_at")? > Utc::now()
            && token.try_get::<i32, _>("issued_security_version")?
                == user.try_get::<i32, _>("security_version")?
            && token.try_get::<i32, _>("issued_credential_version")? == credential_version;
        if !valid {
            return Err(RepositoryError::NotFound("lifecycle token"));
        }
        sqlx::query("UPDATE user_lifecycle_action_tokens SET consumed_at = clock_timestamp() WHERE token_digest = $1")
            .bind(digest.as_ref())
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE local_password_credentials SET password_hash = $1, credential_version = credential_version + 1, updated_at = clock_timestamp() WHERE user_id = $2")
            .bind(password_hash.as_phc())
            .bind(token_user_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE users SET security_version = security_version + 1, updated_at = clock_timestamp() WHERE id = $1")
            .bind(token_user_id)
            .execute(&mut *tx)
            .await?;
        // no-workspace-filter: a password reset ends the user's sessions in every workspace
        sqlx::query("UPDATE browser_sessions SET revoked_at = clock_timestamp() WHERE user_id = $1 AND revoked_at IS NULL")
            .bind(token_user_id)
            .execute(&mut *tx)
            .await?;
        Self::revoke_outstanding_lifecycle_tokens(&mut tx, token_user_id, None).await?;
        // Recovering an account must also lock out a token an attacker made.
        // no-workspace-filter: account recovery revokes the user's tokens in every workspace
        sqlx::query("UPDATE personal_api_tokens SET revoked_at = clock_timestamp() WHERE user_id = $1 AND revoked_at IS NULL")
            .bind(token_user_id)
            .execute(&mut *tx)
            .await?;
        // And the browsers it signed in from, which throttling trusts.
        sqlx::query("DELETE FROM sign_in_devices WHERE user_id = $1")
            .bind(token_user_id)
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await
    }

    /// Whether the account has a local password it may use in this
    /// workspace, which a workspace allowing passwords only to owners
    /// withholds from everyone else.
    pub async fn may_use_local_password(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let has_password: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM local_password_credentials c JOIN users u ON u.id = c.user_id WHERE c.user_id = $1 AND u.kind = 'person' AND u.state = 'active')",
        )
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
        let allowed = has_password
            && (!Self::passwords_restricted_on(&mut tx, workspace_id).await?
                || Self::active_owner_on(&mut tx, user_id, workspace_id).await?);
        tx.rollback().await?;
        Ok(allowed)
    }

    /// Replaces a password the caller just proved, in one transaction: it
    /// ends every browser session of the account, cancels unused reset and
    /// setup links, and issues the session that replaces the caller's. A
    /// password changed meanwhile fails it with `NotFound`. Personal API
    /// tokens keep working, since a routine change is not a recovery.
    #[allow(clippy::too_many_arguments)]
    pub async fn change_local_password(
        &self,
        credential: &LocalLoginCredential,
        workspace_id: Uuid,
        password_hash: &PasswordHash,
        previous_session: &SessionDigest,
        session_id: Uuid,
        session: &SessionDigest,
        csrf: &SessionDigest,
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_for_session_on(&mut tx, workspace_id).await?;
        // The replacement keeps the second step the caller's sign-in passed.
        let two_step_verified: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM browser_sessions WHERE session_digest = $1 AND user_id = $2 AND workspace_id = $3 AND two_step_verified_at IS NOT NULL)",
        )
        .bind(previous_session.as_ref())
        .bind(credential.user_id)
        .bind(workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        let user_updated = sqlx::query("UPDATE users SET security_version = security_version + 1, updated_at = clock_timestamp() WHERE id = $1 AND security_version = $2 AND state = 'active'")
            .bind(credential.user_id)
            .bind(credential.security_version)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let credential_updated = sqlx::query("UPDATE local_password_credentials SET password_hash = $1, credential_version = credential_version + 1, updated_at = clock_timestamp() WHERE user_id = $2 AND credential_version = $3")
            .bind(password_hash.as_phc())
            .bind(credential.user_id)
            .bind(credential.credential_version)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if user_updated != 1 || credential_updated != 1 {
            return Err(RepositoryError::NotFound(STALE_PASSWORD_CREDENTIAL));
        }
        // no-workspace-filter: a password change ends the user's sessions in every workspace
        sqlx::query("UPDATE browser_sessions SET revoked_at = clock_timestamp() WHERE user_id = $1 AND revoked_at IS NULL")
            .bind(credential.user_id)
            .execute(&mut *tx)
            .await?;
        Self::revoke_outstanding_lifecycle_tokens(&mut tx, credential.user_id, None).await?;
        let changed = LocalLoginCredential {
            user_id: credential.user_id,
            password_hash: password_hash.clone(),
            active: credential.active,
            email_verified: credential.email_verified,
            security_version: credential.security_version + 1,
            credential_version: credential.credential_version + 1,
        };
        self.issue_login_session_on(
            &mut tx,
            session_id,
            &changed,
            workspace_id,
            NewPasswordSession {
                session,
                csrf,
                expires_at,
                two_step_verified,
            },
        )
        .await?;
        self.commit_mutation(tx).await
    }

    /// Counts a password attempt against an account's budget: the budget of
    /// browsers that never signed in to it, the budget of one browser that
    /// did, or the budget of password changes; `key` says which.
    pub async fn reserve_login_attempt(
        &self,
        key: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        let failures = self.count_attempt(RateLimitTable::Login, key).await?;
        Ok(admitted(
            failures <= LOGIN_ATTEMPTS_PER_WINDOW,
            RateLimiterKind::Login,
        ))
    }

    /// Counts a password attempt from one client address, across accounts.
    pub async fn reserve_client_login_attempt(
        &self,
        key: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        let failures = self.count_attempt(RateLimitTable::Login, key).await?;
        Ok(admitted(
            failures <= CLIENT_LOGIN_FAILURES_PER_WINDOW,
            RateLimiterKind::LoginClient,
        ))
    }

    /// Counts a wrong two-step code for an account.
    pub async fn reserve_two_step_attempt(
        &self,
        key: &SessionDigest,
    ) -> Result<bool, RepositoryError> {
        let failures = self.count_attempt(RateLimitTable::Login, key).await?;
        Ok(admitted(
            failures <= TWO_STEP_FAILURES_PER_WINDOW,
            RateLimiterKind::TwoStep,
        ))
    }

    /// Takes back one attempt counted under `key`, for one that succeeded.
    /// Unlike clearing, it leaves the failures others made in the window.
    pub async fn refund_login_attempt(&self, key: &SessionDigest) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE browser_login_rate_limits SET failures = greatest(failures - 1, 0) WHERE key_digest = $1")
            .bind(key.as_ref())
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await
    }

    /// Whether the browser holding `device` has signed in to the account with
    /// this email before, recently enough to still be remembered.
    pub async fn is_known_sign_in_device(
        &self,
        device: &SessionDigest,
        email: &str,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sign_in_devices d JOIN users u ON u.id = d.user_id WHERE d.device_digest = $1 AND u.email = lower(btrim($2)) AND d.expires_at > clock_timestamp())",
        )
        .bind(device.as_ref())
        .bind(email)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Remembers that the browser holding `device` signed in to `user_id`,
    /// until `expires_at`, forgetting the account's oldest browsers beyond
    /// [`MAX_SIGN_IN_DEVICES_PER_ACCOUNT`].
    pub async fn remember_sign_in_device(
        &self,
        device: &SessionDigest,
        user_id: Uuid,
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO sign_in_devices (device_digest, user_id, expires_at) VALUES ($1, $2, $3) ON CONFLICT (device_digest, user_id) DO UPDATE SET last_signed_in_at = clock_timestamp(), expires_at = EXCLUDED.expires_at")
            .bind(device.as_ref())
            .bind(user_id)
            .bind(expires_at)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sign_in_devices WHERE user_id = $1 AND device_digest IN (SELECT device_digest FROM sign_in_devices WHERE user_id = $1 ORDER BY last_signed_in_at DESC OFFSET $2)")
            .bind(user_id)
            .bind(MAX_SIGN_IN_DEVICES_PER_ACCOUNT)
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await
    }

    pub async fn clear_login_failures(&self, key: &SessionDigest) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM browser_login_rate_limits WHERE key_digest = $1")
            .bind(key.as_ref())
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    pub async fn issue_login_session(
        &self,
        id: Uuid,
        credential: &LocalLoginCredential,
        workspace_id: Uuid,
        session: &SessionDigest,
        csrf: &SessionDigest,
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_for_session_on(&mut tx, workspace_id).await?;
        self.issue_login_session_on(
            &mut tx,
            id,
            credential,
            workspace_id,
            NewPasswordSession {
                session,
                csrf,
                expires_at,
                two_step_verified: false,
            },
        )
        .await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    /// The caller holds the workspace lock, so a restriction turned on now
    /// cannot miss a session that appears just after it ended the others.
    pub(super) async fn issue_login_session_on(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
        credential: &impl PasswordProof,
        workspace_id: Uuid,
        new: NewPasswordSession<'_>,
    ) -> Result<(), RepositoryError> {
        let (user_id, security_version, credential_version) = credential.proven_versions();
        if Self::passwords_restricted_on(tx, workspace_id).await?
            && !Self::active_owner_on(tx, user_id, workspace_id).await?
        {
            return Err(RepositoryError::PasswordSignInDisabled);
        }
        let result = sqlx::query("INSERT INTO browser_sessions (id, user_id, workspace_id, issued_security_version, issued_credential_version, session_digest, csrf_digest, expires_at, two_step_verified_at) SELECT $1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $9 THEN clock_timestamp() END WHERE EXISTS (SELECT 1 FROM users u JOIN local_password_credentials c ON c.user_id = u.id JOIN workspace_memberships m ON m.user_id = u.id WHERE u.id = $2 AND u.kind = 'person' AND u.state = 'active' AND u.security_version = $4 AND c.credential_version = $5 AND m.workspace_id = $3 AND m.state = 'active')")
            .bind(id).bind(user_id).bind(workspace_id).bind(security_version).bind(credential_version).bind(new.session.as_ref()).bind(new.csrf.as_ref()).bind(new.expires_at).bind(new.two_step_verified)
            .execute(&mut **tx)
            .await?;
        if result.rows_affected() != 1 {
            return Err(RepositoryError::NotFound("active credential or membership"));
        }
        Ok(())
    }

    /// Accepts an invitation for someone who proved their password, and signs
    /// them in to its workspace, in one transaction: without an active
    /// membership they couldn't get the session that accepting otherwise needs.
    #[allow(clippy::too_many_arguments)]
    pub async fn accept_invitation_with_password(
        &self,
        id: Uuid,
        credential: &LocalLoginCredential,
        workspace_id: Uuid,
        invitation_digest: &[u8],
        session: &SessionDigest,
        csrf: &SessionDigest,
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_invitation_acceptance_on(&mut tx, invitation_digest).await?;
        Self::lock_workspace_for_session_on(&mut tx, workspace_id).await?;
        let invited: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspace_invitations WHERE token_digest = $1 AND workspace_id = $2)",
        )
        .bind(invitation_digest)
        .bind(workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        if !invited {
            return Err(RepositoryError::InvitationInvalid);
        }
        self.accept_invitation_on(&mut tx, invitation_digest, credential.user_id)
            .await?;
        self.issue_login_session_on(
            &mut tx,
            id,
            credential,
            workspace_id,
            NewPasswordSession {
                session,
                csrf,
                expires_at,
                two_step_verified: false,
            },
        )
        .await?;
        self.commit_mutation(tx).await
    }

    /// Issues a session for a user an external identity provider verified.
    /// It depends on the account and membership but on no local credential.
    pub async fn issue_oidc_session(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        session: NewOidcSession<'_>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_for_session_on(&mut tx, workspace_id).await?;
        if !Self::insert_oidc_session_on(&mut tx, user_id, workspace_id, &session).await? {
            return Err(RepositoryError::NotFound("active user or membership"));
        }
        self.commit_mutation(tx).await?;
        Ok(())
    }

    /// Inserts the session if the account and membership are active.
    pub(super) async fn insert_oidc_session_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        user_id: Uuid,
        workspace_id: Uuid,
        session: &NewOidcSession<'_>,
    ) -> Result<bool, RepositoryError> {
        let result = sqlx::query("INSERT INTO browser_sessions (id, user_id, workspace_id, auth_method, issued_security_version, session_digest, csrf_digest, expires_at) SELECT $1, u.id, m.workspace_id, $2, u.security_version, $3, $4, $5 FROM users u JOIN workspace_memberships m ON m.user_id = u.id WHERE u.id = $6 AND u.kind = 'person' AND u.state = 'active' AND m.workspace_id = $7 AND m.state = 'active'")
            .bind(session.id).bind(SessionAuthMethod::Oidc.as_str()).bind(session.session.as_ref()).bind(session.csrf.as_ref()).bind(session.expires_at).bind(user_id).bind(workspace_id)
            .execute(&mut **tx)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Serializes issuing a session with membership and role revocation, so a
    /// revocation cannot miss a session that appears just after it. Otherwise
    /// that session would come back if the member were reactivated.
    pub(super) async fn lock_workspace_for_session_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        Self::lock_usable_workspace_on(
            tx,
            workspace_id,
            RepositoryError::NotFound("active credential or membership"),
        )
        .await
    }

    /// Whether a principal may change what every workspace of the account
    /// sees. A session from a workspace's provider proves only what that
    /// workspace's provider says, and a token may have been issued by such a
    /// session, so neither speaks for an account that is also elsewhere.
    pub async fn may_change_account_data(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        session: Option<&SessionDigest>,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM workspace_memberships WHERE user_id = $1 AND workspace_id <> $2 AND state = 'active') OR EXISTS (SELECT 1 FROM browser_sessions WHERE session_digest = $3 AND user_id = $1 AND auth_method = $4)",
        )
        .bind(user_id)
        .bind(workspace_id)
        .bind(session.map(AsRef::as_ref))
        .bind(SessionAuthMethod::LocalPassword.as_str())
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn validate_browser_session(
        &self,
        session: &SessionDigest,
    ) -> Result<Option<ValidBrowserSession>, RepositoryError> {
        let row = sqlx::query(
            // no-workspace-filter: the secret session digest selects the session and so its workspace
            "SELECT s.user_id, s.workspace_id, s.csrf_digest, (w.deleted_at IS NULL) AS workspace_active, (w.suspended_at IS NOT NULL) AS workspace_suspended, (w.two_step_required AND s.auth_method = $2 AND s.two_step_verified_at IS NULL) AS two_step_pending, w.attricat_generation, w.contexts_generation, w.extensions_generation, w.access_generation FROM browser_sessions s JOIN users u ON u.id = s.user_id LEFT JOIN local_password_credentials c ON c.user_id = u.id JOIN workspace_memberships m ON m.user_id = u.id AND m.workspace_id = s.workspace_id JOIN workspaces w ON w.id = s.workspace_id WHERE s.session_digest = $1 AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp() AND u.kind = 'person' AND u.state = 'active' AND u.security_version = s.issued_security_version AND (s.auth_method <> $2 OR c.credential_version = s.issued_credential_version) AND m.state = 'active'",
        )
        .bind(session.as_ref())
        .bind(SessionAuthMethod::LocalPassword.as_str())
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| {
            Ok::<ValidBrowserSession, sqlx::Error>(ValidBrowserSession {
                user_id: row.try_get("user_id")?,
                workspace_id: row.try_get("workspace_id")?,
                csrf_digest: SessionDigest::from_slice(&row.try_get::<Vec<u8>, _>("csrf_digest")?)
                    .map_err(|_| sqlx::Error::Protocol("stored csrf digest is invalid".into()))?,
                workspace_active: row.try_get("workspace_active")?,
                workspace_suspended: row.try_get("workspace_suspended")?,
                two_step_pending: row.try_get("two_step_pending")?,
                generations: super::WorkspaceGenerations {
                    attricat_generation: row.try_get("attricat_generation")?,
                    contexts_generation: row.try_get("contexts_generation")?,
                    extensions_generation: row.try_get("extensions_generation")?,
                    access_generation: row.try_get("access_generation")?,
                },
            })
        })
        .transpose()
        .map_err(RepositoryError::from)
    }

    /// Replaces a session, keeping how and when its user signed in. Renewal
    /// never extends past [`SESSION_MAX_AGE_HOURS`] from that sign-in, and a
    /// session that reached it can only be replaced by signing in again.
    pub async fn rotate_browser_session(
        &self,
        previous: &SessionDigest,
        id: Uuid,
        session: &SessionDigest,
        csrf: &SessionDigest,
        workspace_id: Uuid,
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // Serialize with membership and role revocation before locking the
        // session. Otherwise a revoker waiting on the old row can miss the
        // replacement inserted after its UPDATE statement took its snapshot.
        Self::lock_usable_workspace_on(
            &mut tx,
            workspace_id,
            RepositoryError::NotFound("browser session"),
        )
        .await?;
        let previous_row = sqlx::query("SELECT user_id, auth_method, authenticated_at, issued_security_version, issued_credential_version, two_step_verified_at FROM browser_sessions WHERE session_digest = $1 AND workspace_id = $2 AND revoked_at IS NULL AND expires_at > clock_timestamp() AND authenticated_at > clock_timestamp() - ($3 * interval '1 hour') FOR UPDATE")
            .bind(previous.as_ref()).bind(workspace_id).bind(SESSION_MAX_AGE_HOURS as f64).fetch_optional(&mut *tx).await?;
        let Some(previous_row) = previous_row else {
            return Err(RepositoryError::NotFound("browser session"));
        };
        let user_id: Uuid = previous_row.try_get("user_id")?;
        sqlx::query("UPDATE browser_sessions SET revoked_at = clock_timestamp(), rotated_at = clock_timestamp() WHERE session_digest = $1 AND workspace_id = $2")
            .bind(previous.as_ref()).bind(workspace_id).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO browser_sessions (id, user_id, workspace_id, auth_method, authenticated_at, issued_security_version, issued_credential_version, session_digest, csrf_digest, expires_at, two_step_verified_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, LEAST($10, $5 + ($11 * interval '1 hour')), $12)")
            .bind(id).bind(user_id).bind(workspace_id)
            .bind(previous_row.try_get::<String, _>("auth_method")?)
            .bind(previous_row.try_get::<DateTime<Utc>, _>("authenticated_at")?)
            .bind(previous_row.try_get::<i32, _>("issued_security_version")?)
            .bind(previous_row.try_get::<Option<i32>, _>("issued_credential_version")?)
            .bind(session.as_ref()).bind(csrf.as_ref()).bind(expires_at).bind(SESSION_MAX_AGE_HOURS as f64)
            .bind(previous_row.try_get::<Option<DateTime<Utc>>, _>("two_step_verified_at")?)
            .execute(&mut *tx).await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    pub async fn revoke_browser_session(
        &self,
        session: &SessionDigest,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE browser_sessions SET revoked_at = clock_timestamp() WHERE session_digest = $1 AND workspace_id = $2 AND revoked_at IS NULL")
            .bind(session.as_ref())
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    pub async fn issue_lifecycle_token(
        &self,
        id: Uuid,
        user_id: Uuid,
        purpose: &str,
        digest: &[u8],
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let Ok(purpose) = purpose.parse::<LifecycleActionPurpose>() else {
            return Err(RepositoryError::NotFound("lifecycle token"));
        };
        if digest.len() != super::tokens::TOKEN_DIGEST_BYTES || expires_at <= Utc::now() {
            return Err(RepositoryError::NotFound("lifecycle token"));
        }
        let mut tx = self.pool.begin().await?;
        let user = sqlx::query(
            "SELECT security_version, email_verified_at, state FROM users WHERE id = $1 AND kind = 'person' FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("active user"))?;
        if stored_code::<UserState>(user.try_get("state")?)? != UserState::Active
            || (purpose != LifecycleActionPurpose::EmailVerification
                && user
                    .try_get::<Option<DateTime<Utc>>, _>("email_verified_at")?
                    .is_none())
        {
            return Err(RepositoryError::NotFound("lifecycle token"));
        }
        let credential_version: i32 = sqlx::query_scalar(
            "SELECT credential_version FROM local_password_credentials WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or(0);
        if (purpose == LifecycleActionPurpose::PasswordSetup && credential_version != 0)
            || (purpose == LifecycleActionPurpose::PasswordReset && credential_version == 0)
        {
            return Err(RepositoryError::NotFound("lifecycle token"));
        }
        Self::revoke_outstanding_lifecycle_tokens(&mut tx, user_id, Some(purpose.as_str())).await?;
        sqlx::query("INSERT INTO user_lifecycle_action_tokens (id, user_id, purpose, token_digest, issued_security_version, issued_credential_version, expires_at) VALUES ($1,$2,$3,$4,$5,$6,$7)").bind(id).bind(user_id).bind(purpose.as_str()).bind(digest).bind(user.try_get::<i32,_>("security_version")?).bind(credential_version).bind(expires_at).execute(&mut *tx).await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    pub async fn consume_lifecycle_token(
        &self,
        digest: &[u8],
        purpose: &str,
    ) -> Result<Uuid, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let user_id: Uuid = sqlx::query_scalar("SELECT user_id FROM user_lifecycle_action_tokens WHERE token_digest = $1 AND purpose = $2 FOR UPDATE").bind(digest).bind(purpose).fetch_optional(&mut *tx).await?.ok_or(RepositoryError::NotFound("lifecycle token"))?;
        let valid: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_lifecycle_action_tokens t JOIN users u ON u.id = t.user_id LEFT JOIN local_password_credentials c ON c.user_id = t.user_id WHERE t.token_digest = $1 AND t.purpose = $2 AND t.consumed_at IS NULL AND t.revoked_at IS NULL AND t.expires_at > clock_timestamp() AND u.state = 'active' AND t.issued_security_version = u.security_version AND t.issued_credential_version = coalesce(c.credential_version, 0))").bind(digest).bind(purpose).fetch_one(&mut *tx).await?;
        if !valid {
            return Err(RepositoryError::NotFound("lifecycle token"));
        }
        sqlx::query("UPDATE user_lifecycle_action_tokens SET consumed_at = clock_timestamp() WHERE token_digest = $1 AND consumed_at IS NULL").bind(digest).execute(&mut *tx).await?;
        self.commit_mutation(tx).await?;
        Ok(user_id)
    }

    pub async fn revoke_lifecycle_tokens(
        &self,
        user_id: Uuid,
        purpose: Option<&str>,
    ) -> Result<(), RepositoryError> {
        if purpose.is_some_and(|purpose| purpose.parse::<LifecycleActionPurpose>().is_err()) {
            return Err(RepositoryError::NotFound("lifecycle purpose"));
        }
        let mut tx = self.pool.begin().await?;
        Self::revoke_outstanding_lifecycle_tokens(&mut tx, user_id, purpose).await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    /// Revokes a user's unconsumed lifecycle tokens, of one purpose or all,
    /// in the caller's transaction. Consumed tokens keep their record.
    pub(super) async fn revoke_outstanding_lifecycle_tokens(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        user_id: Uuid,
        purpose: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE user_lifecycle_action_tokens SET revoked_at = clock_timestamp() WHERE user_id = $1 AND ($2::text IS NULL OR purpose = $2) AND consumed_at IS NULL AND revoked_at IS NULL").bind(user_id).bind(purpose).execute(&mut **tx).await?;
        Ok(())
    }
}
