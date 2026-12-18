//! Host resources extensions use outside their own data: operator-lowered
//! request budgets of host-permission rules, and public file links an
//! extension issues for records' files.

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{AttricatRepository, PUBLIC_FILE_LINK_GRANTS, RepositoryError};

impl AttricatRepository {
    /// The operator-lowered budget of a host-permission rule, if any.
    pub async fn extension_host_permission_budget(
        &self,
        extension_id: &str,
        host_permission_id: &str,
    ) -> Result<Option<(i32, i32)>, RepositoryError> {
        Ok(sqlx::query_as("SELECT requests,per_seconds FROM extension_host_permission_budgets WHERE workspace_id=$1 AND extension_id=$2 AND host_permission_id=$3")
            .bind(self.workspace_id()).bind(extension_id).bind(host_permission_id)
            .fetch_optional(&self.pool).await?)
    }

    /// Every operator-lowered budget of an extension.
    pub async fn extension_host_permission_budgets(
        &self,
        extension_id: &str,
    ) -> Result<Vec<(String, i32, i32)>, RepositoryError> {
        Ok(sqlx::query_as("SELECT host_permission_id,requests,per_seconds FROM extension_host_permission_budgets WHERE workspace_id=$1 AND extension_id=$2 ORDER BY host_permission_id")
            .bind(self.workspace_id()).bind(extension_id)
            .fetch_all(&self.pool).await?)
    }

    /// Sets (or with `None` clears) an operator-lowered budget.
    pub async fn set_extension_host_permission_budget(
        &self,
        extension_id: &str,
        host_permission_id: &str,
        budget: Option<(i32, i32)>,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        match budget {
            Some((requests, per_seconds)) => {
                sqlx::query("INSERT INTO extension_host_permission_budgets(workspace_id,extension_id,host_permission_id,requests,per_seconds) VALUES($1,$2,$3,$4,$5) ON CONFLICT(workspace_id,extension_id,host_permission_id) DO UPDATE SET requests=$4,per_seconds=$5,updated_at=clock_timestamp()")
                    .bind(self.workspace_id()).bind(extension_id).bind(host_permission_id)
                    .bind(requests).bind(per_seconds)
                    .execute(&mut *transaction).await?;
            }
            None => {
                sqlx::query("DELETE FROM extension_host_permission_budgets WHERE workspace_id=$1 AND extension_id=$2 AND host_permission_id=$3")
                    .bind(self.workspace_id()).bind(extension_id).bind(host_permission_id)
                    .execute(&mut *transaction).await?;
            }
        }
        self.write_audit_event(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Issues a public link to a file for `lifetime`. Only the token's
    /// SHA-256 is stored; the token itself is returned once.
    ///
    /// The installation is share-locked and must still be enabled at
    /// `expected_release_id` with every [`PUBLIC_FILE_LINK_GRANTS`] grant, so
    /// a disable, removal or grant revocation that revokes the extension's
    /// links either waits for this link and revokes it, or refuses it.
    pub async fn create_extension_file_link(
        &self,
        extension_id: &str,
        expected_release_id: Uuid,
        file_id: Uuid,
        record_id: Uuid,
        token_sha256: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let installation_id: Option<Uuid> = sqlx::query_scalar(concat!("SELECT i.id FROM extension_installations i JOIN workspaces w ON w.id = i.workspace_id WHERE i.workspace_id = $1 AND i.extension_id = $2 AND i.installed_release_id = $3 AND i.state = 'enabled' AND ", crate::repository::workspace_admits_installation!(), " FOR SHARE OF i"))
            .bind(self.workspace_id()).bind(extension_id).bind(expected_release_id)
            .fetch_optional(&mut *transaction).await?;
        let granted: i64 = sqlx::query_scalar("SELECT count(DISTINCT grant_id) FROM extension_grants WHERE installation_id = $1 AND grant_kind = $2 AND grant_id = ANY($3)")
            .bind(installation_id).bind(super::extensions::GRANT_KIND_CAPABILITY).bind(&PUBLIC_FILE_LINK_GRANTS[..])
            .fetch_one(&mut *transaction).await?;
        if installation_id.is_none() || granted != PUBLIC_FILE_LINK_GRANTS.len() as i64 {
            return Err(RepositoryError::InvalidExtension(
                "release is not currently authorized to issue file links".into(),
            ));
        }
        sqlx::query("INSERT INTO extension_file_links(id,workspace_id,extension_id,file_id,record_id,token_sha256,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(Uuid::new_v4()).bind(self.workspace_id()).bind(extension_id)
            .bind(file_id).bind(record_id).bind(token_sha256).bind(expires_at)
            .execute(&mut *transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Revokes every live link an extension issued. Disabling, quarantining
    /// and removing an extension call it in their transaction, so enabling
    /// the extension again never revives a link.
    pub(crate) async fn revoke_extension_file_links(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        extension_id: &str,
    ) -> Result<u64, RepositoryError> {
        Ok(sqlx::query("UPDATE extension_file_links SET revoked_at=clock_timestamp() WHERE workspace_id=$1 AND extension_id=$2 AND revoked_at IS NULL AND expires_at>clock_timestamp()")
            .bind(self.workspace_id()).bind(extension_id)
            .execute(&mut **transaction).await?.rows_affected())
    }
}

impl AttricatRepository<super::SystemScope> {
    /// Resolves a public file link token (by its SHA-256) across workspaces.
    /// Returns the workspace, file, issuing extension and record of a live
    /// link; the caller checks the grant and that the record still references
    /// the file.
    pub async fn resolve_extension_file_link(
        &self,
        token_sha256: &str,
    ) -> Result<Option<(Uuid, Uuid, String, Uuid)>, RepositoryError> {
        // no-workspace-filter: public route: the secret link token selects the file link and so its workspace
        Ok(sqlx::query_as("SELECT l.workspace_id,l.file_id,l.extension_id,l.record_id FROM extension_file_links l JOIN files f ON f.id=l.file_id AND f.workspace_id=l.workspace_id WHERE l.token_sha256=$1 AND l.revoked_at IS NULL AND l.expires_at>clock_timestamp() AND f.deleted_at IS NULL")
            .bind(token_sha256)
            .fetch_optional(&self.pool).await?)
    }
}
