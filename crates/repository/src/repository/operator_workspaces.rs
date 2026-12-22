//! Workspace provisioning for the deployment operator, who stands outside
//! every workspace. Each step can be repeated, so a retry after a failure at
//! any point finishes the job.

use attricat_domain::states::WorkspaceState;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError, WorkspaceUsage, roles::OWNER_ROLE_ID, stored_code,
    system_users::is_reserved_email, usage::operator_workspace_usages,
};

const LOGIN_IDENTIFIER_BYTES: std::ops::RangeInclusive<usize> = 3..=253;
const DOMAIN_LABEL_MAX_BYTES: usize = 63;
const TOP_LEVEL_LABEL_MIN_BYTES: usize = 2;
const WORKSPACE_GRANT_SCOPE: &str = "workspace";
pub(super) const OPERATOR_ACTOR: &str = "operator";
const WORKSPACE_CREATED_ACTION: &str = "workspace.create";
const OWNER_INVITED_ACTION: &str = "workspace.owner_invitation.create";
const WORKSPACE_SUSPENDED_ACTION: &str = "workspace.suspend";
const WORKSPACE_RESUMED_ACTION: &str = "workspace.resume";
const BILLING_CONTACT_CHANGED_ACTION: &str = "workspace.billing_contact.update";

const OPERATOR_WORKSPACE_COLUMNS: &str = "w.id, w.name, w.login_identifier, w.bootstrap_owner_email AS owner_email, \
     w.billing_contact_email, \
     EXISTS (SELECT 1 FROM role_grants g JOIN workspace_memberships m ON m.id = g.membership_id \
             WHERE g.workspace_id = w.id AND g.role_id = $1 AND m.state = 'active') AS has_active_owner, \
     (SELECT max(i.expires_at) FROM workspace_invitations i \
      WHERE i.workspace_id = w.id AND i.role_id = $1 AND i.accepted_at IS NULL \
        AND i.revoked_at IS NULL AND i.expires_at > clock_timestamp()) AS owner_invitation_expires_at, \
     CASE WHEN w.deletion_requested_at IS NOT NULL THEN 'deleting' \
          WHEN w.suspended_at IS NOT NULL THEN 'suspended' ELSE 'active' END AS state, \
     w.suspended_at, w.created_at, w.updated_at";

/// A workspace as the operator sees it.
#[derive(Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct OperatorWorkspace {
    pub id: Uuid,
    pub name: String,
    pub login_identifier: String,
    pub owner_email: Option<String>,
    /// The address of whoever pays for the workspace, when the operator
    /// has named one. Its account cannot be deleted by its owner meanwhile.
    pub billing_contact_email: Option<String>,
    pub has_active_owner: bool,
    pub owner_invitation_expires_at: Option<DateTime<Utc>>,
    #[sqlx(try_from = "String")]
    pub state: WorkspaceState,
    pub suspended_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Records and stored file bytes against the workspace's limits, which a
    /// control plane reads to invoice.
    #[sqlx(skip)]
    pub usage: Option<WorkspaceUsage>,
}

pub struct NewOperatorWorkspace<'a> {
    pub id: Uuid,
    pub name: &'a str,
    pub login_identifier: &'a str,
    pub owner_email: &'a str,
}

pub struct OwnerInvitation<'a> {
    pub id: Uuid,
    pub email: &'a str,
    pub display_name: Option<&'a str>,
    pub invitation_digest: Vec<u8>,
    pub action_digest: Vec<u8>,
    pub expires_at: DateTime<Utc>,
}

/// What an owner invitation does about an unexpired earlier one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnerInvitationPolicy {
    /// Leaves it in place and issues nothing, so a repeated create request
    /// does not send a second email.
    KeepPending,
    /// Revokes it, and refuses when the workspace already has an owner.
    ReplacePending,
}

/// A workspace's [`WorkspaceState`] as SQL over a `workspaces` row.
pub(super) const WORKSPACE_STATE_SQL: &str = "CASE WHEN deletion_requested_at IS NOT NULL THEN 'deleting' \
     WHEN suspended_at IS NOT NULL THEN 'suspended' ELSE 'active' END";

