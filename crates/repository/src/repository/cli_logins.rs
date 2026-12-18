//! Command-line logins approved in a signed-in browser. A client stores a
//! request under the digest of a secret it keeps, the person approves its
//! short user code in the browser, and the client redeems the approved request
//! for a personal API token carrying the permissions the person holds then.

use chrono::{DateTime, Utc};
use serde_json::json;
use uuid::Uuid;

use attricat_domain::states::CliLoginDecision;

use super::{AttricatRepository, RepositoryError, oidc_sign_in::user_audit_context};

/// Outstanding requests kept at once. Anyone can start a login and the app sees
/// no client address to limit them by, so past this the oldest are dropped.
/// Refusing new ones instead would let anyone block command-line logins.
const MAX_PENDING_REQUESTS: i64 = 10_000;

const APPROVED_ACTION: &str = "auth.cli_login.approve";
const DENIED_ACTION: &str = "auth.cli_login.deny";
const TOKEN_ISSUED_ACTION: &str = "auth.cli_login.token";

pub struct NewCliLoginRequest<'a> {
    pub id: Uuid,
    pub user_code: &'a str,
    pub verifier_digest: &'a [u8],
    pub client_name: &'a str,
    pub callback_port: Option<u16>,
    pub expires_at: DateTime<Utc>,
}

/// A live request, as the person deciding it sees it.
#[derive(Debug)]
pub struct CliLoginRequest {
    pub client_name: String,
    pub callback_port: Option<u16>,
    pub decision: Option<CliLoginDecision>,
    pub expires_at: DateTime<Utc>,
}

/// The token a redeemed request issues.
pub struct NewCliLoginToken<'a> {
    pub id: Uuid,
    pub digest: &'a [u8],
    pub expires_at: DateTime<Utc>,
}

pub enum CliLoginRedemption {
    /// Nobody has decided yet; the client asks again later.
    Pending,
    Denied,
    /// Unknown, expired, or approved for a listening client that did not
    /// present the approval code the browser handed it.
    Invalid,
    Issued {
        user_id: Uuid,
        workspace_id: Uuid,
    },
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Stores a request unless its user code is already taken, dropping the
    /// oldest beyond the limit. Returns whether it was stored.
    pub async fn insert_cli_login_request(
        &self,
        request: &NewCliLoginRequest<'_>,
    ) -> Result<bool, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
        let inserted = sqlx::query("INSERT INTO cli_login_requests (id, user_code, verifier_digest, client_name, callback_port, expires_at) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING")
            .bind(request.id)
            .bind(request.user_code)
            .bind(request.verifier_digest)
            .bind(request.client_name)
            .bind(request.callback_port.map(i32::from))
            .bind(request.expires_at)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        // no-workspace-filter: bounds the global table of pending command-line sign-in requests, which belong to no workspace yet
        sqlx::query("DELETE FROM cli_login_requests WHERE id IN (SELECT id FROM cli_login_requests ORDER BY expires_at DESC OFFSET $1)")
            .bind(MAX_PENDING_REQUESTS)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(inserted)
    }

    pub async fn cli_login_request(
        &self,
        user_code: &str,
    ) -> Result<Option<CliLoginRequest>, RepositoryError> {
        #[allow(clippy::type_complexity)]
        let row: Option<(String, Option<i32>, Option<String>, DateTime<Utc>)> = sqlx::query_as(
            // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
            "SELECT client_name, callback_port, decision, expires_at FROM cli_login_requests WHERE user_code = $1 AND expires_at > clock_timestamp()",
        )
        .bind(user_code)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(client_name, callback_port, decision, expires_at)| {
            Ok(CliLoginRequest {
                client_name,
                callback_port: stored_port(callback_port)?,
                decision: decision
                    .map(|decision| {
                        CliLoginDecision::parse(&decision).ok_or_else(|| {
                            sqlx::Error::Protocol("stored CLI login decision is invalid".into())
                        })
                    })
                    .transpose()?,
                expires_at,
            })
        })
        .transpose()
    }
}

