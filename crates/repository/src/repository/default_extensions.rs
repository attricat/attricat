//! Which workspaces were given which default extensions; see
//! [`crate::default_extensions`].

use uuid::Uuid;

use super::{AttricatRepository, RepositoryError, SystemRepository};

impl SystemRepository {
    /// Active workspaces whose operator allows the extension and that were
    /// not given it yet, or only in part.
    pub(crate) async fn workspaces_awaiting_default_extension(
        &self,
        extension_id: &str,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: lists the workspaces that still wait for the extension, for the system worker
            r#"SELECT w.id FROM workspaces w
               WHERE w.deleted_at IS NULL AND w.suspended_at IS NULL
                 AND w.deletion_requested_at IS NULL
                 AND (w.extension_allowlist IS NULL OR $1 = ANY(w.extension_allowlist))
                 AND NOT EXISTS (SELECT 1 FROM workspace_default_extensions d
                                 WHERE d.workspace_id = w.id AND d.extension_id = $1
                                   AND d.completed_at IS NOT NULL)
               ORDER BY w.id"#,
        )
        .bind(extension_id)
        .fetch_all(&self.pool)
        .await?)
    }
}

impl AttricatRepository {
    /// Notes that the extension is being given to this workspace. Answers
    /// whether an earlier attempt had started and not finished.
    pub(crate) async fn begin_default_extension(
        &self,
        extension_id: &str,
    ) -> Result<bool, RepositoryError> {
        let started = sqlx::query(
            "INSERT INTO workspace_default_extensions (workspace_id, extension_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(started == 0)
    }

    /// The extension is the workspace's own from here on.
    pub(crate) async fn complete_default_extension(
        &self,
        extension_id: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query(
            "UPDATE workspace_default_extensions SET completed_at = now() WHERE workspace_id = $1 AND extension_id = $2",
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
