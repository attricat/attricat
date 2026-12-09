//! Archiving record blueprints: an archived blueprint is offered neither for
//! new records nor as a choice, while its existing records keep working.

use super::*;
use crate::domain_events::{BLUEPRINT_ARCHIVED_V1, BLUEPRINT_RESTORED_V1};
use crate::model::BlueprintListing;
use attricat_blueprint::BlueprintKind;
use sqlx::{FromRow, Row, postgres::PgRow};

/// Each blueprint's current revision and its archive time, read with
/// [`ListingRow`]. Binds the workspace.
const LISTING_SQL: &str = r#"SELECT DISTINCT ON (b.id)
        b.id, b.code, b.name, b.kind, b.version, b.views, b.includes, b.record_schema, b.status,
        b.published_at, b.created_at, b.updated_at, b.deleted_at, b.definition, b.definition_hash,
        b.movements, b.duplicate, ar.archived_at
   FROM blueprints b
   LEFT JOIN blueprint_archives ar ON ar.workspace_id = b.workspace_id AND ar.blueprint_id = b.id
   WHERE b.deleted_at IS NULL AND b.workspace_id = $1"#;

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
        self.blueprint_listings("TRUE", true, true).await
    }

    /// The current revision of every record blueprint, the published one
    /// unless `include_drafts`; archived ones only with `include_archived`.
    pub async fn list_record_blueprint_listings(
        &self,
        include_drafts: bool,
        include_archived: bool,
    ) -> Result<Vec<BlueprintListing>, RepositoryError> {
        self.blueprint_listings("b.kind = 'record'", include_drafts, include_archived)
            .await
    }

    async fn blueprint_listings(
        &self,
        kind_filter: &'static str,
        include_drafts: bool,
        include_archived: bool,
    ) -> Result<Vec<BlueprintListing>, RepositoryError> {
        let rows = sqlx::query_as::<_, ListingRow>(AssertSqlSafe(format!(
            r#"{LISTING_SQL}
                 AND {kind_filter}
                 AND ($2 OR b.status = 'published')
                 AND ($3 OR ar.blueprint_id IS NULL)
               ORDER BY b.id, b.version DESC"#
        )))
        .bind(self.workspace_id.0)
        .bind(include_drafts)
        .bind(include_archived)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|row| row.0).collect())
    }

    async fn blueprint_listing(
        &self,
        blueprint_id: Uuid,
    ) -> Result<BlueprintListing, RepositoryError> {
        sqlx::query_as::<_, ListingRow>(AssertSqlSafe(format!(
            "{LISTING_SQL} AND b.id = $2 ORDER BY b.id, b.version DESC"
        )))
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .fetch_optional(&self.pool)
        .await?
        .map(|row| row.0)
        .ok_or(RepositoryError::NotFound("blueprint"))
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
        let users: Vec<String> = sqlx::query_scalar(
            r#"WITH latest AS (
                   SELECT DISTINCT ON (id) id, version, code FROM blueprints
                   WHERE workspace_id = $1 AND status = 'published' AND deleted_at IS NULL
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
        .fetch_all(&mut *transaction)
        .await?;
        if !users.is_empty() {
            return Err(RepositoryError::BlueprintInUse(users));
        }
        let archived = sqlx::query(
            r#"INSERT INTO blueprint_archives (workspace_id, blueprint_id, archived_by_user_id)
               VALUES ($1, $2, $3)
               ON CONFLICT (workspace_id, blueprint_id) DO NOTHING"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(
            self.audit_context
                .as_ref()
                .and_then(|audit| audit.actor_user_id),
        )
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            > 0;
        self.finish_archive_change(transaction, archived, BLUEPRINT_ARCHIVED_V1, &blueprint)
            .await?;
        self.blueprint_listing(blueprint_id).await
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
        self.blueprint_listing(blueprint_id).await
    }

    /// The blueprint's current revision, its rows locked against a
    /// concurrent archive, restore or publication.
    async fn lock_current_blueprint(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
    ) -> Result<Blueprint, RepositoryError> {
        sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC
               FOR UPDATE"#
        )))
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?
        .into_domain()
        .into_iter()
        .next()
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
            None => Ok(()),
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
        match archived {
            Some(code) => Err(RepositoryError::BlueprintArchived(code)),
            None => Ok(()),
        }
    }
}
