//! Demo workspaces: a public demo running as one workspace of a shared
//! installation, next to workspaces that hold real data.
//!
//! The operator turns `workspaces.demo` on through the workspace controls,
//! gives the workspace sample accounts whose shared password its sign-in page
//! publishes, and resets its data to a starting state on a timer. The HTTP
//! layer refuses, in a demo workspace only, the changes that would let one
//! visitor lock the others out, send mail or reach beyond the workspace.
//!
//! Account-wide actions (password reset, two-step login) have no workspace
//! to ask, so they ask about the account: a *demo account* is a sample
//! account of any workspace, or an account whose only active memberships are
//! in demo workspaces. See `docs/demo-workspaces.md`.

use attricat_domain::{states::MembershipState, task_queue::TaskKind};
use serde::Serialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, CATALOG_RESET_AUDIT_KEY, CatalogResetSummary, RepositoryError,
    RepositoryScope,
    catalog_reset::wipe,
    generations::{Generation, advance_generation},
    operator_workspaces::{WORKSPACE_STATE_SQL, operator_metadata, refuse_unless_active},
    stored_code,
    system_users::is_reserved_email,
};
use crate::account::{Password, hash_password};
use attricat_domain::states::WorkspaceState;

/// The built-in roles that get a sample account, least privileged first. The
/// owner never gets one: visitors share these accounts.
pub const SAMPLE_ACCOUNT_ROLES: [&str; 3] = ["viewer", "editor", "admin"];

const SAMPLE_ACCOUNTS_SET_ACTION: &str = "workspace.sample_accounts.set";
const SAMPLE_ACCOUNTS_WITHDRAWN_ACTION: &str = "workspace.sample_accounts.withdraw";
const DEMO_RESET_ACTION: &str = "workspace.demo_reset";

/// Sample sign-ins a demo workspace publishes. These values are public.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct WorkspaceSampleLogins {
    pub login_identifier: String,
    pub password: String,
    /// Ordered from least to most privileged.
    pub accounts: Vec<WorkspaceSampleAccount>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct WorkspaceSampleAccount {
    pub role: String,
    pub email: String,
}

/// A sample account's address: the role at the workspace's identifier, which
/// is unique on the installation, so two demo workspaces never share one.
pub fn sample_account_email(role: &str, login_identifier: &str) -> String {
    format!("{role}@{login_identifier}")
}

