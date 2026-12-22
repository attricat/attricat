//! Erasing a person's account at their request.
//!
//! An account spans workspaces, and what its owner wrote and did there
//! (records, comments, audit entries) belongs to those workspaces and keeps
//! pointing at the account. So the `users` row stays, but stops naming
//! anybody: its address becomes [`erased_account_email`], its name and
//! preferences are cleared, and everything that signs the account in or
//! gives it access is removed, in one transaction. The original address is
//! free again afterwards, for a new account that shares nothing with this
//! one.

use attricat_domain::states::MembershipState;
use serde::Serialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError, RepositoryScope,
    batch_memo::StagedAuditEvent,
    generations::{Generation, advance_generation},
    insert_audit_events,
    operator_workspaces::operator_metadata,
    roles::OWNER_ROLE_ID,
    system_users::RESERVED_EMAIL_DOMAIN,
};

const ACCOUNT_DELETED_ACTION: &str = "auth.account_delete";

/// The local part every erased account's address starts with.
const ERASED_ACCOUNT_EMAIL_PREFIX: &str = "deleted+";

/// The address an erased account keeps: unique, since `users.email` is, and
/// under the reserved domain, so nobody can be invited or sign in with it.
pub fn erased_account_email(user_id: Uuid) -> String {
    format!("{ERASED_ACCOUNT_EMAIL_PREFIX}{user_id}{RESERVED_EMAIL_DOMAIN}")
}

/// A workspace that stands in the way of erasing an account, or is affected
/// by it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct ErasureWorkspace {
    pub id: Uuid,
    pub name: String,
}

/// A workspace the account alone owns.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, sqlx::FromRow)]
pub struct SolelyOwnedWorkspace {
    pub id: Uuid,
    pub name: String,
    /// Somebody is named as paying for the workspace. It is never the
    /// account being erased, which is refused as a billing contact first,
    /// so the owner cannot close the workspace's billing themselves.
    pub has_billing_contact: bool,
}

/// Names as one phrase, for messages and translations.
pub(super) fn workspace_names<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    names.into_iter().collect::<Vec<_>>().join(", ")
}

impl ErasureWorkspace {
    pub(super) fn names(workspaces: &[Self]) -> String {
        workspace_names(workspaces.iter().map(|workspace| workspace.name.as_str()))
    }
}

impl SolelyOwnedWorkspace {
    pub(super) fn names(workspaces: &[Self]) -> String {
        workspace_names(workspaces.iter().map(|workspace| workspace.name.as_str()))
    }
}

/// Who asked for an account to be erased, which the audit entry records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountErasureActor {
    /// The person, signed in to their own account.
    Account,
    /// Whoever runs the deployment, acting on the person's request.
    Operator,
}

