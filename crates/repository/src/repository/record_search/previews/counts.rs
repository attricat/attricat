//! Counting and sampling the records a search matches.

use super::*;

impl AttricatRepository {
    /// Counts matching records up to `limit`, so broad searches never scan the entire catalog.
    pub async fn count_record_previews(
        &self,
        scope: RecordSearchScope<'_>,
        limit: i64,
    ) -> Result<i64, RepositoryError> {
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        validate_system_tag_filter(system_tags)?;
        let (records, matching_sql) = matching_records(matching.ids.is_some(), 3);
        let export_status_sql = record_filter_clauses(9, export_status, data_quality);
        let filters_sql = record_filters_clause(matching, 10);
        let sql = format!(
            r#"SELECT COUNT(*)
                 FROM (
                    SELECT 1
                      FROM {records}
                     WHERE e.workspace_id = $8
                       AND e.blueprint_id = $1
                       AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                       AND e.deleted_at IS NULL
                       {matching_sql}
                       {filters_sql}
                       AND ($4::text[] IS NULL OR e.system_tags @> $4)
                       {export_status_sql}
                       AND (NOT $5 OR e.blueprint_version <> $6)
                     LIMIT $7
                 ) matches"#,
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(limit)
                .bind(self.workspace_id.0)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// Counts up to `limit` of a blueprint's matching records, within
    /// [`SCOPE_STATEMENT_TIMEOUT`] for callers without a request's time limit.
    pub async fn count_matching_records(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        limit: i64,
    ) -> Result<i64, RepositoryError> {
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT 1 {} LIMIT $5) matches",
            matching_records_from(matching)
        );
        let mut transaction = self.pool.begin().await?;
        sqlx::query(SCOPE_STATEMENT_TIMEOUT)
            .execute(&mut *transaction)
            .await?;
        let count = bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind(self.workspace_id.0)
                .bind(limit),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(count)
    }

    /// How many of a blueprint's first `sample` records match, checked one by one.
    /// It tells a broad search from a narrow one for the cost of a few lookups.
    pub async fn sampled_match_count(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        sample: i64,
    ) -> Result<i64, RepositoryError> {
        let matching = RecordMatching {
            broad: true,
            ..matching
        };
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT e.* FROM records e \
              WHERE e.blueprint_id = $1 AND ($2::bigint IS NULL OR e.blueprint_version = $2) \
                AND e.workspace_id = $3 AND e.deleted_at IS NULL LIMIT $4) e \
              WHERE ($5::uuid[] IS NULL OR e.id = ANY($5)) {}",
            record_filters_clause(matching, 6)
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id.0)
                .bind(sample)
                .bind(matching.ids),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// Up to `limit` of a blueprint's matching records with their versions, in no
    /// particular order, so a broad search stops as soon as it has them.
    pub async fn first_matching_records(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        limit: i64,
    ) -> Result<Vec<(Uuid, i64)>, RepositoryError> {
        let sql = format!(
            "SELECT e.id, e.blueprint_version {} LIMIT $5",
            matching_records_from(matching)
        );
        Ok(bind_record_filters!(
            // Planned for its values each time: a cached generic plan can't see that a
            // pattern is rare.
            sqlx::query_as::<_, (Uuid, i64)>(AssertSqlSafe(sql.as_str()))
                .persistent(false)
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind(self.workspace_id.0)
                .bind(limit),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Up to `limit` of a blueprint's matching records, lowest IDs first.
    pub async fn matching_record_ids(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        limit: i64,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        let sql = format!(
            "SELECT e.id {} ORDER BY e.id LIMIT $5",
            matching_records_from(matching)
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, Uuid>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind(self.workspace_id.0)
                .bind(limit),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub(in super::super) async fn search_result_versions(
        &self,
        scope: RecordSearchScope<'_>,
    ) -> Result<Vec<i64>, RepositoryError> {
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        validate_system_tag_filter(system_tags)?;
        let export_status_sql = record_filter_clauses(8, export_status, data_quality);
        let matches = result_version_matches(matching, &export_status_sql, 9);
        let sql = format!(
            r#"SELECT version.version
                 FROM blueprints version
                WHERE version.id = $1
                  AND ($2::bigint IS NULL OR version.version = $2)
                  AND version.workspace_id = $3
                  AND EXISTS (SELECT 1 {matches} AND e.blueprint_version = version.version)
                ORDER BY version.version DESC
                LIMIT {MAX_RESULT_VERSIONS}"#,
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id.0)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// [`Self::search_result_versions`] and, with `count_limit`,
    /// [`Self::count_record_previews`] over the same matches in one statement,
    /// each stopping as soon as it has its answer.
    pub async fn search_result_versions_and_count(
        &self,
        scope: RecordSearchScope<'_>,
        count_limit: Option<i64>,
    ) -> Result<(Vec<i64>, Option<i64>), RepositoryError> {
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        let Some(count_limit) = count_limit else {
            return Ok((
                self.search_result_versions(RecordSearchScope {
                    blueprint_id,
                    blueprint_version,
                    matching,
                    system_tags,
                    outdated,
                    export_status,
                    data_quality,
                    current_blueprint_version,
                })
                .await?,
                None,
            ));
        };
        validate_system_tag_filter(system_tags)?;
        let export_status_sql = record_filter_clauses(9, export_status, data_quality);
        let matches = result_version_matches(matching, &export_status_sql, 10);
        let sql = format!(
            r#"SELECT ARRAY(
                          SELECT version.version
                            FROM blueprints version
                           WHERE version.id = $1
                             AND ($2::bigint IS NULL OR version.version = $2)
                             AND version.workspace_id = $3
                             AND EXISTS (SELECT 1 {matches} AND e.blueprint_version = version.version)
                           ORDER BY version.version DESC
                           LIMIT {MAX_RESULT_VERSIONS}
                      ),
                      (SELECT COUNT(*) FROM (SELECT 1 {matches} LIMIT $8) capped)"#,
        );
        let (versions, count) = bind_record_filters!(
            sqlx::query_as::<_, (Vec<i64>, i64)>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id.0)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(count_limit)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((versions, Some(count)))
    }
}