/// Whether the workspace publishes sample sign-ins.
pub(super) async fn has_sample_logins(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<bool, RepositoryError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workspace_sample_logins WHERE workspace_id = $1)",
    )
    .bind(workspace_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// Whether the user is a sample account of a workspace other than this one,
/// which must never become a member here.
pub(super) async fn sample_account_elsewhere(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    workspace_id: Uuid,
) -> Result<bool, RepositoryError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workspace_sample_accounts WHERE user_id = $1 AND workspace_id <> $2)",
    )
    .bind(user_id)
    .bind(workspace_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// Locks a workspace that exists and is in use, and refuses one that is not
/// a demo. Returns its login identifier.
async fn lock_demo_workspace(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<String, RepositoryError> {
    let row: Option<(String, bool, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT login_identifier, demo, {WORKSPACE_STATE_SQL} FROM workspaces \
         WHERE id = $1 AND deleted_at IS NULL FOR UPDATE"
    )))
    .bind(workspace_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (login_identifier, demo, state) = row.ok_or(RepositoryError::NotFound("workspace"))?;
    refuse_unless_active(stored_code::<WorkspaceState>(state)?)?;
    if !demo {
        return Err(RepositoryError::WorkspaceNotDemo);
    }
    Ok(login_identifier)
}

/// Ends every way a sample account signs in: its password, sessions and
/// tokens, and its membership. It stays a sample account, so it stays
/// restricted.
async fn retire_sample_account(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    user_id: Uuid,
) -> Result<(), RepositoryError> {
    sqlx::query("DELETE FROM local_password_credentials WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE browser_sessions SET revoked_at = clock_timestamp() WHERE workspace_id = $1 AND user_id = $2 AND revoked_at IS NULL")
        .bind(workspace_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE personal_api_tokens SET revoked_at = clock_timestamp() WHERE workspace_id = $1 AND user_id = $2 AND revoked_at IS NULL")
        .bind(workspace_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE workspace_memberships SET state = $3, updated_at = clock_timestamp() WHERE workspace_id = $1 AND user_id = $2 AND state <> $3")
        .bind(workspace_id)
        .bind(user_id)
        .bind(MembershipState::Inactive.as_str())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

impl<S: RepositoryScope> AttricatRepository<S> {
    /// Whether the operator made the workspace a demo. An unknown workspace
    /// is not one.
    pub async fn workspace_is_demo(&self, workspace_id: Uuid) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT demo FROM workspaces WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?
        .unwrap_or(false))
    }

    /// Whether the account is a demo account: a sample account of any
    /// workspace, or one whose only active memberships are in demo
    /// workspaces. Account-wide changes are refused for it, because its
    /// password may be public.
    pub async fn is_demo_account(&self, user_id: Uuid) -> Result<bool, RepositoryError> {
        // no-workspace-filter: an account spans workspaces; this asks about all of its memberships
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspace_sample_accounts WHERE user_id = $1) \
             OR (EXISTS (SELECT 1 FROM workspace_memberships m JOIN workspaces w ON w.id = m.workspace_id \
                         WHERE m.user_id = $1 AND m.state = $2 AND w.demo AND w.deleted_at IS NULL) \
                 AND NOT EXISTS (SELECT 1 FROM workspace_memberships m JOIN workspaces w ON w.id = m.workspace_id \
                                 WHERE m.user_id = $1 AND m.state = $2 AND NOT w.demo AND w.deleted_at IS NULL))",
        )
        .bind(user_id)
        .bind(MembershipState::Active.as_str())
        .fetch_one(&self.pool)
        .await?)
    }

    /// [`Self::is_demo_account`] for the account with this address; an
    /// unknown address is not one.
    pub async fn is_demo_account_email(&self, email: &str) -> Result<bool, RepositoryError> {
        let user_id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
            .bind(email.trim().to_lowercase())
            .fetch_optional(&self.pool)
            .await?;
        match user_id {
            Some(user_id) => self.is_demo_account(user_id).await,
            None => Ok(false),
        }
    }

    /// Gives a demo workspace one sample account per role in
    /// [`SAMPLE_ACCOUNT_ROLES`], all with `password`, and publishes them on
    /// its sign-in page. Repeating it with the same password changes
    /// nothing; a new password ends the accounts' sessions. An address that
    /// already belongs to another workspace's member is refused, so a sample
    /// account is never a member anywhere else.
    pub async fn set_workspace_sample_accounts(
        &self,
        workspace_id: Uuid,
        password: &str,
    ) -> Result<WorkspaceSampleLogins, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let login_identifier = lock_demo_workspace(&mut tx, workspace_id).await?;
        let unchanged: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspace_sample_logins WHERE workspace_id = $1 AND password = $2)",
        )
        .bind(workspace_id)
        .bind(password)
        .fetch_one(&mut *tx)
        .await?;
        let password_hash = if unchanged {
            None
        } else {
            Some(
                hash_password(&Password::new(password.to_owned())).map_err(|error| {
                    RepositoryError::InvalidBootstrapPassword(error.to_string())
                })?,
            )
        };
        let emails: Vec<String> = SAMPLE_ACCOUNT_ROLES
            .iter()
            .map(|role| sample_account_email(role, &login_identifier))
            .collect();
        // Accounts left from an earlier identifier stop signing in.
        let stale: Vec<Uuid> = sqlx::query_scalar(
            "SELECT s.user_id FROM workspace_sample_accounts s JOIN users u ON u.id = s.user_id \
             WHERE s.workspace_id = $1 AND u.email <> ALL($2)",
        )
        .bind(workspace_id)
        .bind(&emails)
        .fetch_all(&mut *tx)
        .await?;
        for user_id in stale {
            retire_sample_account(&mut tx, workspace_id, user_id).await?;
        }
        for (role, email) in SAMPLE_ACCOUNT_ROLES.iter().zip(&emails) {
            if is_reserved_email(email) {
                return Err(RepositoryError::InvalidLoginIdentifier);
            }
            // A sample account must belong to no other workspace, so this
            // looks at all of them.
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM users u WHERE u.email = $1 AND ( \
                    EXISTS (SELECT 1 FROM workspace_memberships m WHERE m.user_id = u.id AND m.workspace_id <> $2) \
                    OR EXISTS (SELECT 1 FROM workspace_sample_accounts s WHERE s.user_id = u.id AND s.workspace_id <> $2) \
                    OR EXISTS (SELECT 1 FROM workspace_invitations i WHERE i.invitee_email = u.email AND i.workspace_id <> $2 \
                               AND i.accepted_at IS NULL AND i.revoked_at IS NULL)))",
            )
            .bind(email)
            .bind(workspace_id)
            .fetch_one(&mut *tx)
            .await?;
            if taken {
                return Err(RepositoryError::SampleAccountTaken(email.clone()));
            }
            let role_id: Uuid =
                // no-workspace-filter: system roles are shared by all workspaces
                sqlx::query_scalar("SELECT id FROM roles WHERE code = $1 AND is_system")
                    .bind(role)
                    .fetch_one(&mut *tx)
                    .await?;
            super::bootstrap::ensure_workspace_role_grant(
                &mut tx,
                workspace_id,
                email,
                role_id,
                Uuid::new_v4(),
                Uuid::new_v4(),
                Uuid::new_v4(),
            )
            .await?;
            let user_id: Uuid = sqlx::query_scalar(
                "UPDATE users SET email_verified_at = COALESCE(email_verified_at, now()) WHERE email = $1 RETURNING id",
            )
            .bind(email)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query("UPDATE workspace_memberships SET state = $3, updated_at = clock_timestamp() WHERE workspace_id = $1 AND user_id = $2 AND state <> $3")
                .bind(workspace_id)
                .bind(user_id)
                .bind(MembershipState::Active.as_str())
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO workspace_sample_accounts (user_id, workspace_id, role_code) VALUES ($1, $2, $3) ON CONFLICT (user_id) DO NOTHING")
                .bind(user_id)
                .bind(workspace_id)
                .bind(role)
                .execute(&mut *tx)
                .await?;
            let credential_missing: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS (SELECT 1 FROM local_password_credentials WHERE user_id = $1)",
            )
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
            let password_hash = match (&password_hash, credential_missing) {
                (Some(hash), _) => hash.clone(),
                (None, true) => {
                    hash_password(&Password::new(password.to_owned())).map_err(|error| {
                        RepositoryError::InvalidBootstrapPassword(error.to_string())
                    })?
                }
                (None, false) => continue,
            };
            // A new credential version ends sessions the old password opened.
            sqlx::query(
                "INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2) \
                 ON CONFLICT (user_id) DO UPDATE SET password_hash = EXCLUDED.password_hash, \
                 credential_version = local_password_credentials.credential_version + 1, updated_at = clock_timestamp()",
            )
            .bind(user_id)
            .bind(password_hash.as_phc())
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "INSERT INTO workspace_sample_logins (workspace_id, password) VALUES ($1, $2) \
             ON CONFLICT (workspace_id) DO UPDATE SET password = EXCLUDED.password, updated_at = clock_timestamp() \
             WHERE workspace_sample_logins.password <> EXCLUDED.password",
        )
        .bind(workspace_id)
        .bind(password)
        .execute(&mut *tx)
        .await?;
        advance_generation(&mut tx, workspace_id, Generation::Access).await?;
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                SAMPLE_ACCOUNTS_SET_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(json!({ "accounts": emails, "password_changed": !unchanged })),
            )
            .commit_mutation(tx)
            .await?;
        self.workspace_sample_logins(workspace_id)
            .await?
            .ok_or(RepositoryError::NotFound("sample accounts"))
    }

    /// The sample sign-ins a workspace publishes, whether or not it can be
    /// signed in to now.
    pub async fn workspace_sample_logins(
        &self,
        workspace_id: Uuid,
    ) -> Result<Option<WorkspaceSampleLogins>, RepositoryError> {
        let published: Option<(String, String)> = sqlx::query_as(
            "SELECT w.login_identifier, l.password FROM workspace_sample_logins l \
             JOIN workspaces w ON w.id = l.workspace_id \
             WHERE l.workspace_id = $1 AND w.deleted_at IS NULL",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((login_identifier, password)) = published else {
            return Ok(None);
        };
        let mut accounts: Vec<WorkspaceSampleAccount> = sqlx::query_as(
            "SELECT s.role_code AS role, u.email FROM workspace_sample_accounts s \
             JOIN users u ON u.id = s.user_id \
             JOIN workspace_memberships m ON m.workspace_id = s.workspace_id AND m.user_id = s.user_id \
             WHERE s.workspace_id = $1 AND m.state = $2",
        )
        .bind(workspace_id)
        .bind(MembershipState::Active.as_str())
        .fetch_all(&self.pool)
        .await?;
        accounts.sort_by_key(|account| {
            SAMPLE_ACCOUNT_ROLES
                .iter()
                .position(|role| *role == account.role)
        });
        Ok(Some(WorkspaceSampleLogins {
            login_identifier,
            password,
            accounts,
        }))
    }

    /// The sample sign-ins for a sign-in page, by identifier: only an active
    /// demo workspace has any. Every other identifier, known or not, gets
    /// `None`, so the answer says nothing about which workspaces exist.
    pub async fn demo_sample_logins(
        &self,
        login_identifier: &str,
    ) -> Result<Option<WorkspaceSampleLogins>, RepositoryError> {
        let workspace_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM workspaces WHERE login_identifier = $1 AND demo \
             AND deleted_at IS NULL AND deletion_requested_at IS NULL AND suspended_at IS NULL",
        )
        .bind(login_identifier)
        .fetch_optional(&self.pool)
        .await?;
        match workspace_id {
            Some(workspace_id) => self.workspace_sample_logins(workspace_id).await,
            None => Ok(None),
        }
    }

    /// Stops publishing a workspace's sample sign-ins and ends the accounts'
    /// passwords, sessions, tokens and memberships. They stay sample accounts,
    /// so nobody can use them elsewhere. Returns whether there were any.
    pub async fn withdraw_workspace_sample_accounts(
        &self,
        workspace_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let found: Option<bool> = sqlx::query_scalar(
            "SELECT true FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?;
        found.ok_or(RepositoryError::NotFound("workspace"))?;
        let published = sqlx::query("DELETE FROM workspace_sample_logins WHERE workspace_id = $1")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0;
        let accounts: Vec<Uuid> = sqlx::query_scalar(
            "SELECT user_id FROM workspace_sample_accounts WHERE workspace_id = $1",
        )
        .bind(workspace_id)
        .fetch_all(&mut *tx)
        .await?;
        for user_id in &accounts {
            retire_sample_account(&mut tx, workspace_id, *user_id).await?;
        }
        if !published && accounts.is_empty() {
            return Ok(false);
        }
        advance_generation(&mut tx, workspace_id, Generation::Access).await?;
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                SAMPLE_ACCOUNTS_WITHDRAWN_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(json!({})),
            )
            .commit_mutation(tx)
            .await?;
        Ok(published)
    }
}

