//! Archiving record blueprints: an archived blueprint is offered neither for
//! new records nor as a choice, while its existing records keep working.

use super::*;
use crate::domain_events::{BLUEPRINT_ARCHIVED_V1, BLUEPRINT_RESTORED_V1};
use crate::model::BlueprintListing;
use attricat_blueprint::BlueprintKind;
use sqlx::{FromRow, Row, postgres::PgRow};

struct ListingRow(BlueprintListing);

impl<'r> FromRow<'r, PgRow> for ListingRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self(BlueprintListing {
            blueprint: Db::<Blueprint>::from_row(row)?.into_domain(),
            archived_at: row.try_get("archived_at")?,
        }))
    }
}

impl AttricatRepository {
    /// The latest revision of every blueprint, drafts and archived ones included.
    pub async fn list_blueprint_listings(&self) -> Result<Vec<BlueprintListing>, RepositoryError> {
        self.blueprint_listings(None, true, true).await
    }

    /// The latest revision of every record blueprint, the published one
    /// unless `include_drafts`; archived ones only with `include_archived`.
    pub async fn list_record_blueprint_listings(
        &self,
        include_drafts: bool,
        include_archived: bool,
    ) -> Result<Vec<BlueprintListing>, RepositoryError> {
        self.blueprint_listings(
            Some(BlueprintKind::Record),
            include_drafts,
            include_archived,
        )
        .await
    }

