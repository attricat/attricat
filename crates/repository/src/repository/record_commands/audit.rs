//! Audit snapshots and the changes recorded for a write.

use super::*;

/// The tags in `after` but not `before`, and in `before` but not `after`,
/// each in its list's order.
pub(super) fn tag_changes(before: &[String], after: &[String]) -> (Vec<String>, Vec<String>) {
    let missing_from = |list: &[String], other: &[String]| {
        list.iter()
            .filter(|tag| !other.contains(tag))
            .cloned()
            .collect::<Vec<_>>()
    };
    (missing_from(after, before), missing_from(before, after))
}

impl AttricatRepository {
    /// A `record.created`, `record.updated` or `record.deleted` event for
    /// `record`.
    pub(in super::super) fn record_mutation_event(
        &self,
        event_type: &str,
        record: &Record,
        facts: Vec<AffectedFactV1>,
        tags_added: Vec<String>,
        tags_removed: Vec<String>,
    ) -> NewDomainEvent {
        self.core_event(
            event_type,
            "record",
            record.id,
            serde_json::to_value(RecordMutationV1 {
                record_id: record.id,
                blueprint_id: record.blueprint_id,
                blueprint_version: record.blueprint_version,
                facts,
                tags_added,
                tags_removed,
            })
            .expect("record mutation payload is serializable"),
        )
    }

    pub(in super::super) async fn record_audit_snapshot(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<Vec<AuditValueSnapshot>, RepositoryError> {
        sqlx::query_as::<_, AuditValueSnapshot>(
            r#"SELECT av.attribute_id, a.code AS attribute_code, av.context_id, c.code AS context_code,
                      av.relationship_target_record_id,
                      CASE a.value_type
                        WHEN 'string' THEN to_jsonb(av.value_text)
                        WHEN 'number' THEN to_jsonb(av.value_number)
                        WHEN 'integer' THEN to_jsonb(av.value_integer)
                        WHEN 'boolean' THEN to_jsonb(av.value_boolean)
                        WHEN 'date' THEN to_jsonb(av.value_date)
                        WHEN 'datetime' THEN to_jsonb(av.value_datetime)
                        WHEN 'time' THEN jsonb_build_object('time', av.value_time::text, 'time_zone', av.value_time_zone)
                        WHEN 'json' THEN av.value_json
                        WHEN 'relationship' THEN to_jsonb(av.relationship_target_record_id::text)
                      END AS value
               FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id
               LEFT JOIN attribute_contexts c ON c.id = av.context_id
               WHERE av.record_id = $1 AND av.workspace_id = $2 AND (av.relationship_target_record_id IS NULL OR av.active)
                 AND a.value_type <> 'file'
               ORDER BY a.code, c.code, av.relationship_target_record_id"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await
        .map_err(Into::into)
    }

    pub(in super::super) fn audit_changes(
        record_id: Uuid,
        before: Vec<AuditValueSnapshot>,
        after: Vec<AuditValueSnapshot>,
        restored: bool,
    ) -> Vec<AuditEventChange> {
        let index = |values: Vec<AuditValueSnapshot>| {
            values
                .into_iter()
                .map(|value| {
                    (
                        (
                            value.attribute_id,
                            value.context_id,
                            value.relationship_target_record_id,
                        ),
                        value,
                    )
                })
                .collect::<BTreeMap<_, _>>()
        };
        let before = index(before);
        let after = index(after);
        let keys: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
        keys.into_iter()
            .filter_map(|key| {
                let old = before.get(&key);
                let new = after.get(&key);
                if old.map(|value| &value.value) == new.map(|value| &value.value) {
                    return None;
                }
                let source = new.or(old)?;
                let relationship = source.relationship_target_record_id.is_some();
                let change_kind = if restored {
                    CHANGE_KIND_RESTORE
                } else if relationship && old.is_none() {
                    CHANGE_KIND_RELATIONSHIP_ADD
                } else if relationship && new.is_none() {
                    CHANGE_KIND_RELATIONSHIP_REMOVE
                } else if old.is_none() {
                    CHANGE_KIND_SET
                } else if new.is_none() {
                    CHANGE_KIND_REMOVE
                } else {
                    CHANGE_KIND_REPLACE
                };
                Some(AuditEventChange {
                    record_id,
                    attribute_id: source.attribute_id,
                    attribute_code: source.attribute_code.clone(),
                    context_id: source.context_id,
                    context_code: source.context_code.clone(),
                    relationship_target_record_id: source.relationship_target_record_id,
                    change_kind,
                    before_value: old.map(|value| value.value.clone()),
                    after_value: new.map(|value| value.value.clone()),
                    origin: None,
                })
            })
            .collect()
    }

    /// [`Self::audit_changes`] across a blueprint migration. A preserved value
    /// moves to the target revision's attribute with the same code, so it is
    /// compared under that attribute instead of appearing removed and re-set.
    pub(in super::super) fn migration_audit_changes(
        record_id: Uuid,
        mut before: Vec<AuditValueSnapshot>,
        after: Vec<AuditValueSnapshot>,
    ) -> Vec<AuditEventChange> {
        let target_ids: HashMap<_, _> = after
            .iter()
            .map(|value| (value.attribute_code.clone(), value.attribute_id))
            .collect();
        for value in &mut before {
            if let Some(attribute_id) = target_ids.get(&value.attribute_code) {
                value.attribute_id = *attribute_id;
            }
        }
        Self::audit_changes(record_id, before, after, false)
    }
}
