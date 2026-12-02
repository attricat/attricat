//! Creating records with their values and staged files.

use super::*;

impl AttricatRepository {
    pub async fn create_record_with_values(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
        values: Vec<NewAttributeValue>,
        system_tags: Vec<String>,
        system_metadata: Value,
    ) -> Result<Record, RepositoryError> {
        self.create_record_with_staged_files(
            blueprint_id,
            blueprint_version,
            values,
            Vec::new(),
            None,
            system_tags,
            system_metadata,
        )
        .await
    }

    /// [`Self::create_record_with_values`], also claiming and linking `files`
    /// that `uploaded_by` staged for the blueprint before the record is
    /// validated. Files require the uploader.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_record_with_staged_files(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
        values: Vec<NewAttributeValue>,
        files: Vec<NewFileAttributeValue>,
        uploaded_by: Option<Uuid>,
        system_tags: Vec<String>,
        system_metadata: Value,
    ) -> Result<Record, RepositoryError> {
        let files = match (files.is_empty(), uploaded_by) {
            (true, _) => CreateFileValues::None,
            (false, Some(uploaded_by)) => CreateFileValues::Staged {
                uploaded_by,
                values: files,
            },
            (false, None) => return Err(RepositoryError::InvalidFileReferences),
        };
        // Movements the create applies update other records in its transaction.
        let repository = self.tracking_record_mutations();
        let mut transaction = self.pool.begin().await?;
        let (record, changes, event) = repository
            .create_record_in_transaction(
                &mut transaction,
                ChosenIdRecordCreate {
                    record_id: Uuid::new_v4(),
                    blueprint_id,
                    blueprint_version,
                    values,
                    files,
                    system_tags,
                    system_metadata,
                    host_sample_marker: false,
                },
            )
            .await?;
        repository
            .commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(record)
    }

    /// Chosen-ID, caller-transaction seam for ordinary record creation.
    ///
    /// The create, update and delete seams share one contract: each takes the
    /// locks it needs itself (the workspace relationship lock when it writes
    /// relationships, then the record row), which is a no-op when the caller
    /// already holds them, and returns the audit changes and event for the
    /// caller to pass to [`Self::stage_record_mutation`] (or
    /// [`Self::commit_record_mutation`]) before committing. A caller that locks
    /// record rows itself before a relationship write must take the
    /// relationship lock first.
    pub(in super::super) async fn create_record_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        input: ChosenIdRecordCreate,
    ) -> Result<(Record, Vec<AuditEventChange>, NewDomainEvent), RepositoryError> {
        let ChosenIdRecordCreate {
            record_id,
            blueprint_id,
            blueprint_version,
            values,
            files,
            system_tags,
            system_metadata,
            host_sample_marker,
        } = input;
        if host_sample_marker {
            let ordinary_tags = system_tags
                .iter()
                .filter(|tag| tag.as_str() != SAMPLE_SYSTEM_TAG)
                .cloned()
                .collect::<Vec<_>>();
            if ordinary_tags.len() + 1 != system_tags.len() {
                return Err(RepositoryError::InvalidSystemTags);
            }
            validate_system_annotations(&ordinary_tags, &system_metadata)?;
        } else {
            validate_system_annotations(&system_tags, &system_metadata)?;
        }
        let movements = self
            .revision_movements(transaction, blueprint_id, blueprint_version)
            .await?;
        // Do not expose a record before its initial values and derived preview
        // agree; otherwise a concurrent reader can observe a partial create.
        // A movement links its record to the target it changes.
        if writes_relationship_values(&values) || !movements.is_empty() {
            self.lock_relationship_cardinality_writes(transaction)
                .await?;
        }
        // Movement targets are record rows, locked (or created) before this
        // record's counters and unique keys.
        let movements = if movements.is_empty() {
            Vec::new()
        } else {
            self.prepare_movements_in(
                transaction,
                blueprint_id,
                blueprint_version,
                &values,
                movements,
                host_sample_marker,
            )
            .await?
        };
        // Namespace locks come after the relationship lock, as on updates.
        self.ensure_annotation_namespaces_unchanged(
            transaction,
            &[],
            &Value::Object(Map::new()),
            &system_tags,
            &system_metadata,
        )
        .await?;
        let record = self
            .insert_record(
                transaction,
                record_id,
                blueprint_id,
                blueprint_version,
                system_tags,
                system_metadata,
            )
            .await?;
        let mut write = WriteContext::load(transaction, self.workspace_id.0, &record).await?;
        write.new_record = true;
        let default_context_id = write.default_context_id()?;
        let defaults = write
            .attributes()
            .iter()
            .filter(|attribute| {
                attribute.default_value.is_some()
                    && !values.iter().any(|value| {
                        matches!(
                            value,
                            NewAttributeValue::Scalar {
                                attribute_id,
                                attribute_code,
                                context_id,
                                ..
                            } if (attribute_id == &Some(attribute.id)
                                || attribute_code.as_deref() == Some(attribute.code.as_str()))
                                && context_id.is_none_or(|id| id == default_context_id)
                        )
                    })
            })
            .map(|attribute| NewAttributeValue::Scalar {
                attribute_id: Some(attribute.id),
                attribute_code: None,
                context_id: Some(default_context_id),
                value: attribute.default_value.clone().expect("filtered above"),
            })
            .collect::<Vec<_>>();
        self.insert_values_in(transaction, &write, &record, defaults)
            .await?;
        // Numbered here, in the create transaction, so the record is never
        // visible without its generated values and a rollback returns them.
        let generated = self
            .generated_values_in(
                transaction,
                &write,
                &record,
                record.created_at,
                &HashSet::new(),
            )
            .await?;
        self.insert_generated_values_in(transaction, &write, &record, generated)
            .await?;
        let supplied = supplied_value_keys(&write, &values, &[]);
        self.insert_values_in(transaction, &write, &record, values)
            .await?;
        let defaulted = self
            .apply_defaults_from(
                transaction,
                &write,
                &record,
                &PriorTargets::new(),
                &supplied,
            )
            .await?;
        if !movements.is_empty() {
            let movement_values =
                super::super::movements::movement_record_values(&movements, default_context_id);
            self.insert_values_with(
                transaction,
                &write,
                &record,
                movement_values,
                ValueOrigin::Movement,
            )
            .await?;
        }
        // Files are linked before validation, so the record schema sees them.
        let file_changes = self
            .write_created_file_values(transaction, &record, files)
            .await?;
        if !file_changes.is_empty() {
            write.values_changed();
        }
        self.validate_record_schema_in(transaction, &write, &record, Revalidation::Write)
            .await?;
        self.apply_movements_in(transaction, &record, &movements, default_context_id)
            .await?;
        let preview = write.preview(transaction, record.id).await?;
        let record = self.store_preview(transaction, record.id, preview).await?;
        let after = self.record_audit_snapshot(transaction, record.id).await?;
        let mut changes = Self::audit_changes(record.id, Vec::new(), after, false);
        mark_defaulted(&mut changes, &defaulted);
        changes.extend(file_changes);
        let event = self.core_event(
            RECORD_CREATED_V1,
            "record",
            record.id,
            serde_json::to_value(RecordMutationV1 {
                record_id: record.id,
                blueprint_id: record.blueprint_id,
                blueprint_version: record.blueprint_version,
                facts: Self::affected_facts(&changes),
                tags_added: record.system_tags.clone(),
                tags_removed: Vec::new(),
            })
            .expect("record-created payload is serializable"),
        );
        Ok((record, changes, event))
    }

    /// Writes each file list of a new record once and returns their audit
    /// changes. Every file row is locked first, in ID order, so two writes
    /// sharing files cannot deadlock (see [`Self::lock_files_in_transaction`]);
    /// staged files are then claimed before they are linked.
    pub(super) async fn write_created_file_values(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        files: CreateFileValues,
    ) -> Result<Vec<AuditEventChange>, RepositoryError> {
        let values = match files {
            CreateFileValues::None => return Ok(Vec::new()),
            CreateFileValues::Existing(values) => {
                self.lock_created_files(transaction, &values).await?;
                values
            }
            CreateFileValues::Staged {
                uploaded_by,
                values,
            } => {
                self.lock_created_files(transaction, &values).await?;
                self.claim_staged_files_in_transaction(transaction, record, uploaded_by, &values)
                    .await?;
                values
            }
        };
        let mut changes = Vec::with_capacity(values.len());
        for value in values {
            changes.push(
                self.link_files_in_transaction(
                    transaction,
                    record,
                    &value.attribute_code,
                    value.context_id,
                    &value.file_ids,
                )
                .await?,
            );
        }
        Ok(changes)
    }

    pub(in super::super) async fn lock_created_files(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        values: &[NewFileAttributeValue],
    ) -> Result<(), RepositoryError> {
        let file_ids: Vec<Uuid> = values
            .iter()
            .flat_map(|value| value.file_ids.iter().copied())
            .collect();
        self.lock_files_in_transaction(transaction, &file_ids).await
    }
}