impl<S: RepositoryScope> AttricatRepository<S> {
    /// The person's account with this address, if it can be erased. Erased
    /// accounts, system users and demo sample accounts are nobody's.
    pub async fn erasable_account_id(&self, email: &str) -> Result<Option<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: an account belongs to no workspace, and a sample account of any workspace is not a person's
            "SELECT u.id FROM users u WHERE u.email = $1 AND u.kind = 'person' AND u.erased_at IS NULL AND NOT EXISTS (SELECT 1 FROM workspace_sample_accounts s WHERE s.user_id = u.id)",
        )
        .bind(email.trim().to_lowercase())
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Erases a person's account: it can never sign in again, belongs to no
    /// workspace, and names nobody. What the person created in a workspace
    /// stays there, attributed to a deleted user.
    ///
    /// Refused with [`RepositoryError::AccountSoleOwner`] while the account
    /// is the only active owner of a workspace, which would otherwise be
    /// left with nobody able to manage it. An unknown, already erased,
    /// system or sample account is `NotFound`.
    ///
    /// The person themselves is also refused, with
    /// [`RepositoryError::AccountBillingContact`], while their address is a
    /// workspace's billing contact: whoever bills for the workspace would
    /// go on charging somebody who can no longer sign in to it. The
    /// operator is not refused, since the request may come from someone who
    /// cannot hand billing over, and gets those workspaces back to settle
    /// their billing.
    pub async fn erase_account(
        &self,
        user_id: Uuid,
        actor: AccountErasureActor,
    ) -> Result<Vec<ErasureWorkspace>, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // Workspaces before memberships and credentials, as every
        // authority-changing path locks them.
        let workspace_ids = lock_account_workspaces(&mut tx, user_id).await?;
        let email: String = sqlx::query_scalar(
            // no-workspace-filter: an account belongs to no workspace, and a sample account of any workspace is not a person's
            "SELECT u.email FROM users u WHERE u.id = $1 AND u.kind = 'person' AND u.erased_at IS NULL AND NOT EXISTS (SELECT 1 FROM workspace_sample_accounts s WHERE s.user_id = u.id) FOR UPDATE OF u",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("account"))?;

        let billed: Vec<ErasureWorkspace> = sqlx::query_as(
            // Of any workspace: a billing contact need not be a member.
            "SELECT id, name FROM workspaces WHERE billing_contact_email = $1 AND deleted_at IS NULL AND deletion_requested_at IS NULL ORDER BY lower(name), id",
        )
        .bind(&email)
        .fetch_all(&mut *tx)
        .await?;
        if actor == AccountErasureActor::Account && !billed.is_empty() {
            return Err(RepositoryError::AccountBillingContact(billed));
        }

        let solely_owned: Vec<SolelyOwnedWorkspace> = sqlx::query_as(
            // no-workspace-filter: an account's ownership is checked in every workspace it belongs to
            "SELECT w.id, w.name, w.billing_contact_email IS NOT NULL AS has_billing_contact FROM workspace_memberships m \
             JOIN workspaces w ON w.id = m.workspace_id \
             JOIN role_grants g ON g.workspace_id = m.workspace_id AND g.membership_id = m.id \
                  AND g.role_id = $2 AND g.scope_type = 'workspace' AND g.scope_target_id = m.workspace_id \
             WHERE m.user_id = $1 AND m.state = $3 AND w.deleted_at IS NULL AND w.deletion_requested_at IS NULL \
               AND NOT EXISTS (SELECT 1 FROM role_grants og \
                               JOIN workspace_memberships om ON om.id = og.membership_id AND om.workspace_id = og.workspace_id \
                               WHERE og.workspace_id = m.workspace_id AND og.role_id = $2 AND og.scope_type = 'workspace' \
                                 AND og.scope_target_id = m.workspace_id AND om.state = $3 AND om.user_id <> $1) \
             ORDER BY lower(w.name), w.id",
        )
        .bind(user_id)
        .bind(OWNER_ROLE_ID)
        .bind(MembershipState::Active.as_str())
        .fetch_all(&mut *tx)
        .await?;
        if !solely_owned.is_empty() {
            return Err(RepositoryError::AccountSoleOwner(solely_owned));
        }

        remove_sign_in(&mut tx, user_id).await?;
        remove_access(&mut tx, user_id, &workspace_ids).await?;
        remove_personal_data(&mut tx, user_id, &email).await?;

        // The audit entry of each workspace the account leaves. A deleted
        // workspace keeps no log.
        let audited: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM workspaces WHERE id = ANY($1) AND deleted_at IS NULL ORDER BY id",
        )
        .bind(&workspace_ids)
        .fetch_all(&mut *tx)
        .await?;
        let events: Vec<StagedAuditEvent> = audited
            .into_iter()
            .map(|workspace_id| account_deleted_event(workspace_id, user_id, actor))
            .collect();
        insert_audit_events(&mut tx, &events).await?;
        tx.commit().await?;
        Ok(billed)
    }
}

