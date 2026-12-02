//! Reading records, their versions and their audit history.

use super::*;

impl AttricatRepository {
    pub async fn record_audit_changes(
        &self,
        record_id: Uuid,
    ) -> Result<Vec<RecordAuditChange>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<RecordAuditChange>>(
            r#"SELECT c.audit_event_id, e.occurred_at, e.actor_user_id,
                      actor.display_name AS actor_display_name, actor.email AS actor_email,
                      actor_avatar.id AS actor_avatar_file_id,
                      e.executor_type, e.agent_run_id, e.approval_decision, e.approved_by_user_id,
                      approver.display_name AS approved_by_display_name,
                      approver_avatar.id AS approved_by_avatar_file_id,
                      c.attribute_id, c.attribute_code, c.context_id, c.context_code,
                      c.change_kind, c.before_value, c.after_value, c.origin,
                      ARRAY(SELECT f.id FROM attributes a CROSS JOIN LATERAL (VALUES (c.before_value), (c.after_value)) x(v) CROSS JOIN LATERAL jsonb_array_elements_text(CASE WHEN a.value_type = 'file' AND jsonb_typeof(x.v) = 'array' THEN x.v ELSE '[]'::jsonb END) e(id) JOIN files f ON f.id = e.id::uuid AND f.workspace_id = c.workspace_id AND f.deleted_at IS NOT NULL WHERE a.id = c.attribute_id) AS deleted_file_ids
               FROM audit_event_changes c
               JOIN audit_events e ON e.id = c.audit_event_id
               LEFT JOIN users actor ON actor.id = e.actor_user_id
               LEFT JOIN users approver ON approver.id = e.approved_by_user_id
               LEFT JOIN workspace_memberships actor_m ON actor_m.workspace_id = c.workspace_id AND actor_m.user_id = e.actor_user_id AND actor_m.state = 'active' LEFT JOIN files actor_avatar ON actor_avatar.workspace_id = actor_m.workspace_id AND actor_avatar.id = actor_m.avatar_file_id AND actor_avatar.purpose = 'avatar' AND actor_avatar.status = 'ready' AND actor_avatar.deleted_at IS NULL
               LEFT JOIN workspace_memberships approver_m ON approver_m.workspace_id = c.workspace_id AND approver_m.user_id = e.approved_by_user_id AND approver_m.state = 'active' LEFT JOIN files approver_avatar ON approver_avatar.workspace_id = approver_m.workspace_id AND approver_avatar.id = approver_m.avatar_file_id AND approver_avatar.purpose = 'avatar' AND approver_avatar.status = 'ready' AND approver_avatar.deleted_at IS NULL
               WHERE c.record_id = $1 AND c.workspace_id = $2
               ORDER BY e.occurred_at DESC, c.id DESC"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn record_audit_changes_page(
        &self,
        record_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<RecordAuditChange>, bool), RepositoryError> {
        let mut rows = sqlx::query_as::<_, Db<RecordAuditChange>>(
            r#"SELECT c.audit_event_id, e.occurred_at, e.actor_user_id,
                      actor.display_name AS actor_display_name, actor.email AS actor_email,
                      actor_avatar.id AS actor_avatar_file_id,
                      e.executor_type, e.agent_run_id, e.approval_decision, e.approved_by_user_id,
                      approver.display_name AS approved_by_display_name,
                      approver_avatar.id AS approved_by_avatar_file_id,
                      c.attribute_id, c.attribute_code, c.context_id, c.context_code,
                      c.change_kind, c.before_value, c.after_value, c.origin,
                      ARRAY(SELECT f.id FROM attributes a CROSS JOIN LATERAL (VALUES (c.before_value), (c.after_value)) x(v) CROSS JOIN LATERAL jsonb_array_elements_text(CASE WHEN a.value_type = 'file' AND jsonb_typeof(x.v) = 'array' THEN x.v ELSE '[]'::jsonb END) e(id) JOIN files f ON f.id = e.id::uuid AND f.workspace_id = c.workspace_id AND f.deleted_at IS NOT NULL WHERE a.id = c.attribute_id) AS deleted_file_ids
               FROM audit_event_changes c
               JOIN audit_events e ON e.id = c.audit_event_id
               LEFT JOIN users actor ON actor.id = e.actor_user_id
               LEFT JOIN users approver ON approver.id = e.approved_by_user_id
               LEFT JOIN workspace_memberships actor_m ON actor_m.workspace_id = c.workspace_id AND actor_m.user_id = e.actor_user_id AND actor_m.state = 'active' LEFT JOIN files actor_avatar ON actor_avatar.workspace_id = actor_m.workspace_id AND actor_avatar.id = actor_m.avatar_file_id AND actor_avatar.purpose = 'avatar' AND actor_avatar.status = 'ready' AND actor_avatar.deleted_at IS NULL
               LEFT JOIN workspace_memberships approver_m ON approver_m.workspace_id = c.workspace_id AND approver_m.user_id = e.approved_by_user_id AND approver_m.state = 'active' LEFT JOIN files approver_avatar ON approver_avatar.workspace_id = approver_m.workspace_id AND approver_avatar.id = approver_m.avatar_file_id AND approver_avatar.purpose = 'avatar' AND approver_avatar.status = 'ready' AND approver_avatar.deleted_at IS NULL
               WHERE c.record_id = $1 AND c.workspace_id = $2
               ORDER BY e.occurred_at DESC, c.id DESC
               LIMIT $3 OFFSET $4"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        let has_more = rows.len() as i64 > limit;
        rows.truncate(limit as usize);
        Ok((rows.into_domain(), has_more))
    }

    /// The revision and version of each live record among `record_ids`;
    /// deleted and unknown IDs are left out. The version changes with its
    /// values and with its annotations, which do not move `updated_at`.
    pub async fn record_versions(
        &self,
        record_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid, i64, String)>, RepositoryError> {
        Ok(sqlx::query_as(
            "SELECT id, blueprint_id, blueprint_version, updated_at::text || ':' || md5(system_metadata::text || array_to_string(system_tags, ',')) FROM records WHERE workspace_id = $1 AND id = ANY($2) AND deleted_at IS NULL ORDER BY id",
        )
        .bind(self.workspace_id())
        .bind(record_ids)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn get_record(&self, record_id: Uuid) -> Result<Option<Record>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Record>>(
            r#"SELECT id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at
               FROM records
               WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain())
    }

    /// [`Self::get_record`] with its content revision, for extension reads
    /// that compare it with the export mapping store.
    pub async fn get_record_with_revision(
        &self,
        record_id: Uuid,
    ) -> Result<Option<Record>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Record>>(AssertSqlSafe(format!(
            r#"SELECT r.id, r.blueprint_id, r.blueprint_version, r.projections, r.system_tags, r.system_metadata, ('attricat.sample'=ANY(r.system_tags)) AS is_sample, r.created_at, r.updated_at, r.deleted_at, {} AS content_revision
               FROM records r
               WHERE r.id = $1 AND r.workspace_id = $2 AND r.deleted_at IS NULL"#,
            super::super::extension_attricat_data::content_revision_sql("r", None, None)
        )))
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain())
    }

    /// Whether a live record exists, without loading its projections.
    pub async fn record_exists(&self, record_id: Uuid) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM records WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL)",
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_one(&self.pool)
        .await?)
    }
}
