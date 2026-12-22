use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError,
    generations::{Generation, advance_generation},
};
use attricat_domain::permissions::Permission;

#[derive(Debug, serde::Serialize, FromRow, schemars::JsonSchema)]
pub struct WorkspaceRole {
    pub id: Uuid,
    pub code: String,
    pub is_system: bool,
    pub permissions: Vec<String>,
    pub created_at: DateTime<Utc>,
}

/// A permission code with its description, as listed for role editing.
#[derive(Debug, serde::Serialize, FromRow, schemars::JsonSchema)]
pub struct PermissionInfo {
    pub code: String,
    pub description: String,
}

#[derive(Debug, serde::Serialize, FromRow, schemars::JsonSchema)]
pub struct WorkspaceGrantTarget {
    pub id: Uuid,
    pub label: String,
}

attricat_domain::code_enum! {
    /// What a role grant or invitation covers; its target is the workspace,
    /// a blueprint, a record or a context.
    pub enum GrantScope (UnknownGrantScope: "grant scope") {
        Workspace => "workspace",
        BlueprintFamily => "blueprint_family",
        Record => "record",
        ContextSubtree => "context_subtree",
    }
}

/// Built-in `owner` system role.
pub(super) const OWNER_ROLE_ID: Uuid = Uuid::from_u128(0x00000000000040008000000000000101);
/// Built-in `admin` system role.
pub(super) const ADMIN_ROLE_ID: Uuid = Uuid::from_u128(0x00000000000040008000000000000102);
/// System roles that receive newly bootstrapped administrative permissions.
pub(super) const OWNER_AND_ADMIN_ROLE_IDS: [Uuid; 2] = [OWNER_ROLE_ID, ADMIN_ROLE_ID];