/// Locks every workspace the account is a member of, in ID order, and
/// returns them. A membership accepted while waiting for the locks adds a
/// workspace, so the set is read again until it holds still.
async fn lock_account_workspaces(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Vec<Uuid>, RepositoryError> {
    loop {
        let workspace_ids = account_workspace_ids(tx, user_id).await?;
        sqlx::query("SELECT id FROM workspaces WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE")
            .bind(&workspace_ids)
            .execute(&mut **tx)
            .await?;
        if account_workspace_ids(tx, user_id).await? == workspace_ids {
            return Ok(workspace_ids);
        }
    }
}

async fn account_workspace_ids(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Vec<Uuid>, RepositoryError> {
    Ok(sqlx::query_scalar(
        // no-workspace-filter: an account's memberships are read in every workspace
        "SELECT workspace_id FROM workspace_memberships WHERE user_id = $1 ORDER BY workspace_id",
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?)
}

/// Removes every way the account signs in, and what its sign-ins left
/// behind: sessions and trusted browsers carry addresses and device names.
async fn remove_sign_in(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<(), RepositoryError> {
    for statement in [
        "DELETE FROM local_password_credentials WHERE user_id = $1",
        "DELETE FROM user_lifecycle_action_tokens WHERE user_id = $1",
        "DELETE FROM user_totp_credentials WHERE user_id = $1",
        "DELETE FROM user_recovery_codes WHERE user_id = $1",
        "DELETE FROM sign_in_devices WHERE user_id = $1",
        // no-workspace-filter: erasing an account ends its sign-ins in every workspace
        "DELETE FROM sign_in_tickets WHERE user_id = $1",
        // no-workspace-filter: erasing an account ends its sign-ins in every workspace
        "DELETE FROM cli_login_requests WHERE user_id = $1",
        // no-workspace-filter: erasing an account unlinks it from every workspace's provider
        "DELETE FROM external_identities WHERE user_id = $1",
        // no-workspace-filter: erasing an account ends its sessions in every workspace
        "DELETE FROM browser_sessions WHERE user_id = $1",
        // no-workspace-filter: erasing an account ends its onboarding in every workspace
        "DELETE FROM workspace_invitation_onboarding WHERE user_id = $1",
        // Agent runs keep naming the token that started them, so tokens
        // are revoked rather than deleted.
        // no-workspace-filter: erasing an account revokes its tokens in every workspace
        "UPDATE personal_api_tokens SET revoked_at = clock_timestamp() WHERE user_id = $1 AND revoked_at IS NULL",
    ] {
        sqlx::query(statement)
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Takes the account out of every workspace: its roles, teams and avatar
/// go, and the membership stays, inactive, so that people it was assigned
/// to or mentioned by still resolve to someone.
async fn remove_access(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    workspace_ids: &[Uuid],
) -> Result<(), RepositoryError> {
    sqlx::query(
        // no-workspace-filter: erasing an account removes its roles in every workspace
        "DELETE FROM role_grants g USING workspace_memberships m WHERE m.id = g.membership_id AND m.workspace_id = g.workspace_id AND m.user_id = $1",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        // no-workspace-filter: erasing an account removes it from the teams of every workspace
        "DELETE FROM team_members t USING workspace_memberships m WHERE m.id = t.membership_id AND m.workspace_id = t.workspace_id AND m.user_id = $1",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    // File reconciliation reclaims an avatar no membership refers to.
    sqlx::query(
        // no-workspace-filter: erasing an account ends its membership of every workspace
        "UPDATE workspace_memberships SET state = $2, avatar_file_id = NULL, updated_at = clock_timestamp() WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(MembershipState::Inactive.as_str())
    .execute(&mut **tx)
    .await?;
    // Cached workspace permissions are filed under the access generation.
    for workspace_id in workspace_ids {
        advance_generation(tx, *workspace_id, Generation::Access).await?;
    }
    Ok(())
}

/// Removes what only the person could see, and their name and address
/// wherever they are stored.
async fn remove_personal_data(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    email: &str,
) -> Result<(), RepositoryError> {
    let erased_email = erased_account_email(user_id);
    sqlx::query(
        // no-workspace-filter: erasing an account empties its inbox in every workspace
        "DELETE FROM user_notifications WHERE recipient_user_id = $1",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    // Searches saved for everyone stay; private ones had one reader.
    sqlx::query(
        // no-workspace-filter: erasing an account removes its private searches in every workspace
        "UPDATE saved_views SET deleted_at = clock_timestamp() WHERE owner_user_id = $1 AND visibility = 'private' AND deleted_at IS NULL",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    // Invitations name their invitee by address. Pending ones must not
    // reach a later account with the same address.
    sqlx::query(
        // no-workspace-filter: erasing an account withdraws its invitations to every workspace
        "UPDATE workspace_invitations SET invitee_email = $2, revoked_at = CASE WHEN accepted_at IS NULL THEN coalesce(revoked_at, clock_timestamp()) ELSE revoked_at END WHERE invitee_email = $1",
    )
    .bind(email)
    .bind(&erased_email)
    .execute(&mut **tx)
    .await?;
    // The address a workspace was created for is only needed until its
    // first owner has joined.
    sqlx::query(
        "UPDATE workspaces SET bootstrap_owner_email = NULL, updated_at = clock_timestamp() WHERE bootstrap_owner_email = $1",
    )
    .bind(email)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE users SET email = $2, display_name = NULL, state = 'inactive', email_verified_at = NULL, time_zone = NULL, language = NULL, color_mode = NULL, format_locale = NULL, security_version = security_version + 1, erased_at = clock_timestamp(), updated_at = clock_timestamp() WHERE id = $1",
    )
    .bind(user_id)
    .bind(&erased_email)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn account_deleted_event(
    workspace_id: Uuid,
    user_id: Uuid,
    actor: AccountErasureActor,
) -> StagedAuditEvent {
    let (actor_user_id, metadata) = match actor {
        AccountErasureActor::Account => (Some(user_id), json!({})),
        AccountErasureActor::Operator => (None, operator_metadata(json!({}))),
    };
    StagedAuditEvent {
        id: Uuid::new_v4(),
        workspace_id,
        actor_user_id,
        actor_token_id: None,
        request_id: Uuid::new_v4(),
        correlation_id: Uuid::new_v4(),
        action: ACCOUNT_DELETED_ACTION.to_owned(),
        authorization_scope: json!({ "type": "workspace" }),
        target: json!({ "type": "user", "id": user_id }),
        metadata,
        executor_type: "human",
        agent_run_id: None,
        agent_conversation_id: None,
        agent_tool_call_id: None,
        agent_tool_name: None,
        approval_decision: None,
        approved_by_user_id: None,
        changes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repository::system_users::is_reserved_email;

    #[test]
    fn erased_addresses_are_reserved_and_distinct() {
        let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
        assert!(is_reserved_email(&erased_account_email(first)));
        assert_ne!(erased_account_email(first), erased_account_email(second));
        // The address must pass the `users.email` check: lowercase, with a
        // local part.
        let email = erased_account_email(first);
        assert_eq!(email, email.to_lowercase());
        assert!(email.find('@').is_some_and(|at| at > 0));
    }

    #[test]
    fn workspace_names_are_listed_in_order() {
        let workspace = |name: &str| ErasureWorkspace {
            id: Uuid::new_v4(),
            name: name.to_owned(),
        };
        assert_eq!(
            ErasureWorkspace::names(&[workspace("Acme"), workspace("Globex")]),
            "Acme, Globex"
        );
    }
}
