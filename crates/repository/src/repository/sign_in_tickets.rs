//! Password sign-in after the password: a two-step code, a choice among the
//! account's workspaces, and later switching between them. Between proving
//! the password and receiving a session the client holds a sign-in ticket,
//! which names the account but no workspace until it has passed every step.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use attricat_domain::{
    constants::SESSION_MAX_AGE_HOURS,
    states::{PasswordSignIn, SessionAuthMethod},
};

use super::{
    AttricatRepository, RepositoryError,
    sessions::{LocalLoginCredential, NewPasswordSession, PasswordProof},
    two_step::TwoStepMethod,
};
use crate::{account::SessionDigest, constants::TWO_STEP_FAILURES_PER_SIGN_IN};

/// Unfinished sign-ins an account keeps; starting another drops the oldest.
const MAX_SIGN_IN_TICKETS_PER_ACCOUNT: i64 = 10;
/// The `NotFound` subject of a ticket that expired, was used, or was issued
/// for an account that has changed since.
pub const SIGN_IN_TICKET: &str = "sign-in ticket";

pub struct NewSignInTicket<'a> {
    pub id: Uuid,
    pub digest: &'a SessionDigest,
    pub credential: &'a LocalLoginCredential,
    /// The workspace the sign-in named, by identifier or invitation.
    pub workspace_id: Option<Uuid>,
    pub invitation_digest: Option<&'a [u8]>,
    pub two_step_required: bool,
    pub expires_at: DateTime<Utc>,
}

/// A live ticket.
#[derive(Clone, Debug)]
pub struct SignInTicket {
    pub user_id: Uuid,
    security_version: i32,
    credential_version: i32,
    pub workspace_id: Option<Uuid>,
    pub invitation_digest: Option<Vec<u8>>,
    pub two_step_required: bool,
    /// How the sign-in passed its second step, once it has.
    pub two_step_method: Option<TwoStepMethod>,
    pub expires_at: DateTime<Utc>,
}

impl SignInTicket {
    /// Whether every step before choosing a workspace is done.
    pub fn authenticated(&self) -> bool {
        !self.two_step_required || self.two_step_method.is_some()
    }
}

impl PasswordProof for SignInTicket {
    fn proven_versions(&self) -> (Uuid, i32, i32) {
        (self.user_id, self.security_version, self.credential_version)
    }
}

/// What a wrong two-step code left of a sign-in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TicketTwoStep {
    Verified(TwoStepMethod),
    /// The code was wrong; the ticket may try again.
    Invalid,
    /// The code was wrong and the ticket used its last try.
    Exhausted,
}

/// A workspace the account may sign in to, as the account sees it.
#[derive(Clone, Debug, Serialize)]
pub struct AccountWorkspace {
    pub id: Uuid,
    pub name: String,
    pub login_identifier: String,
    /// The account may use its password here.
    pub password_allowed: bool,
    /// The workspace's enabled identity provider, by its display name;
    /// never for a demo workspace.
    pub provider: Option<String>,
}

/// A session being replaced by one in another workspace.
pub struct WorkspaceSwitch<'a> {
    pub previous: &'a SessionDigest,
    pub target_workspace_id: Uuid,
    pub id: Uuid,
    pub session: &'a SessionDigest,
    pub csrf: &'a SessionDigest,
    pub expires_at: DateTime<Utc>,
}

const TICKET_COLUMNS: &str = "t.user_id, t.issued_security_version, t.issued_credential_version, t.workspace_id, t.invitation_digest, t.two_step_required, t.two_step_method, t.expires_at";
/// A ticket is live while it has not expired and its account has not
/// changed since the password was proven.
const LIVE_TICKET: &str = "t.ticket_digest = $1 AND t.expires_at > clock_timestamp() AND EXISTS (SELECT 1 FROM users u JOIN local_password_credentials c ON c.user_id = u.id WHERE u.id = t.user_id AND u.kind = 'person' AND u.state = 'active' AND u.security_version = t.issued_security_version AND c.credential_version = t.issued_credential_version)";

