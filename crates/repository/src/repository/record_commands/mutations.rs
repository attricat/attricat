//! Appending values and adding, removing or replacing relationships.

use super::*;

impl AttricatRepository {
    pub async fn append_values(
        &self,
        record_id: Uuid,
        input: AppendAttributeValues,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        // Movements a status change applies update other records too.
        let repository = self.tracking_record_mutations();
        let mut transaction = self.pool.begin().await?;
        if input
            .values
            .iter()
            .any(|value| matches!(value, NewAttributeValue::Relationship { .. }))
        {
            self.lock_relationship_cardinality_writes(&mut transaction)
                .await?;
        }
        let written = self
            .written_status_codes(&mut transaction, record_id, &input.values)
            .await?;
        self.pre_lock_movement_rows(&mut transaction, record_id, &written)
            .await?;
        let record = self.lock_record(&mut transaction, record_id).await?;
        let before = self
            .record_audit_snapshot(&mut transaction, record_id)
            .await?;

        let write = WriteContext::load(&mut transaction, self.workspace_id.0, &record).await?;
        if input.expected_updated_at.is_some()
            || Self::has_status_writes(&write, &input.values, &[])
        {
            Self::check_status_precondition(&write, &record, input.expected_updated_at)?;
        }
        let supplied = supplied_value_keys(&write, &input.values, &[]);
        let values = self
            .insert_values_in(&mut transaction, &write, &record, input.values)
            .await?;
        let defaulted = self
            .apply_defaults_from(
                &mut transaction,
                &write,
                &record,
                &snapshot_relationship_targets(&before),
                &supplied,
            )
            .await?;

        repository
            .validate_record_schema_in(&mut transaction, &write, &record, Revalidation::Write)
            .await?;

        let preview = write.preview(&mut transaction, record_id).await?;
        sqlx::query(
            r#"UPDATE records
               SET projections = jsonb_set(projections, '{preview}', $2, true), updated_at = now()
               WHERE id = $1 AND workspace_id = $3"#,
        )
        .bind(record_id)
        .bind(preview)
        .bind(self.workspace_id.0)
        .execute(&mut *transaction)
        .await?;

        let after = self
            .record_audit_snapshot(&mut transaction, record_id)
            .await?;
        let mut changes = Self::audit_changes(record_id, before, after, false);
        mark_defaulted(&mut changes, &defaulted);
        let facts = Self::affected_facts(&changes);
        let contains_relationship = values
            .iter()
            .any(|value| value.relationship_target_record_id.is_some());
        let contains_scalar = values
            .iter()
            .any(|value| value.relationship_target_record_id.is_none());
        let event = if contains_relationship && !contains_scalar {
            self.core_event(
                RELATIONSHIP_CHANGED_V1,
                "record",
                record_id,
                serde_json::to_value(RelationshipMutationV1 { record_id, facts })
                    .expect("relationship-changed payload is serializable"),
            )
        } else if contains_relationship {
            self.core_event(
                RECORD_UPDATED_V1,
                "record",
                record_id,
                serde_json::to_value(RecordMutationV1 {
                    record_id,
                    blueprint_id: record.blueprint_id,
                    blueprint_version: record.blueprint_version,
                    facts,
                    tags_added: Vec::new(),
                    tags_removed: Vec::new(),
                })
                .expect("record-updated payload is serializable"),
            )
        } else {
            self.core_event(
                ATTRIBUTE_VALUE_CHANGED_V1,
                "record",
                record_id,
                serde_json::to_value(AttributeValueMutationV1 { record_id, facts })
                    .expect("attribute-value-changed payload is serializable"),
            )
        };
        repository
            .commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(values)
    }

    pub async fn replace_relationships(
        &self,
        record_id: Uuid,
        input: RelationshipMutation,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        self.mutate_relationships(record_id, input, true, None)
            .await
    }

    pub async fn remove_relationships(
        &self,
        record_id: Uuid,
        input: RelationshipMutation,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        self.mutate_relationships(record_id, input, false, None)
            .await
    }