    async fn blueprint_listings(
        &self,
        kind: Option<BlueprintKind>,
        include_drafts: bool,
        include_archived: bool,
    ) -> Result<Vec<BlueprintListing>, RepositoryError> {
        let rows = sqlx::query_as::<_, ListingRow>(AssertSqlSafe(format!(
            r#"SELECT latest.*, ar.archived_at
               FROM (
                   SELECT DISTINCT ON (id) {BLUEPRINT_COLUMNS}
                   FROM blueprints
                   WHERE workspace_id = $1 AND deleted_at IS NULL
                     AND ($2::text IS NULL OR kind = $2)
                     AND ($3 OR status = $4)
                   ORDER BY id, version DESC
               ) latest
               LEFT JOIN blueprint_archives ar
                 ON ar.workspace_id = $1 AND ar.blueprint_id = latest.id
               WHERE $5 OR ar.blueprint_id IS NULL
               ORDER BY latest.id"#
        )))
        .bind(self.workspace_id.0)
        .bind(kind.as_ref().map(BlueprintKind::as_str))
        .bind(include_drafts)
        .bind(RevisionStatus::Published.as_str())
        .bind(include_archived)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|row| row.0).collect())
    }

    /// Archives a record blueprint. Refused while the current published
    /// revision of another blueprint that is not archived relates to it or
    /// owns its records, since those would offer a blueprint nobody can pick.
    /// Archiving an archived blueprint changes nothing.
    pub async fn archive_blueprint(
        &self,
        blueprint_id: Uuid,
    ) -> Result<BlueprintListing, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let blueprint = self
            .lock_current_blueprint(&mut transaction, blueprint_id)
            .await?;
        // Mixins are never offered for records, so only record blueprints
        // can be archived.
        if blueprint.kind != BlueprintKind::Record.as_str() {
            return Err(RepositoryError::NotFound("record blueprint"));
        }
        self.lock_workspace_for_archive_checks(&mut transaction)
            .await?;
        let users: Vec<String> = sqlx::query_scalar(
            r#"WITH latest AS (
                   SELECT DISTINCT ON (id) id, version, code FROM blueprints
                   WHERE workspace_id = $1 AND status = $4 AND deleted_at IS NULL
                   ORDER BY id, version DESC
               )
               SELECT DISTINCT latest.code
               FROM latest
               JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
                AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
               WHERE latest.id <> $2
                 AND NOT EXISTS (
                     SELECT 1 FROM blueprint_archives ar
                     WHERE ar.workspace_id = $1 AND ar.blueprint_id = latest.id
                 )
                 AND (a.target_blueprint_code = $3 OR $3 = ANY(a.target_blueprint_codes)
                      OR a.owned_blueprint_code = $3)
               ORDER BY latest.code"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(&blueprint.code)
        .bind(RevisionStatus::Published.as_str())
        .fetch_all(&mut *transaction)
        .await?;
        if !users.is_empty() {
            return Err(RepositoryError::BlueprintInUse(users));
        }
        let inserted: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
            r#"INSERT INTO blueprint_archives (workspace_id, blueprint_id, archived_by_user_id)
               VALUES ($1, $2, $3)
               ON CONFLICT (workspace_id, blueprint_id) DO NOTHING
               RETURNING archived_at"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(self.actor_user_id())
        .fetch_optional(&mut *transaction)
        .await?;
        let archived_at = match inserted {
            Some(archived_at) => archived_at,
            None => {
                sqlx::query_scalar(
                    "SELECT archived_at FROM blueprint_archives WHERE workspace_id = $1 AND blueprint_id = $2",
                )
                .bind(self.workspace_id.0)
                .bind(blueprint_id)
                .fetch_one(&mut *transaction)
                .await?
            }
        };
        self.finish_archive_change(
            transaction,
            inserted.is_some(),
            BLUEPRINT_ARCHIVED_V1,
            &blueprint,
        )
        .await?;
        Ok(BlueprintListing {
            blueprint,
            archived_at: Some(archived_at),
        })
    }

    /// Offers an archived blueprint again. Restoring a blueprint that is not
    /// archived changes nothing.
    pub async fn restore_blueprint(
        &self,
        blueprint_id: Uuid,
    ) -> Result<BlueprintListing, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let blueprint = self
            .lock_current_blueprint(&mut transaction, blueprint_id)
            .await?;
        let restored = sqlx::query(
            "DELETE FROM blueprint_archives WHERE workspace_id = $1 AND blueprint_id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            > 0;
        self.finish_archive_change(transaction, restored, BLUEPRINT_RESTORED_V1, &blueprint)
            .await?;
        Ok(BlueprintListing {
            blueprint,
            archived_at: None,
        })
    }

    /// The blueprint's latest revision, read after locking the blueprint
    /// against a concurrent archive, restore or new revision.
    /// Publication checks that its targets are not archived, and archiving
    /// that no published revision targets the blueprint. Each takes the
    /// workspace row before its check, as its generation advance does later
    /// anyway, so whichever runs second sees what the first committed.
    async fn lock_workspace_for_archive_checks(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<(), RepositoryError> {
        sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(self.workspace_id.0)
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }

    async fn lock_current_blueprint(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
    ) -> Result<Blueprint, RepositoryError> {
        self.lock_blueprint_family(transaction, blueprint_id)
            .await?;
        sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction)
        .await?
        .map(Db::into_domain)
        .ok_or(RepositoryError::NotFound("blueprint"))
    }

    async fn finish_archive_change(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        changed: bool,
        event_type: &str,
        blueprint: &Blueprint,
    ) -> Result<(), RepositoryError> {
        if !changed {
            return self.commit_mutation(transaction).await;
        }
        advance_generation(&mut transaction, self.workspace_id.0, Generation::Attricat).await?;
        self.commit_mutation_with_event(transaction, blueprint_event(self, event_type, blueprint))
            .await
    }

    /// Refuses a new record of an archived blueprint.
    pub(in super::super) async fn ensure_blueprint_not_archived(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
    ) -> Result<(), RepositoryError> {
        // A batch creates on the catalog as it found it, like the revisions
        // it resolves once.
        const MEMO: &str = "blueprint_not_archived";
        if self
            .batch_memo()
            .is_some_and(|memo| memo.cached::<()>(MEMO, &blueprint_id).is_some())
        {
            return Ok(());
        }
        let archived: Option<String> = sqlx::query_scalar(
            r#"SELECT b.code FROM blueprint_archives ar
               JOIN blueprints b ON b.workspace_id = ar.workspace_id AND b.id = ar.blueprint_id
               WHERE ar.workspace_id = $1 AND ar.blueprint_id = $2
               LIMIT 1"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .fetch_optional(&mut **transaction)
        .await?;
        match archived {
            Some(code) => Err(RepositoryError::BlueprintArchived(code)),
            None => {
                if let Some(memo) = self.batch_memo() {
                    memo.cache(MEMO, &blueprint_id, ());
                }
                Ok(())
            }
        }
    }

    /// Refuses to publish a revision that relates to or owns records of an
    /// archived blueprint, which nobody could pick or create.
    pub(in super::super) async fn ensure_targets_not_archived(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<(), RepositoryError> {
        self.lock_workspace_for_archive_checks(transaction).await?;
        let archived: Option<String> = sqlx::query_scalar(
            r#"SELECT b.code
               FROM attributes a
               CROSS JOIN LATERAL unnest(
                   a.target_blueprint_codes || ARRAY[a.target_blueprint_code, a.owned_blueprint_code]
               ) target(code)
               JOIN blueprints b ON b.workspace_id = a.workspace_id AND b.code = target.code
               JOIN blueprint_archives ar ON ar.workspace_id = b.workspace_id AND ar.blueprint_id = b.id
               WHERE a.workspace_id = $1 AND a.blueprint_id = $2 AND a.blueprint_version = $3
                 AND a.deleted_at IS NULL AND b.id <> $2
               ORDER BY b.code
               LIMIT 1"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(version)
        .fetch_optional(&mut **transaction)
        .await?;
        archived.map_or(Ok(()), |code| Err(RepositoryError::BlueprintArchived(code)))
    }
}