impl AttricatRepository {
    /// Returns a demo workspace to an empty catalog and takes back what
    /// visitors changed: everything a catalog reset deletes, plus every agent
    /// conversation, the sample accounts' API tokens, names, avatars and
    /// preferences. Members, roles, teams, installed extensions and settings
    /// outside the catalog stay. The caller applies the starting solution
    /// pack again afterwards.
    pub async fn reset_demo_workspace(&self) -> Result<CatalogResetSummary, RepositoryError> {
        let workspace_id = self.workspace_id();
        let mut tx = self.pool.begin().await?;
        lock_demo_workspace(&mut tx, workspace_id).await?;
        let mut summary = CatalogResetSummary::default();
        wipe(&mut tx, workspace_id, &mut summary).await?;

        // Conversation uploads lose their conversation; once no message
        // attaches them, file reconciliation deletes them.
        let uploads = sqlx::query(
            "UPDATE files SET conversation_upload_conversation_id = NULL, updated_at = now() \
             WHERE workspace_id = $1 AND conversation_upload_conversation_id IS NOT NULL",
        )
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        summary.updated("files", uploads);
        let runs = sqlx::query("DELETE FROM tasks WHERE workspace_id = $1 AND kind = $2")
            .bind(workspace_id)
            .bind(TaskKind::AgentRunV1.as_str())
            .execute(&mut *tx)
            .await?
            .rows_affected();
        summary.deleted("tasks", runs);
        // Runs, messages, tool calls and attachments cascade.
        let conversations = sqlx::query("DELETE FROM conversations WHERE workspace_id = $1")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        summary.deleted("conversations", conversations);

        let tokens = sqlx::query(
            "UPDATE personal_api_tokens t SET revoked_at = clock_timestamp() \
             FROM workspace_sample_accounts s \
             WHERE t.workspace_id = $1 AND s.workspace_id = t.workspace_id AND s.user_id = t.user_id \
               AND t.revoked_at IS NULL",
        )
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        summary.updated("personal_api_tokens", tokens);
        let avatars = sqlx::query(
            "UPDATE workspace_memberships m SET avatar_file_id = NULL, updated_at = clock_timestamp() \
             FROM workspace_sample_accounts s \
             WHERE m.workspace_id = $1 AND s.workspace_id = m.workspace_id AND s.user_id = m.user_id \
               AND m.avatar_file_id IS NOT NULL",
        )
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        summary.updated("workspace_memberships", avatars);
        // A sample account belongs to this workspace alone, so its profile is
        // the workspace's to reset.
        let profiles = sqlx::query(
            "UPDATE users u SET display_name = NULL, time_zone = NULL, language = NULL, \
                 color_mode = NULL, format_locale = NULL, updated_at = now() \
             FROM workspace_sample_accounts s \
             WHERE s.workspace_id = $1 AND s.user_id = u.id \
               AND (u.display_name IS NOT NULL OR u.time_zone IS NOT NULL OR u.language IS NOT NULL \
                    OR u.color_mode IS NOT NULL OR u.format_locale IS NOT NULL)",
        )
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        summary.updated("users", profiles);

        let counts = serde_json::to_value(&summary).expect("reset summary serializes");
        self.with_workspace_audit_action(
            DEMO_RESET_ACTION,
            json!({ "type": "workspace", "id": workspace_id }),
            operator_metadata(json!({})),
        )
        .commit_mutation_with_audit_metadata(tx, CATALOG_RESET_AUDIT_KEY, counts)
        .await?;
        self.recount_usage_after_catalog_change().await;
        Ok(summary)
    }
}