    /// Replaces (`replace`) or removes relationship targets, failing with
    /// [`RepositoryError::StaleRecord`] when `expected_updated_at` is set and
    /// no longer current.
    pub async fn mutate_relationships(
        &self,
        record_id: Uuid,
        input: RelationshipMutation,
        replace: bool,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        if !input.relationships.is_empty() {
            self.lock_relationship_cardinality_writes(&mut transaction)
                .await?;
        }
        let record = self.lock_record(&mut transaction, record_id).await?;
        if expected_updated_at.is_some_and(|expected| expected != record.updated_at) {
            return Err(RepositoryError::StaleRecord);
        }
        let before = self
            .record_audit_snapshot(&mut transaction, record_id)
            .await?;
        let write = WriteContext::load(&mut transaction, self.workspace_id.0, &record).await?;
        let mut values = Vec::new();
        for relationship in input.relationships {
            let context_id = Some(write.resolve_context(relationship.context_id)?);
            let (attribute_id, target_blueprint_codes, context_editable) =
                Self::relationship_attribute(&write, &relationship)?;
            write.ensure_editable(context_id, context_editable)?;
            // Relationship writes are set operations; sorting target IDs gives
            // every concurrent writer the same target-lock order.
            let targets: BTreeSet<_> = relationship.target_record_ids.into_iter().collect();
            let current = self
                .current_relationship_targets(&mut transaction, record.id, attribute_id, context_id)
                .await?;
            // Removing a link needs no access to the record it points at.
            if replace {
                self.ensure_new_targets_readable(&mut transaction, &targets, &current)
                    .await?;
            }
            // A link may be removed after the record it points at was deleted.
            let checked = if replace {
                targets.clone()
            } else {
                targets.difference(&current).copied().collect()
            };
            self.validate_relationship_targets(&mut transaction, &checked, &target_blueprint_codes)
                .await?;
            let removals: Vec<_> = if replace {
                current.difference(&targets).copied().collect()
            } else {
                current.intersection(&targets).copied().collect()
            };
            for target_id in removals {
                values.push(
                    self.insert_relationship_value(
                        &mut transaction,
                        &write,
                        &record,
                        attribute_id,
                        context_id,
                        target_id,
                        false,
                    )
                    .await?,
                );
            }
            if replace {
                for target_id in targets.difference(&current) {
                    values.push(
                        self.insert_relationship_value(
                            &mut transaction,
                            &write,
                            &record,
                            attribute_id,
                            context_id,
                            *target_id,
                            true,
                        )
                        .await?,
                    );
                }
            }
        }
        // Removing links never defaults a value.
        let defaulted = if replace {
            self.apply_defaults_from(
                &mut transaction,
                &write,
                &record,
                &snapshot_relationship_targets(&before),
                &HashSet::new(),
            )
            .await?
        } else {
            HashSet::new()
        };
        self.validate_record_schema_in(&mut transaction, &write, &record, Revalidation::Write)
            .await?;
        if defaulted.is_empty() {
            self.touch_record(&mut transaction, record_id).await?;
        } else {
            // A defaulted scalar may be part of the record's preview.
            let preview = write.preview(&mut transaction, record_id).await?;
            self.store_preview(&mut transaction, record_id, preview)
                .await?;
        }
        let after = self
            .record_audit_snapshot(&mut transaction, record_id)
            .await?;
        let mut changes = Self::audit_changes(record_id, before, after, false);
        mark_defaulted(&mut changes, &defaulted);
        let facts = Self::affected_facts(&changes);
        // Defaulted scalars make the write a record update, as an append of
        // relationships and scalars is.
        let event = if defaulted.is_empty() {
            self.core_event(
                RELATIONSHIP_CHANGED_V1,
                "record",
                record_id,
                serde_json::to_value(RelationshipMutationV1 { record_id, facts })
                    .expect("relationship-changed payload is serializable"),
            )
        } else {
            self.core_event(
                RECORD_UPDATED_V1,
                "record",
                record_id,
                serde_json::to_value(RecordMutationV1 {
                    record_id,
                    blueprint_id: record.blueprint_id,
                    blueprint_version: record.blueprint_version,
                    facts,
                    tags_added: Vec::new(),
                    tags_removed: Vec::new(),
                })
                .expect("record-updated payload is serializable"),
            )
        };
        self.commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(values)
    }

    pub(in super::super) async fn replace_relationship_sets(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        relationships: Vec<RelationshipTargets>,
    ) -> Result<(), RepositoryError> {
        for relationship in relationships {
            let context_id = Some(write.resolve_context(relationship.context_id)?);
            let (attribute_id, target_blueprint_codes, context_editable) =
                Self::relationship_attribute(write, &relationship)?;
            write.ensure_editable(context_id, context_editable)?;
            let targets: BTreeSet<_> = relationship.target_record_ids.into_iter().collect();
            let current = self
                .current_relationship_targets(transaction, record.id, attribute_id, context_id)
                .await?;
            self.ensure_new_targets_readable(transaction, &targets, &current)
                .await?;
            self.validate_relationship_targets(transaction, &targets, &target_blueprint_codes)
                .await?;
            for target_id in current.difference(&targets) {
                self.insert_relationship_value(
                    transaction,
                    write,
                    record,
                    attribute_id,
                    context_id,
                    *target_id,
                    false,
                )
                .await?;
            }
            for target_id in targets.difference(&current) {
                self.insert_relationship_value(
                    transaction,
                    write,
                    record,
                    attribute_id,
                    context_id,
                    *target_id,
                    true,
                )
                .await?;
            }
        }
        Ok(())
    }
}