impl AttricatRepository {
    /// Approves a live, undecided request for `user_id` in `workspace_id`.
    /// `approval_code_digest` is stored only when the client listens for the
    /// browser's redirect. Returns the request's callback port, or `None` as
    /// the outer value when there is no such request.
    pub async fn approve_cli_login_request(
        &self,
        user_code: &str,
        user_id: Uuid,
        workspace_id: Uuid,
        approval_code_digest: &[u8],
    ) -> Result<Option<Option<u16>>, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
        let row: Option<(Option<i32>, String)> = sqlx::query_as("UPDATE cli_login_requests SET decision = $2, decided_at = clock_timestamp(), user_id = $3, workspace_id = $4, approval_code_digest = CASE WHEN callback_port IS NULL THEN NULL ELSE $5 END WHERE user_code = $1 AND decision IS NULL AND expires_at > clock_timestamp() RETURNING callback_port, client_name")
            .bind(user_code)
            .bind(CliLoginDecision::Approved.as_str())
            .bind(user_id)
            .bind(workspace_id)
            .bind(approval_code_digest)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((callback_port, client_name)) = row else {
            return Ok(None);
        };
        let callback_port = stored_port(callback_port)?;
        self.with_workspace_audit_action(
            APPROVED_ACTION,
            json!({ "type": "user", "id": user_id }),
            json!({ "client_name": client_name }),
        )
        .commit_mutation(tx)
        .await?;
        Ok(Some(callback_port))
    }

    /// Denies a live, undecided request. Returns its callback port, or
    /// `None` as the outer value when there is no such request.
    pub async fn deny_cli_login_request(
        &self,
        user_code: &str,
    ) -> Result<Option<Option<u16>>, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
        let row: Option<(Option<i32>, String)> = sqlx::query_as("UPDATE cli_login_requests SET decision = $2, decided_at = clock_timestamp() WHERE user_code = $1 AND decision IS NULL AND expires_at > clock_timestamp() RETURNING callback_port, client_name")
            .bind(user_code)
            .bind(CliLoginDecision::Denied.as_str())
            .fetch_optional(&mut *tx)
            .await?;
        let Some((callback_port, client_name)) = row else {
            return Ok(None);
        };
        let actor = self
            .audit_context
            .as_ref()
            .and_then(|audit| audit.actor_user_id);
        self.with_workspace_audit_action(
            DENIED_ACTION,
            json!({ "type": "user", "id": actor }),
            json!({ "client_name": client_name }),
        )
        .commit_mutation(tx)
        .await?;
        Ok(Some(stored_port(callback_port)?))
    }
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Takes an approved request, once, and issues its token in the same
    /// transaction. A request for a listening client also needs the approval
    /// code the browser handed that client, so approving a request someone
    /// else started cannot give them the token.
    pub async fn redeem_cli_login_request(
        &self,
        verifier_digest: &[u8],
        approval_code_digest: Option<&[u8]>,
        token: &NewCliLoginToken<'_>,
    ) -> Result<CliLoginRedemption, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        #[allow(clippy::type_complexity)]
        let row: Option<(
            Uuid,
            String,
            Option<String>,
            Option<Uuid>,
            Option<Uuid>,
            Option<Vec<u8>>,
        // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
        )> = sqlx::query_as("SELECT id, client_name, decision, user_id, workspace_id, approval_code_digest FROM cli_login_requests WHERE verifier_digest = $1 AND expires_at > clock_timestamp() FOR UPDATE")
            .bind(verifier_digest)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((request_id, client_name, decision, user_id, workspace_id, stored_code)) = row
        else {
            return Ok(CliLoginRedemption::Invalid);
        };
        let decision = decision.as_deref().map(CliLoginDecision::parse);
        let (user_id, workspace_id) = match (decision, user_id, workspace_id) {
            (None, ..) => return Ok(CliLoginRedemption::Pending),
            (Some(Some(CliLoginDecision::Denied)), ..) => {
                // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
                sqlx::query("DELETE FROM cli_login_requests WHERE id = $1")
                    .bind(request_id)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                return Ok(CliLoginRedemption::Denied);
            }
            (Some(Some(CliLoginDecision::Approved)), Some(user_id), Some(workspace_id)) => {
                (user_id, workspace_id)
            }
            _ => {
                return Err(
                    sqlx::Error::Protocol("stored CLI login request is invalid".into()).into(),
                );
            }
        };
        if stored_code.is_some() && stored_code.as_deref() != approval_code_digest {
            return Ok(CliLoginRedemption::Invalid);
        }
        // Refusing keeps the request, so the client can redeem it if the
        // workspace is resumed before it expires.
        Self::lock_usable_workspace_on(
            &mut tx,
            workspace_id,
            RepositoryError::NotFound("workspace"),
        )
        .await?;
        // no-workspace-filter: a command-line sign-in request belongs to no workspace until it is approved; the secret user code or verifier selects it
        sqlx::query("DELETE FROM cli_login_requests WHERE id = $1")
            .bind(request_id)
            .execute(&mut *tx)
            .await?;
        // Everything the person may do in the workspace now; each request
        // still checks their live grants, so a later demotion applies at once.
        let permissions: Vec<String> = sqlx::query_scalar("SELECT DISTINCT rp.permission_code FROM workspace_memberships m JOIN role_grants g ON g.membership_id = m.id AND g.workspace_id = m.workspace_id JOIN role_permissions rp ON rp.role_id = g.role_id WHERE m.user_id = $1 AND m.workspace_id = $2 AND m.state = 'active' ORDER BY rp.permission_code")
            .bind(user_id)
            .bind(workspace_id)
            .fetch_all(&mut *tx)
            .await?;
        let label = cli_token_label(&client_name);
        AttricatRepository::insert_personal_api_token_on(
            &mut tx,
            token.id,
            user_id,
            workspace_id,
            &label,
            token.digest,
            &permissions,
            Some(token.expires_at),
            None,
        )
        .await?;
        self.for_workspace(workspace_id)
            .with_audit_context(user_audit_context(
                TOKEN_ISSUED_ACTION,
                user_id,
                json!({ "client_name": client_name, "token_id": token.id }),
            ))
            .commit_mutation(tx)
            .await?;
        Ok(CliLoginRedemption::Issued {
            user_id,
            workspace_id,
        })
    }
}

fn stored_port(port: Option<i32>) -> Result<Option<u16>, RepositoryError> {
    port.map(u16::try_from)
        .transpose()
        .map_err(|_| sqlx::Error::Protocol("stored callback port is invalid".into()).into())
}

/// The label a command-line login's token is listed under.
fn cli_token_label(client_name: &str) -> String {
    format!("acli on {client_name}")
}
