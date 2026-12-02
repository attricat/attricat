//! Updating records and their annotations.

use super::*;

impl AttricatRepository {
    #[allow(clippy::too_many_arguments)]
    pub async fn update_record_with_values_checked(
        &self,
        record_id: Uuid,
        values: Vec<NewAttributeValue>,
        relationships: Vec<RelationshipTargets>,
        remove_values: Vec<AttributeValueSelector>,
        system_tags: Option<Vec<String>>,
        system_metadata: Option<Value>,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<Record, RepositoryError> {
        // Committed workspace state is prefetched before the transaction
        // opens; the transaction uses it only at the same generations.
        let prefetch = self.write_prefetch().await?;
        // Movements a status change applies update other records too.
        let repository = self.tracking_record_mutations();
        let mut transaction = self.pool.begin().await?;
        let (record, changes, event) = repository
            .update_record_in_transaction_with(
                &mut transaction,
                record_id,
                UpdateRecordFormRequest {
                    expected_updated_at,
                    values,
                    relationships,
                    remove_values,
                    system_tags,
                    system_metadata,
                },
                prefetch.as_ref(),
                ValueOrigin::Client,
            )
            .await?;
        repository
            .commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(record)
    }

    /// Applies `patch` to the record's current tags and metadata as one
    /// ordinary record update, so it is validated, audited and published like
    /// any other write. Only the fields the patch changes are replaced.
    pub async fn patch_record_annotations(
        &self,
        record_id: Uuid,
        patch: &crate::model::SystemAnnotationPatch,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<Record, RepositoryError> {
        let prefetch = self.write_prefetch().await?;
        let mut transaction = self.pool.begin().await?;
        let record = self.lock_record(&mut transaction, record_id).await?;
        let mut annotations = super::super::system_annotations::PatchedAnnotations::default();
        annotations.apply(&record, patch)?;
        let repository = self.tracking_record_mutations();
        let (record, changes, event) = repository
            .update_record_in_transaction_with(
                &mut transaction,
                record_id,
                UpdateRecordFormRequest {
                    expected_updated_at,
                    values: Vec::new(),
                    relationships: Vec::new(),
                    remove_values: Vec::new(),
                    system_tags: annotations.system_tags,
                    system_metadata: annotations.system_metadata,
                },
                prefetch.as_ref(),
                ValueOrigin::Client,
            )
            .await?;
        repository
            .commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(record)
    }

    /// Caller-transaction seam for a record update; see
    /// [`Self::create_record_in_transaction`] for the shared contract.
    /// `system_tags` and `system_metadata` replace the whole field.
    pub(in super::super) async fn update_record_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        input: UpdateRecordFormRequest,
    ) -> Result<(Record, Vec<AuditEventChange>, NewDomainEvent), RepositoryError> {
        self.update_record_in_transaction_with(
            transaction,
            record_id,
            input,
            None,
            ValueOrigin::Client,
        )
        .await
    }

    /// [`Self::update_record_in_transaction`] for a movement changing its
    /// target's balance: the only writer of a balance attribute.
    pub(in super::super) async fn update_record_from_movement_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        input: UpdateRecordFormRequest,
    ) -> Result<(Record, Vec<AuditEventChange>, NewDomainEvent), RepositoryError> {
        self.update_record_in_transaction_with(
            transaction,
            record_id,
            input,
            None,
            ValueOrigin::Movement,
        )
        .await
    }

    pub(super) async fn update_record_in_transaction_with(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        input: UpdateRecordFormRequest,
        prefetch: Option<&WritePrefetch>,
        origin: ValueOrigin,
    ) -> Result<(Record, Vec<AuditEventChange>, NewDomainEvent), RepositoryError> {
        let UpdateRecordFormRequest {
            expected_updated_at,
            values,
            relationships,
            remove_values,
            system_tags,
            system_metadata,
        } = input;
        if let Some(metadata) = &system_metadata {
            validate_system_metadata(metadata)?;
        }
        if !relationships.is_empty() || writes_relationship_values(&values) {
            self.lock_relationship_cardinality_writes(transaction)
                .await?;
        }
        // A status write may apply movements: their rows are locked first,
        // in ID order, with this record among them.
        if origin == ValueOrigin::Client {
            let written = self
                .written_status_codes(transaction, record_id, &values)
                .await?;
            self.pre_lock_movement_rows(transaction, record_id, &written)
                .await?;
        }
        // The row lock serializes writers for a record. It protects both the
        // one-latest-value invariant and the preview rebuilt from that state.
        let (record, generations) = self
            .lock_record_with_generations(transaction, record_id)
            .await?;
        // Snapshot under the lock so a concurrent writer cannot change the
        // audited "before" state between the read and this mutation.
        let before = self.record_audit_snapshot(transaction, record_id).await?;
        let before_tags = record.system_tags.clone();
        let prefetch = prefetch.filter(|prefetch| Some(prefetch.generations) == generations);
        let write =
            WriteContext::load_with(transaction, self.workspace_id.0, &record, prefetch).await?;
        if expected_updated_at.is_some() || Self::has_status_writes(&write, &values, &remove_values)
        {
            Self::check_status_precondition(&write, &record, expected_updated_at)?;
        }
        let system_tags = system_tags
            .map(|tags| resolve_system_tag_update(&record.system_tags, &tags))
            .transpose()?;
        if system_tags.is_some() || system_metadata.is_some() {
            // Whole-field annotation writes may change unrelated tags and keys
            // but never a claimed extension namespace.
            self.ensure_annotation_namespaces_unchanged(
                transaction,
                &record.system_tags,
                &record.system_metadata,
                system_tags.as_deref().unwrap_or(&record.system_tags),
                system_metadata.as_ref().unwrap_or(&record.system_metadata),
            )
            .await?;
            sqlx::query(
                r#"UPDATE records
                   SET system_tags = COALESCE($2, system_tags),
                       system_metadata = COALESCE($3, system_metadata),
                       updated_at = now()
                   WHERE id = $1 AND workspace_id = $4"#,
            )
            .bind(record_id)
            .bind(system_tags)
            .bind(system_metadata)
            .bind(self.workspace_id.0)
            .execute(&mut **transaction)
            .await?;
        }
        let supplied = supplied_value_keys(&write, &values, &remove_values);
        self.insert_values_with(transaction, &write, &record, values, origin)
            .await?;
        for selector in remove_values {
            self.remove_scalar_value(transaction, &write, &record, selector)
                .await?;
        }
        self.replace_relationship_sets(transaction, &write, &record, relationships)
            .await?;
        let defaulted = self
            .apply_defaults_from(
                transaction,
                &write,
                &record,
                &snapshot_relationship_targets(&before),
                &supplied,
            )
            .await?;
        self.validate_record_schema_in(transaction, &write, &record, Revalidation::Write)
            .await?;
        let preview = write.preview(transaction, record.id).await?;
        let record = self.store_preview(transaction, record.id, preview).await?;
        let after = self.record_audit_snapshot(transaction, record_id).await?;
        let mut changes = Self::audit_changes(record_id, before, after, false);
        mark_defaulted(&mut changes, &defaulted);
        let (tags_added, tags_removed) = tag_changes(&before_tags, &record.system_tags);
        let event = self.core_event(
            RECORD_UPDATED_V1,
            "record",
            record.id,
            serde_json::to_value(RecordMutationV1 {
                record_id: record.id,
                blueprint_id: record.blueprint_id,
                blueprint_version: record.blueprint_version,
                facts: Self::affected_facts(&changes),
                tags_added,
                tags_removed,
            })
            .expect("record-updated payload is serializable"),
        );
        Ok((record, changes, event))
    }
}
