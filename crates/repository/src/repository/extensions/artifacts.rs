//! Native, server and development artifacts of installed releases.

use super::*;

impl AttricatRepository {
    /// The installed release of an extension and its native artifact's ID,
    /// for a development build to replace.
    pub async fn extension_native_artifact(
        &self,
        extension_id: &str,
    ) -> Result<(Uuid, String), RepositoryError> {
        let release_id: Uuid = sqlx::query_scalar(
            "SELECT installed_release_id FROM extension_installations WHERE workspace_id = $1 AND extension_id = $2",
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("extension installation"))?;
        let manifest = self.cached_release_manifest(release_id).await?;
        let artifact = manifest.native_artifact().ok_or_else(|| {
            RepositoryError::InvalidExtension(
                "the installed release has no client_native artifact".into(),
            )
        })?;
        Ok((release_id, artifact.id.clone()))
    }

    /// The installed release of an extension that has a server component.
    pub async fn extension_server_release(
        &self,
        extension_id: &str,
    ) -> Result<Uuid, RepositoryError> {
        let release_id: Uuid = sqlx::query_scalar(
            "SELECT installed_release_id FROM extension_installations WHERE workspace_id = $1 AND extension_id = $2",
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("extension installation"))?;
        let manifest = self.cached_release_manifest(release_id).await?;
        if !manifest
            .artifacts
            .iter()
            .any(|artifact| artifact.kind == crate::extensions::ArtifactKind::ServerWasm)
        {
            return Err(RepositoryError::InvalidExtension(
                "the installed release has no server_wasm artifact".into(),
            ));
        }
        Ok(release_id)
    }

    /// Loads a stored development build in place of the release's server
    /// component from the next invocation on. Runs stay pinned to their
    /// release, so they pick the build up at their next batch.
    pub async fn record_extension_dev_server_artifact(
        &self,
        installed_release_id: Uuid,
        revision: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query("INSERT INTO extension_dev_server_artifacts (installed_release_id, revision) VALUES ($1, $2) ON CONFLICT (installed_release_id) DO UPDATE SET revision = EXCLUDED.revision, updated_at = clock_timestamp()")
            .bind(installed_release_id)
            .bind(revision)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Serves a stored development build in place of the release's native
    /// artifact. Advancing the extensions generation makes clients see the
    /// new revision on their next runtime read and restart the Worker.
    pub async fn record_extension_dev_artifact(
        &self,
        installed_release_id: Uuid,
        revision: &str,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("INSERT INTO extension_dev_artifacts (installed_release_id, revision) VALUES ($1, $2) ON CONFLICT (installed_release_id) DO UPDATE SET revision = EXCLUDED.revision, updated_at = clock_timestamp()")
            .bind(installed_release_id)
            .bind(revision)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("UPDATE workspaces SET extensions_generation = extensions_generation + 1, updated_at = clock_timestamp() WHERE id = $1")
            .bind(self.workspace_id())
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }
}