/// Permissions installed by application code rather than migrations, so SQL
/// stays declarative. Owners and administrators hold all of them; editors
/// deliberately hold none (publication and unlock authority included).
const BUILTIN_PERMISSIONS: &[(Permission, &str)] = &[
    (
        Permission::AgentsRun,
        "Create, inspect, and decide conversational agent runs",
    ),
    (
        Permission::AgentsManage,
        "Configure how the agent proposes and applies changes",
    ),
    (Permission::AuditRead, "Read workspace audit events"),
    (
        Permission::ExtensionsRead,
        "Discover extension releases from trusted registries",
    ),
    (
        Permission::ExtensionsManage,
        "Manage trusted extension registries",
    ),
    (
        Permission::RecordsPublish,
        "Publish catalog records to channel contexts",
    ),
    (
        Permission::FilesHold,
        "Place and release retention holds on files",
    ),
    (
        Permission::RecordsUnlock,
        "Override status controls: unlock locked records and waive separation of duties",
    ),
    (
        Permission::WorkflowsRead,
        "Read workspace workflows and revisions",
    ),
    (
        Permission::WorkflowsManage,
        "Create and manage workspace workflows",
    ),
    (
        Permission::SolutionPacksManage,
        "Inspect and manage solution packs",
    ),
    (
        Permission::RulesRead,
        "Read workspace data quality rules and findings",
    ),
    (
        Permission::RulesManage,
        "Create and operate workspace data quality rules",
    ),
    (
        Permission::TagColorsManage,
        "Choose the colors of record system tags",
    ),
    (
        Permission::UsageRead,
        "Read workspace usage against its limits and receive usage warnings",
    ),
];

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Idempotently installs [`BUILTIN_PERMISSIONS`] and grants them to the
    /// owner and admin system roles, in one transaction.
    pub async fn ensure_builtin_permissions(&self) -> Result<(), RepositoryError> {
        let (codes, descriptions): (Vec<&str>, Vec<&str>) = BUILTIN_PERMISSIONS
            .iter()
            .map(|(permission, description)| (permission.as_str(), *description))
            .unzip();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO permissions (code, description) SELECT * FROM unnest($1::text[], $2::text[]) ON CONFLICT (code) DO NOTHING")
            .bind(&codes)
            .bind(&descriptions)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO role_permissions (role_id, permission_code) SELECT role_id, code FROM unnest($1::uuid[]) role_id CROSS JOIN unnest($2::text[]) code ON CONFLICT DO NOTHING")
            .bind(&OWNER_AND_ADMIN_ROLE_IDS[..])
            .bind(&codes)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Roles a workspace can grant, system roles first, each with its permissions.
const WORKSPACE_ROLES_SQL: &str = "SELECT r.id, r.code, r.is_system, coalesce(array_agg(rp.permission_code ORDER BY rp.permission_code) FILTER (WHERE rp.permission_code IS NOT NULL), ARRAY[]::text[]) AS permissions, r.created_at FROM roles r LEFT JOIN role_permissions rp ON rp.role_id = r.id WHERE r.is_system OR r.workspace_id = $1 GROUP BY r.id ORDER BY r.is_system DESC, r.code";

impl<S: super::RepositoryScope> AttricatRepository<S> {
    async fn require_permission(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        permission: Permission,
    ) -> Result<(), RepositoryError> {
        if self
            .is_authorized(actor_id, workspace_id, permission, None, None)
            .await?
        {
            Ok(())
        } else {
            Err(RepositoryError::NotFound("permission"))
        }
    }

    /// Serialize authority changes before taking role, membership or credential
    /// locks, then authorize against the committed state after any lock wait.
    /// NO KEY UPDATE preserves this ordering without blocking unrelated FK checks.
    pub(super) async fn lock_workspace_permission_on(
        connection: &mut sqlx::PgConnection,
        actor_id: Uuid,
        workspace_id: Uuid,
        permission: Permission,
    ) -> Result<(), RepositoryError> {
        sqlx::query("SELECT id FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(workspace_id)
            .execute(&mut *connection)
            .await?;
        if !Self::is_authorized_on(connection, actor_id, workspace_id, permission, None, None)
            .await?
        {
            return Err(RepositoryError::NotFound("permission"));
        }
        Ok(())
    }

    async fn validate_role_input_on(
        connection: &mut sqlx::PgConnection,
        actor_id: Uuid,
        workspace_id: Uuid,
        code: &str,
        permissions: &[String],
    ) -> Result<(), RepositoryError> {
        if !code.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            || !code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return Err(RepositoryError::InvalidCode);
        }
        // A role without permissions grants nothing to the members it is
        // granted to.
        if permissions.is_empty() {
            return Err(RepositoryError::RolePermissionsRequired);
        }
        let known: i64 =
            sqlx::query_scalar("SELECT count(*) FROM permissions WHERE code = ANY($1)")
                .bind(permissions)
                .fetch_one(&mut *connection)
                .await?;
        if known != permissions.len() as i64 {
            return Err(RepositoryError::NotFound("permission"));
        }
        // An actor may only delegate permissions it holds workspace-wide;
        // one query covers every requested permission.
        let requested: Vec<&str> = permissions.iter().map(String::as_str).collect();
        let held =
            Self::workspace_permissions_on(connection, actor_id, workspace_id, Some(&requested))
                .await?;
        if requested
            .iter()
            .any(|permission| !held.contains(*permission))
        {
            return Err(RepositoryError::NotFound("permission"));
        }
        Ok(())
    }

    pub(super) async fn roles_delegable_on(
        connection: &mut sqlx::PgConnection,
        actor_id: Uuid,
        workspace_id: Uuid,
        role_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM role_permissions requested WHERE requested.role_id = $3 AND NOT EXISTS (SELECT 1 FROM workspace_memberships m JOIN users u ON u.id=m.user_id JOIN workspaces w ON w.id=m.workspace_id JOIN role_grants g ON g.membership_id=m.id AND g.workspace_id=m.workspace_id JOIN role_permissions granted ON granted.role_id=g.role_id WHERE m.user_id=$1 AND m.workspace_id=$2 AND m.state='active' AND u.state='active' AND w.deleted_at IS NULL AND g.scope_type='workspace' AND g.scope_target_id=$2 AND granted.permission_code=requested.permission_code))")
            .bind(actor_id).bind(workspace_id).bind(role_id).fetch_one(connection).await?)
    }

    /// Whether `role_id` is a system role or one of the workspace's own.
    pub(super) async fn role_in_workspace_on(
        executor: impl sqlx::PgExecutor<'_>,
        workspace_id: Uuid,
        role_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM roles WHERE id = $1 AND (is_system OR workspace_id = $2))").bind(role_id).bind(workspace_id).fetch_one(executor).await?)
    }

    async fn insert_role_permissions_on(
        connection: &mut sqlx::PgConnection,
        role_id: Uuid,
        permissions: &[String],
    ) -> Result<(), RepositoryError> {
        sqlx::query("INSERT INTO role_permissions (role_id, permission_code) SELECT $1, code FROM unnest($2::text[]) code")
            .bind(role_id)
            .bind(permissions)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// Deletes a role that no grant or invitation refers to any more.
    async fn delete_role_on(
        connection: &mut sqlx::PgConnection,
        workspace_id: Uuid,
        role_id: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
            .bind(role_id)
            .execute(&mut *connection)
            .await?;
        sqlx::query("DELETE FROM roles WHERE id = $1 AND workspace_id = $2")
            .bind(role_id)
            .bind(workspace_id)
            .execute(connection)
            .await?;
        Ok(())
    }

    pub async fn list_workspace_roles(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Vec<WorkspaceRole>, RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::RolesManage)
            .await?;
        Ok(sqlx::query_as(WORKSPACE_ROLES_SQL)
            .bind(workspace_id)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn list_workspace_assignable_roles(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Vec<WorkspaceRole>, RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::MembersManage)
            .await?;
        Ok(sqlx::query_as(WORKSPACE_ROLES_SQL)
            .bind(workspace_id)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn list_workspace_permissions(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Vec<PermissionInfo>, RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::RolesManage)
            .await?;
        Ok(
            sqlx::query_as("SELECT code, description FROM permissions ORDER BY code")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    pub async fn list_workspace_token_permissions(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Vec<PermissionInfo>, RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::TokensManage)
            .await?;
        Ok(sqlx::query_as("SELECT p.code, p.description FROM permissions p WHERE EXISTS (SELECT 1 FROM workspace_memberships m JOIN role_grants g ON g.membership_id = m.id AND g.workspace_id = m.workspace_id JOIN role_permissions rp ON rp.role_id = g.role_id WHERE m.user_id = $1 AND m.workspace_id = $2 AND m.state = 'active' AND rp.permission_code = p.code) ORDER BY p.code").bind(actor_id).bind(workspace_id).fetch_all(&self.pool).await?)
    }

    pub async fn list_workspace_grant_targets(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        scope_type: &str,
    ) -> Result<Vec<WorkspaceGrantTarget>, RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::MembersManage)
            .await?;
        let scope =
            GrantScope::parse(scope_type).ok_or(RepositoryError::NotFound("grant scope"))?;
        let query = match scope {
            GrantScope::Workspace => "SELECT id, name AS label FROM workspaces WHERE id = $1",
            GrantScope::BlueprintFamily => {
                "SELECT id, code AS label FROM blueprints WHERE workspace_id = $1 ORDER BY code"
            }
            GrantScope::ContextSubtree => {
                "SELECT id, code AS label FROM attribute_contexts WHERE workspace_id = $1 ORDER BY code"
            }
            GrantScope::Record => {
                "SELECT id, id::text AS label FROM records WHERE workspace_id = $1 ORDER BY id"
            }
        };
        Ok(sqlx::query_as(query)
            .bind(workspace_id)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn create_workspace_role(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        code: &str,
        permissions: &[String],
    ) -> Result<Uuid, RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::RolesManage)
            .await?;
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_permission_on(
            &mut tx,
            actor_id,
            workspace_id,
            Permission::RolesManage,
        )
        .await?;
        Self::validate_role_input_on(&mut tx, actor_id, workspace_id, code, permissions).await?;
        self.ensure_token_can_delegate_on(&mut tx, actor_id, workspace_id, permissions)
            .await?;
        sqlx::query(
            "INSERT INTO roles (id, code, workspace_id, is_system) VALUES ($1, $2, $3, false)",
        )
        .bind(id)
        .bind(code)
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?;
        Self::insert_role_permissions_on(&mut tx, id, permissions).await?;
        self.commit_mutation(tx).await?;
        Ok(id)
    }

    pub async fn update_workspace_role(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        role_id: Uuid,
        code: &str,
        permissions: &[String],
    ) -> Result<(), RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::RolesManage)
            .await?;
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_permission_on(
            &mut tx,
            actor_id,
            workspace_id,
            Permission::RolesManage,
        )
        .await?;
        Self::validate_role_input_on(&mut tx, actor_id, workspace_id, code, permissions).await?;
        self.ensure_token_can_delegate_on(&mut tx, actor_id, workspace_id, permissions)
            .await?;
        if sqlx::query(
            "UPDATE roles SET code = $1 WHERE id = $2 AND workspace_id = $3 AND NOT is_system",
        )
        .bind(code)
        .bind(role_id)
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            != 1
        {
            return Err(RepositoryError::NotFound("workspace role"));
        }
        sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
            .bind(role_id)
            .execute(&mut *tx)
            .await?;
        Self::insert_role_permissions_on(&mut tx, role_id, permissions).await?;
        advance_generation(&mut tx, workspace_id, Generation::Access).await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    pub async fn duplicate_workspace_role(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        source_role_id: Uuid,
        code: &str,
    ) -> Result<Uuid, RepositoryError> {
        if !Self::role_in_workspace_on(&self.pool, workspace_id, source_role_id).await? {
            return Err(RepositoryError::NotFound("source role"));
        }
        let permissions: Vec<String> = sqlx::query_scalar("SELECT permission_code FROM role_permissions WHERE role_id = $1 ORDER BY permission_code").bind(source_role_id).fetch_all(&self.pool).await?;
        self.create_workspace_role(actor_id, workspace_id, code, &permissions)
            .await
    }

    pub async fn retire_workspace_role(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        role_id: Uuid,
        replacement_role_id: Option<Uuid>,
    ) -> Result<(), RepositoryError> {
        self.require_permission(actor_id, workspace_id, Permission::RolesManage)
            .await?;
        if role_id == OWNER_ROLE_ID || replacement_role_id == Some(role_id) {
            return Err(RepositoryError::NotFound("workspace-local role"));
        }
        let mut tx = self.pool.begin().await?;
        Self::lock_workspace_permission_on(
            &mut tx,
            actor_id,
            workspace_id,
            Permission::RolesManage,
        )
        .await?;
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM roles WHERE id = $1 AND workspace_id = $2 AND NOT is_system FOR UPDATE)").bind(role_id).bind(workspace_id).fetch_one(&mut *tx).await?;
        if !exists {
            return Err(RepositoryError::NotFound("workspace role"));
        }
        let grants: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM role_grants WHERE role_id = $1 AND workspace_id = $2",
        )
        .bind(role_id)
        .bind(workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        // Invitations keep their role after they are accepted, and the foreign
        // key refuses to delete it, so they need a replacement just as grants do.
        let invitations: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workspace_invitations WHERE role_id = $1 AND workspace_id = $2",
        )
        .bind(role_id)
        .bind(workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        let Some(replacement) = replacement_role_id else {
            if grants > 0 || invitations > 0 {
                return Err(RepositoryError::NotFound("replacement role"));
            };
            Self::delete_role_on(&mut tx, workspace_id, role_id).await?;
            advance_generation(&mut tx, workspace_id, Generation::Access).await?;
            self.commit_mutation(tx).await?;
            return Ok(());
        };
        self.ensure_token_can_delegate_role_on(&mut tx, actor_id, workspace_id, replacement)
            .await?;
        let valid = Self::role_in_workspace_on(&mut *tx, workspace_id, replacement).await?;
        if !valid || !Self::roles_delegable_on(&mut tx, actor_id, workspace_id, replacement).await?
        {
            return Err(RepositoryError::NotFound("replacement role"));
        }
        // Reassigned grants become owner grants only under the rules for
        // granting the owner role directly: an active owner grants it, and
        // only at workspace scope.
        if replacement == OWNER_ROLE_ID {
            let narrower_scope: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM role_grants WHERE role_id = $1 AND workspace_id = $2 AND (scope_type <> 'workspace' OR scope_target_id <> $2))")
                .bind(role_id)
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?;
            // Accepting a pending invitation would create such a grant later.
            let narrower_invitation: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM workspace_invitations WHERE role_id = $1 AND workspace_id = $2 AND accepted_at IS NULL AND revoked_at IS NULL AND (scope_type <> 'workspace' OR scope_target_id <> $2))")
                .bind(role_id)
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?;
            if narrower_scope
                || narrower_invitation
                || !Self::active_owner_on(&mut tx, actor_id, workspace_id).await?
            {
                return Err(RepositoryError::NotFound("replacement role"));
            }
        }
        sqlx::query("DELETE FROM role_grants old USING role_grants replacement WHERE old.role_id = $1 AND old.workspace_id = $3 AND replacement.role_id = $2 AND replacement.workspace_id = old.workspace_id AND replacement.membership_id = old.membership_id AND replacement.scope_type = old.scope_type AND replacement.scope_target_id = old.scope_target_id").bind(role_id).bind(replacement).bind(workspace_id).execute(&mut *tx).await?;
        sqlx::query("UPDATE role_grants SET role_id = $1 WHERE role_id = $2 AND workspace_id = $3")
            .bind(replacement)
            .bind(role_id)
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE workspace_invitations SET role_id = $1 WHERE role_id = $2 AND workspace_id = $3",
        )
        .bind(replacement)
        .bind(role_id)
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?;
        Self::delete_role_on(&mut tx, workspace_id, role_id).await?;
        advance_generation(&mut tx, workspace_id, Generation::Access).await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }
}