fn ticket_from_row(row: &sqlx::postgres::PgRow) -> Result<SignInTicket, sqlx::Error> {
    Ok(SignInTicket {
        user_id: row.try_get("user_id")?,
        security_version: row.try_get("issued_security_version")?,
        credential_version: row.try_get("issued_credential_version")?,
        workspace_id: row.try_get("workspace_id")?,
        invitation_digest: row.try_get("invitation_digest")?,
        two_step_required: row.try_get("two_step_required")?,
        two_step_method: row
            .try_get::<Option<String>, _>("two_step_method")?
            .map(|method| {
                TwoStepMethod::parse(&method).ok_or_else(|| {
                    sqlx::Error::Protocol("stored two-step method is invalid".into())
                })
            })
            .transpose()?,
        expires_at: row.try_get("expires_at")?,
    })
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Stores a ticket, dropping the account's oldest beyond the limit.
    pub async fn create_sign_in_ticket(
        &self,
        ticket: &NewSignInTicket<'_>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO sign_in_tickets (id, ticket_digest, user_id, issued_security_version, issued_credential_version, workspace_id, invitation_digest, two_step_required, expires_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)")
            .bind(ticket.id)
            .bind(ticket.digest.as_ref())
            .bind(ticket.credential.user_id)
            .bind(ticket.credential.security_version)
            .bind(ticket.credential.credential_version)
            .bind(ticket.workspace_id)
            .bind(ticket.invitation_digest)
            .bind(ticket.two_step_required)
            .bind(ticket.expires_at)
            .execute(&mut *tx)
            .await?;
        // no-workspace-filter: caps the open sign-in tickets of one account, which come before choosing a workspace
        sqlx::query("DELETE FROM sign_in_tickets WHERE id IN (SELECT id FROM sign_in_tickets WHERE user_id = $1 ORDER BY created_at DESC OFFSET $2)")
            .bind(ticket.credential.user_id)
            .bind(MAX_SIGN_IN_TICKETS_PER_ACCOUNT)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn sign_in_ticket(
        &self,
        digest: &SessionDigest,
    ) -> Result<Option<SignInTicket>, RepositoryError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
            "SELECT {TICKET_COLUMNS} FROM sign_in_tickets t WHERE {LIVE_TICKET}"
        )))
        .bind(digest.as_ref())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(ticket_from_row).transpose()?)
    }

    /// Checks a two-step code for a ticket. Each wrong code counts, and the
    /// ticket ends after [`TWO_STEP_FAILURES_PER_SIGN_IN`] of them, so the
    /// password must be proven again.
    pub async fn verify_sign_in_ticket_two_step(
        &self,
        digest: &SessionDigest,
        code: &str,
    ) -> Result<TicketTwoStep, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
            "SELECT {TICKET_COLUMNS} FROM sign_in_tickets t WHERE {LIVE_TICKET} FOR UPDATE"
        )))
        .bind(digest.as_ref())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound(SIGN_IN_TICKET))?;
        let ticket = ticket_from_row(&row)?;
        if !ticket.two_step_required || ticket.two_step_method.is_some() {
            return Err(RepositoryError::NotFound(SIGN_IN_TICKET));
        }
        let outcome = match Self::verify_two_step_code_on(&mut tx, ticket.user_id, code).await? {
            Some(method) => {
                // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
                sqlx::query("UPDATE sign_in_tickets SET two_step_verified_at = clock_timestamp(), two_step_method = $2 WHERE ticket_digest = $1")
                    .bind(digest.as_ref())
                    .bind(method.as_str())
                    .execute(&mut *tx)
                    .await?;
                TicketTwoStep::Verified(method)
            }
            None => {
                // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
                let failures: i32 = sqlx::query_scalar("UPDATE sign_in_tickets SET two_step_failures = two_step_failures + 1 WHERE ticket_digest = $1 RETURNING two_step_failures")
                    .bind(digest.as_ref())
                    .fetch_one(&mut *tx)
                    .await?;
                if failures >= TWO_STEP_FAILURES_PER_SIGN_IN {
                    // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
                    sqlx::query("DELETE FROM sign_in_tickets WHERE ticket_digest = $1")
                        .bind(digest.as_ref())
                        .execute(&mut *tx)
                        .await?;
                    TicketTwoStep::Exhausted
                } else {
                    TicketTwoStep::Invalid
                }
            }
        };
        tx.commit().await?;
        Ok(outcome)
    }

    /// How a live browser session's user signed in.
    pub async fn browser_session_auth_method(
        &self,
        session: &SessionDigest,
    ) -> Result<Option<SessionAuthMethod>, RepositoryError> {
        let method: Option<String> = sqlx::query_scalar(
            // no-workspace-filter: the secret session digest selects the session and so its workspace
            "SELECT auth_method FROM browser_sessions WHERE session_digest = $1 AND revoked_at IS NULL",
        )
        .bind(session.as_ref())
        .fetch_optional(&self.pool)
        .await?;
        method
            .map(super::stored_code::<SessionAuthMethod>)
            .transpose()
    }

    /// The workspaces the account is an active member of, by name.
    pub async fn account_workspaces(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<AccountWorkspace>, RepositoryError> {
        // no-workspace-filter: lists the workspaces of the account that just signed in, so it may choose one
        // A demo workspace offers no single sign-on.
        let rows = sqlx::query("SELECT w.id, w.name, w.login_identifier, CASE WHEN w.demo THEN NULL ELSE p.display_name END AS provider, (p.password_sign_in IS DISTINCT FROM $2 OR EXISTS (SELECT 1 FROM role_grants g WHERE g.membership_id = m.id AND g.workspace_id = w.id AND g.role_id = $3 AND g.scope_type = 'workspace' AND g.scope_target_id = w.id)) AS password_allowed FROM workspace_memberships m JOIN workspaces w ON w.id = m.workspace_id LEFT JOIN workspace_identity_providers p ON p.workspace_id = w.id AND p.enabled WHERE m.user_id = $1 AND m.state = 'active' AND w.deleted_at IS NULL ORDER BY lower(w.name), w.login_identifier")
            .bind(user_id)
            .bind(PasswordSignIn::Owners.as_str())
            .bind(super::roles::OWNER_ROLE_ID)
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|row| {
                Ok(AccountWorkspace {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    login_identifier: row.try_get("login_identifier")?,
                    password_allowed: row.try_get("password_allowed")?,
                    provider: row.try_get("provider")?,
                })
            })
            .collect::<Result<_, sqlx::Error>>()
            .map_err(RepositoryError::from)
    }

    /// Spends a ticket that passed every step on a session in `workspace_id`,
    /// accepting the ticket's invitation on the way. A ticket for a named
    /// workspace signs in only there. A workspace the account does not
    /// belong to is refused like one that does not exist.
    pub async fn complete_sign_in_ticket(
        &self,
        digest: &SessionDigest,
        workspace_id: Uuid,
        id: Uuid,
        session: &SessionDigest,
        csrf: &SessionDigest,
        expires_at: DateTime<Utc>,
    ) -> Result<SignInTicket, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let ticket = sqlx::query(sqlx::AssertSqlSafe(format!(
            // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
            "SELECT {TICKET_COLUMNS} FROM sign_in_tickets t WHERE {LIVE_TICKET} FOR UPDATE"
        )))
        .bind(digest.as_ref())
        .fetch_optional(&mut *tx)
        .await?
        .as_ref()
        .map(ticket_from_row)
        .transpose()?
        .filter(SignInTicket::authenticated)
        .ok_or(RepositoryError::NotFound(SIGN_IN_TICKET))?;
        if ticket
            .workspace_id
            .is_some_and(|named| named != workspace_id)
        {
            return Err(RepositoryError::NotFound("workspace"));
        }
        let new = NewPasswordSession {
            session,
            csrf,
            expires_at,
            two_step_verified: ticket.two_step_method.is_some(),
        };
        match &ticket.invitation_digest {
            Some(invitation_digest) => {
                Self::lock_invitation_acceptance_on(&mut tx, invitation_digest).await?;
                Self::lock_workspace_for_session_on(&mut tx, workspace_id).await?;
                self.accept_invitation_on(&mut tx, invitation_digest, ticket.user_id)
                    .await?;
            }
            None => {
                // A suspended workspace says so, as its discovery does.
                Self::lock_workspace_for_session_on(&mut tx, workspace_id)
                    .await
                    .map_err(|error| match error {
                        RepositoryError::NotFound(_) => RepositoryError::NotFound("workspace"),
                        error => error,
                    })?;
            }
        }
        self.issue_login_session_on(&mut tx, id, &ticket, workspace_id, new)
            .await
            .map_err(|error| match error {
                RepositoryError::NotFound(_) => RepositoryError::NotFound("workspace"),
                error => error,
            })?;
        // no-workspace-filter: a sign-in ticket belongs to an account before it chooses a workspace, and its secret digest selects it
        sqlx::query("DELETE FROM sign_in_tickets WHERE ticket_digest = $1")
            .bind(digest.as_ref())
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await?;
        Ok(ticket)
    }

    /// Replaces a password session by one in another workspace of the same
    /// account. The new session keeps when and how its user signed in, so
    /// switching never extends the maximum session age, and whether that
    /// sign-in passed the second step. A session from a workspace's provider
    /// proves nothing to another workspace, so it cannot switch.
    pub async fn switch_browser_session(
        &self,
        switch: &WorkspaceSwitch<'_>,
    ) -> Result<Uuid, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_for_session_on(&mut tx, switch.target_workspace_id)
            .await
            .map_err(|_| RepositoryError::NotFound("workspace"))?;
        // no-workspace-filter: the secret session digest selects the session and so its workspace
        let previous = sqlx::query("SELECT user_id, workspace_id, auth_method, authenticated_at, issued_security_version, issued_credential_version, two_step_verified_at FROM browser_sessions WHERE session_digest = $1 AND revoked_at IS NULL AND expires_at > clock_timestamp() AND authenticated_at > clock_timestamp() - ($2 * interval '1 hour') FOR UPDATE")
            .bind(switch.previous.as_ref())
            .bind(SESSION_MAX_AGE_HOURS as f64)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(RepositoryError::NotFound("browser session"))?;
        let user_id: Uuid = previous.try_get("user_id")?;
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspace_memberships WHERE user_id = $1 AND workspace_id = $2 AND state = 'active')",
        )
        .bind(user_id)
        .bind(switch.target_workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        if !member {
            return Err(RepositoryError::NotFound("workspace"));
        }
        if previous.try_get::<Uuid, _>("workspace_id")? == switch.target_workspace_id {
            return Err(RepositoryError::NotFound("workspace"));
        }
        let auth_method: String = previous.try_get("auth_method")?;
        if auth_method != SessionAuthMethod::LocalPassword.as_str() {
            return Err(RepositoryError::WorkspaceSwitchNeedsSignIn);
        }
        if Self::passwords_restricted_on(&mut tx, switch.target_workspace_id).await?
            && !Self::active_owner_on(&mut tx, user_id, switch.target_workspace_id).await?
        {
            return Err(RepositoryError::WorkspaceSwitchNeedsSignIn);
        }
        sqlx::query(
            // no-workspace-filter: the secret session digest selects the session and so its workspace
            "UPDATE browser_sessions SET revoked_at = clock_timestamp() WHERE session_digest = $1",
        )
        .bind(switch.previous.as_ref())
        .execute(&mut *tx)
        .await?;
        let authenticated_at: DateTime<Utc> = previous.try_get("authenticated_at")?;
        let inserted = sqlx::query("INSERT INTO browser_sessions (id, user_id, workspace_id, auth_method, authenticated_at, issued_security_version, issued_credential_version, session_digest, csrf_digest, expires_at, two_step_verified_at) SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, LEAST($10, $5 + ($11 * interval '1 hour')), $12 WHERE EXISTS (SELECT 1 FROM users u JOIN local_password_credentials c ON c.user_id = u.id WHERE u.id = $2 AND u.kind = 'person' AND u.state = 'active' AND u.security_version = $6 AND c.credential_version = $7)")
            .bind(switch.id)
            .bind(user_id)
            .bind(switch.target_workspace_id)
            .bind(&auth_method)
            .bind(authenticated_at)
            .bind(previous.try_get::<i32, _>("issued_security_version")?)
            .bind(previous.try_get::<Option<i32>, _>("issued_credential_version")?)
            .bind(switch.session.as_ref())
            .bind(switch.csrf.as_ref())
            .bind(switch.expires_at)
            .bind(SESSION_MAX_AGE_HOURS as f64)
            .bind(previous.try_get::<Option<DateTime<Utc>>, _>("two_step_verified_at")?)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if inserted != 1 {
            return Err(RepositoryError::NotFound("browser session"));
        }
        self.commit_mutation(tx).await?;
        Ok(user_id)
    }
}