/// Refuses work that only makes sense for a workspace members can use.
pub(super) fn refuse_unless_active(state: WorkspaceState) -> Result<(), RepositoryError> {
    match state {
        WorkspaceState::Active => Ok(()),
        WorkspaceState::Suspended => Err(RepositoryError::WorkspaceSuspended),
        WorkspaceState::Deleting => Err(RepositoryError::WorkspaceDeletionInProgress),
    }
}

/// Mirrors the `workspaces_login_identifier_format_check` constraint, so a bad
/// value gets its own error instead of a constraint failure.
pub fn is_login_identifier(value: &str) -> bool {
    if !LOGIN_IDENTIFIER_BYTES.contains(&value.len()) {
        return false;
    }
    let mut labels = value.rsplit('.');
    let top_level = labels.next().unwrap_or_default();
    let mut domain = labels.peekable();
    (TOP_LEVEL_LABEL_MIN_BYTES..=DOMAIN_LABEL_MAX_BYTES).contains(&top_level.len())
        && top_level.bytes().all(|byte| byte.is_ascii_lowercase())
        && domain.peek().is_some()
        && domain.all(|label| {
            (1..=DOMAIN_LABEL_MAX_BYTES).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

/// The workspace slug, which people see as the namespace of its reusable
/// attributes. An identifier has no underscores, so distinct identifiers keep
/// distinct slugs.
fn workspace_slug(login_identifier: &str) -> String {
    login_identifier.replace('.', "_")
}

pub(super) fn operator_metadata(fields: Value) -> Value {
    let mut metadata = json!({ "actor": OPERATOR_ACTOR });
    if let (Some(metadata), Value::Object(fields)) = (metadata.as_object_mut(), fields) {
        metadata.extend(fields);
    }
    metadata
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Inserts a workspace and returns whether this call created it. The same
    /// ID with the same values is a repeat of an earlier request.
    pub async fn create_operator_workspace(
        &self,
        workspace: &NewOperatorWorkspace<'_>,
    ) -> Result<bool, RepositoryError> {
        if !is_login_identifier(workspace.login_identifier) {
            return Err(RepositoryError::InvalidLoginIdentifier);
        }
        if is_reserved_email(workspace.owner_email) {
            return Err(RepositoryError::InvitationInvalid);
        }
        let mut tx = self.pool.begin().await?;
        // A deleted workspace's ID stays taken, so a late retry of the
        // request that created it cannot bring it back empty.
        if Self::was_deleted_on(&mut tx, workspace.id).await? {
            return Err(RepositoryError::WorkspaceDeleted);
        }
        let inserted = sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier, bootstrap_owner_email) VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING")
            .bind(workspace.id)
            .bind(workspace_slug(workspace.login_identifier))
            .bind(workspace.name)
            .bind(workspace.login_identifier)
            .bind(workspace.owner_email)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        if inserted {
            self.for_workspace(workspace.id)
                .with_workspace_audit_action(
                    WORKSPACE_CREATED_ACTION,
                    json!({ "type": "workspace", "id": workspace.id }),
                    operator_metadata(json!({ "login_identifier": workspace.login_identifier })),
                )
                .commit_mutation(tx)
                .await?;
            return Ok(true);
        }
        let existing: Option<(String, String, Option<String>, String)> = sqlx::query_as(
            AssertSqlSafe(format!("SELECT name, login_identifier, bootstrap_owner_email, {WORKSPACE_STATE_SQL} FROM workspaces WHERE id = $1 AND deleted_at IS NULL")),
        )
        .bind(workspace.id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((name, login_identifier, owner_email, state)) = existing else {
            return Err(RepositoryError::LoginIdentifierTaken);
        };
        // Finishing an earlier request would invite an owner into a
        // workspace nobody can use.
        refuse_unless_active(stored_code(state)?)?;
        if name == workspace.name
            && login_identifier == workspace.login_identifier
            && owner_email.as_deref() == Some(workspace.owner_email)
        {
            Ok(false)
        } else {
            Err(RepositoryError::WorkspaceConflict)
        }
    }

    /// Stops members from using the workspace and pauses its background
    /// work. Nothing is deleted, and suspending again changes nothing.
    pub async fn suspend_workspace(&self, workspace_id: Uuid) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        match Self::lock_operator_workspace_on(&mut tx, workspace_id).await? {
            WorkspaceState::Active => {}
            WorkspaceState::Suspended => return Ok(()),
            WorkspaceState::Deleting => return Err(RepositoryError::WorkspaceDeletionInProgress),
        }
        sqlx::query("UPDATE workspaces SET suspended_at = clock_timestamp(), updated_at = clock_timestamp() WHERE id = $1")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                WORKSPACE_SUSPENDED_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(json!({})),
            )
            .commit_mutation(tx)
            .await
    }

    /// Lets members back in; paused background work continues. A workspace
    /// being deleted cannot come back.
    pub async fn resume_workspace(&self, workspace_id: Uuid) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        match Self::lock_operator_workspace_on(&mut tx, workspace_id).await? {
            WorkspaceState::Suspended => {}
            WorkspaceState::Active => return Ok(()),
            WorkspaceState::Deleting => return Err(RepositoryError::WorkspaceDeletionInProgress),
        }
        sqlx::query("UPDATE workspaces SET suspended_at = NULL, updated_at = clock_timestamp() WHERE id = $1")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                WORKSPACE_RESUMED_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(json!({})),
            )
            .commit_mutation(tx)
            .await
    }

    /// Names whoever pays for the workspace, or nobody. The address need not
    /// belong to a member. Repeating the same value changes nothing, and the
    /// audit entry leaves the address out, since the log outlives it.
    pub async fn set_billing_contact(
        &self,
        workspace_id: Uuid,
        email: Option<&str>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_operator_workspace_on(&mut tx, workspace_id).await?;
        let changed = sqlx::query("UPDATE workspaces SET billing_contact_email = $2, updated_at = clock_timestamp() WHERE id = $1 AND billing_contact_email IS DISTINCT FROM $2")
            .bind(workspace_id)
            .bind(email)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        if !changed {
            return Ok(());
        }
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                BILLING_CONTACT_CHANGED_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(json!({ "named": email.is_some() })),
            )
            .commit_mutation(tx)
            .await
    }

    /// The workspace's state, after locking it against session issue and
    /// other lifecycle changes.
    async fn lock_operator_workspace_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
    ) -> Result<WorkspaceState, RepositoryError> {
        let state: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT {WORKSPACE_STATE_SQL} FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE"
        )))
        .bind(workspace_id)
        .fetch_optional(&mut **tx)
        .await?;
        stored_code(state.ok_or(RepositoryError::NotFound("workspace"))?)
    }

    /// Locks a workspace against suspension and membership changes before a
    /// session, token or membership is issued in it. Members see a workspace
    /// being deleted as suspended. `missing` is the error for one that does
    /// not exist.
    pub(super) async fn lock_usable_workspace_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
        missing: RepositoryError,
    ) -> Result<(), RepositoryError> {
        let suspended: Option<bool> = sqlx::query_scalar(
            "SELECT suspended_at IS NOT NULL FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
        )
        .bind(workspace_id)
        .fetch_optional(&mut **tx)
        .await?;
        match suspended {
            None => Err(missing),
            Some(true) => Err(RepositoryError::WorkspaceSuspended),
            Some(false) => Ok(()),
        }
    }

    /// Fails with [`RepositoryError::WorkspaceSuspended`] while the operator
    /// has the workspace suspended. Public routes that a token ties to a
    /// workspace check this, since no member credential speaks for them.
    pub async fn ensure_workspace_not_suspended(
        &self,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let suspended: Option<bool> =
            sqlx::query_scalar("SELECT suspended_at IS NOT NULL FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_optional(&self.pool)
                .await?;
        if suspended == Some(true) {
            return Err(RepositoryError::WorkspaceSuspended);
        }
        Ok(())
    }

    pub(super) async fn was_deleted_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM workspace_deletions WHERE id = $1)")
                .bind(workspace_id)
                .fetch_one(&mut **tx)
                .await?,
        )
    }

    pub async fn operator_workspace(
        &self,
        workspace_id: Uuid,
    ) -> Result<Option<OperatorWorkspace>, RepositoryError> {
        let workspace: Option<OperatorWorkspace> = sqlx::query_as(AssertSqlSafe(format!(
            // no-workspace-filter: the operator API names the workspace by w.id and its counts follow it
            "SELECT {OPERATOR_WORKSPACE_COLUMNS} FROM workspaces w WHERE w.id = $2 AND w.deleted_at IS NULL"
        )))
        .bind(OWNER_ROLE_ID)
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(mut workspace) = workspace else {
            return Ok(None);
        };
        self.add_operator_usage(std::slice::from_mut(&mut workspace))
            .await?;
        Ok(Some(workspace))
    }

    async fn add_operator_usage(
        &self,
        workspaces: &mut [OperatorWorkspace],
    ) -> Result<(), RepositoryError> {
        if workspaces.is_empty() {
            return Ok(());
        }
        let ids: Vec<Uuid> = workspaces.iter().map(|workspace| workspace.id).collect();
        let mut connection = self.pool.acquire().await?;
        let mut usages = operator_workspace_usages(&mut connection, &ids).await?;
        for workspace in workspaces {
            workspace.usage = usages.remove(&workspace.id);
        }
        Ok(())
    }

    /// One page of workspaces, oldest first, and whether more follow.
    pub async fn list_operator_workspaces(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<OperatorWorkspace>, bool), RepositoryError> {
        let mut workspaces: Vec<OperatorWorkspace> = sqlx::query_as(AssertSqlSafe(format!(
            // no-workspace-filter: the operator API lists every workspace
            "SELECT {OPERATOR_WORKSPACE_COLUMNS} FROM workspaces w WHERE w.deleted_at IS NULL ORDER BY w.created_at, w.id LIMIT $2 OFFSET $3"
        )))
        .bind(OWNER_ROLE_ID)
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        let has_more = workspaces.len() as i64 > limit;
        workspaces.truncate(limit as usize);
        self.add_operator_usage(&mut workspaces).await?;
        Ok((workspaces, has_more))
    }

    /// Whether no owner can get in: none has a password and no provider is
    /// enabled to sign them in. Only then may the operator invite another
    /// owner into a workspace that has one.
    async fn owners_are_locked_out_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM role_grants g JOIN workspace_memberships m ON m.id = g.membership_id JOIN local_password_credentials c ON c.user_id = m.user_id WHERE g.workspace_id = $1 AND g.role_id = $2 AND m.state = 'active') AND NOT EXISTS (SELECT 1 FROM workspace_identity_providers WHERE workspace_id = $1 AND enabled)",
        )
        .bind(workspace_id)
        .bind(OWNER_ROLE_ID)
        .fetch_one(&mut **tx)
        .await?)
    }

    /// Issues the invitation that makes someone the workspace's first owner,
    /// authored by its system user because no person is acting. Returns
    /// whether the invitee must set a password, or `None` when the policy
    /// left things as they are.
    pub async fn issue_owner_invitation(
        &self,
        workspace_id: Uuid,
        invitation: OwnerInvitation<'_>,
        policy: OwnerInvitationPolicy,
    ) -> Result<Option<bool>, RepositoryError> {
        if is_reserved_email(invitation.email) {
            return Err(RepositoryError::InvitationInvalid);
        }
        let mut tx = self.pool.begin().await?;
        Self::lock_invitation_changes_on(&mut tx, workspace_id).await?;
        let (has_owner, has_pending): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM role_grants g JOIN workspace_memberships m ON m.id = g.membership_id WHERE g.workspace_id = $1 AND g.role_id = $2 AND m.state = 'active'), EXISTS (SELECT 1 FROM workspace_invitations WHERE workspace_id = $1 AND role_id = $2 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > clock_timestamp())",
        )
        .bind(workspace_id)
        .bind(OWNER_ROLE_ID)
        .fetch_one(&mut *tx)
        .await?;
        match policy {
            OwnerInvitationPolicy::KeepPending if has_owner || has_pending => return Ok(None),
            OwnerInvitationPolicy::ReplacePending
                if has_owner && !Self::owners_are_locked_out_on(&mut tx, workspace_id).await? =>
            {
                return Err(RepositoryError::WorkspaceOwnerExists);
            }
            OwnerInvitationPolicy::KeepPending => {}
            OwnerInvitationPolicy::ReplacePending => {
                Self::revoke_pending_owner_invitations_on(&mut tx, workspace_id).await?;
                sqlx::query("UPDATE workspaces SET bootstrap_owner_email = $2, updated_at = clock_timestamp() WHERE id = $1")
                    .bind(workspace_id)
                    .bind(invitation.email)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        let inviter: Option<Uuid> =
            sqlx::query_scalar("SELECT system_user_id FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?;
        let inviter = inviter.ok_or(RepositoryError::NotFound("system user"))?;
        let user = Self::upsert_invited_user_on(&mut tx, invitation.email, invitation.display_name)
            .await?;
        Self::insert_invitation_on(
            &mut tx,
            &user,
            inviter,
            workspace_id,
            invitation.email,
            (
                invitation.id,
                OWNER_ROLE_ID,
                WORKSPACE_GRANT_SCOPE.to_owned(),
                workspace_id,
                invitation.invitation_digest,
                invitation.expires_at,
            ),
            Some(invitation.action_digest),
        )
        .await?;
        // Saved searches a pack seeded for an earlier invitee who never
        // joined go to the person who is now to become the owner.
        let handed_over = if has_owner {
            0
        } else {
            AttricatRepository::hand_over_unclaimed_saved_views_on(
                &mut tx,
                workspace_id,
                user.user_id,
            )
            .await?
        };
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                OWNER_INVITED_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(if handed_over == 0 {
                    json!({ "invitation_id": invitation.id })
                } else {
                    json!({
                        "invitation_id": invitation.id,
                        "saved_searches_handed_over": handed_over,
                    })
                }),
            )
            .commit_mutation(tx)
            .await?;
        Ok(Some(!user.credential_exists))
    }

    /// Withdraws an owner invitation whose email could not be sent. Only
    /// digests are stored, so a later attempt must issue a new one.
    pub async fn revoke_pending_owner_invitations(
        &self,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::lock_invitation_changes_on(&mut tx, workspace_id).await?;
        Self::revoke_pending_owner_invitations_on(&mut tx, workspace_id).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn revoke_pending_owner_invitations_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE user_lifecycle_action_tokens a SET revoked_at = clock_timestamp() FROM workspace_invitation_onboarding o JOIN workspace_invitations i ON i.id = o.invitation_id WHERE a.token_digest = o.action_token_digest AND o.workspace_id = $1 AND i.role_id = $2 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND a.consumed_at IS NULL AND a.revoked_at IS NULL")
            .bind(workspace_id)
            .bind(OWNER_ROLE_ID)
            .execute(&mut **tx)
            .await?;
        sqlx::query("UPDATE workspace_invitations SET revoked_at = clock_timestamp() WHERE workspace_id = $1 AND role_id = $2 AND accepted_at IS NULL AND revoked_at IS NULL")
            .bind(workspace_id)
            .bind(OWNER_ROLE_ID)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{is_login_identifier, workspace_slug};

    #[test]
    fn login_identifiers_match_the_database_format() {
        for valid in [
            "acme.example",
            "a.co",
            "default.local",
            "a-b.c-d.example",
            "x1.y2.example",
        ] {
            assert!(is_login_identifier(valid), "{valid}");
        }
        let long_label = format!("{}.example", "a".repeat(64));
        let too_long = format!("{}.example", vec!["a".repeat(60); 5].join("."));
        for invalid in [
            "",
            "ab",
            "example",
            "Acme.example",
            "acme..example",
            ".example",
            "acme.",
            "-acme.example",
            "acme-.example",
            "acme.c0m",
            "acme.c",
            "ac me.example",
            "acme_co.example",
            long_label.as_str(),
            too_long.as_str(),
        ] {
            assert!(!is_login_identifier(invalid), "{invalid}");
        }
    }

    #[test]
    fn slugs_stay_distinct_for_distinct_identifiers() {
        assert_eq!(workspace_slug("acme.example"), "acme_example");
        assert_ne!(workspace_slug("a-b.example"), workspace_slug("a.b-example"));
    }
}
