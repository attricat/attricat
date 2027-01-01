//! Movements triggered by status changes, and line movements of a header record.

use std::collections::BTreeMap;

use super::*;

impl AttricatRepository {
    /// Applies the movements a save's status transitions trigger: the
    /// record's own, and those of records that link to it through a
    /// relationship trigger, such as the lines of an approved order. Each
    /// movement applies once; one whose `requires` have not applied is
    /// skipped. Called from record validation, so every write path applies
    /// them, in the write's transaction.
    pub(in super::super) async fn apply_status_movements_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        changes: &[StatusChange],
    ) -> Result<(), RepositoryError> {
        if changes.is_empty() {
            return Ok(());
        }
        let default_context_id = write.default_context_id()?;
        let movements = self
            .revision_movements(transaction, record.blueprint_id, record.blueprint_version)
            .await?;
        let triggered: Vec<&MovementDefinition> = movements
            .iter()
            .filter(|movement| {
                movement.apply_on.iter().any(|trigger| {
                    changes
                        .iter()
                        .any(|change| own_trigger_matches(trigger, change, default_context_id))
                })
            })
            .collect();
        if !triggered.is_empty() {
            let inputs = self
                .saved_inputs(transaction, record.id, default_context_id)
                .await?;
            // A reversal applies its movements when it is created; its own
            // status never applies them again.
            let reverses = movements.iter().any(|movement| {
                movement
                    .reversal
                    .as_ref()
                    .is_some_and(|reversal| inputs.relationship(&reversal.relationship).is_some())
            });
            if !reverses {
                let prepared = self
                    .prepare_triggered_in(
                        transaction,
                        record,
                        &triggered,
                        &inputs,
                        default_context_id,
                    )
                    .await?;
                if !prepared.is_empty() {
                    self.insert_values_with(
                        transaction,
                        write,
                        record,
                        movement_record_values(&prepared, default_context_id),
                        ValueOrigin::Movement,
                    )
                    .await?;
                    write.values_changed();
                    self.apply_movements_in(transaction, record, &prepared, default_context_id)
                        .await?;
                }
            }
        }
        self.apply_line_movements_in(transaction, record, changes, default_context_id)
            .await
    }

    /// Resolves triggered movements in declaration order, skipping those that
    /// applied already, whose `requires` have not applied, or that are
    /// `signed` with a zero or empty quantity.
    pub(super) async fn prepare_triggered_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        triggered: &[&MovementDefinition],
        inputs: &SubmittedValues,
        default_context_id: Uuid,
    ) -> Result<Vec<PreparedMovement>, RepositoryError> {
        let mut applied = self.applied_movements(transaction, record.id).await?;
        let (_, value_types) = self
            .revision_value_types(transaction, record.blueprint_id, record.blueprint_version)
            .await?;
        let mut prepared = Vec::new();
        for movement in triggered {
            if applied.contains(&movement.code)
                || !movement
                    .requires
                    .iter()
                    .all(|required| applied.contains(required))
            {
                continue;
            }
            // A signed movement with nothing to move does not apply, so the
            // movements that require it are skipped too.
            if let Some(movement) = self
                .resolve_movement(
                    transaction,
                    movement,
                    inputs,
                    &value_types,
                    default_context_id,
                    record.is_sample,
                )
                .await?
            {
                applied.insert(movement.code.clone());
                prepared.push(movement);
            }
        }
        Ok(prepared)
    }

    /// Blueprints whose movements a status of `record`'s blueprint applies
    /// through a relationship trigger, at their latest published revisions.
    pub(super) async fn line_blueprints(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<Vec<LineBlueprint>, RepositoryError> {
        let candidates: Vec<(Uuid, i64, Value)> = sqlx::query_as(
            r#"SELECT DISTINCT ON (b.id) b.id, b.version, b.movements
               FROM blueprints b
               WHERE b.workspace_id = $1 AND b.status = 'published' AND b.deleted_at IS NULL
                 AND b.kind = 'record' AND b.movements <> '[]'::jsonb
               ORDER BY b.id, b.version DESC"#,
        )
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?;
        let own_code: String = sqlx::query_scalar(
            "SELECT code FROM blueprints WHERE workspace_id = $1 AND id = $2 AND version = $3",
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_one(&mut **transaction)
        .await?;
        let mut lines = Vec::new();
        for (blueprint_id, version, movements) in candidates {
            let movements = parse_movements(movements)?;
            let relationships = trigger_relationships(&movements);
            if relationships.is_empty() {
                continue;
            }
            // The relationship must link to this record's blueprint.
            let links_here: bool = sqlx::query_scalar(
                r#"SELECT EXISTS (
                       SELECT 1 FROM attributes
                       WHERE workspace_id = $1 AND blueprint_id = $2 AND blueprint_version = $3
                         AND code = ANY($4) AND deleted_at IS NULL
                         AND (target_blueprint_code = $5 OR $5 = ANY(target_blueprint_codes)))"#,
            )
            .bind(self.workspace_id.0)
            .bind(blueprint_id)
            .bind(version)
            .bind(
                relationships
                    .iter()
                    .map(|code| code.to_string())
                    .collect::<Vec<_>>(),
            )
            .bind(&own_code)
            .fetch_one(&mut **transaction)
            .await?;
            if links_here {
                lines.push(LineBlueprint {
                    blueprint_id,
                    movements,
                });
            }
        }
        Ok(lines)
    }

    /// The records of `line` that link to `record_id` through `relationship`
    /// in the default context, in ID order.
    pub(super) async fn linked_lines(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        line: &LineBlueprint,
        relationship: &str,
        record_id: Uuid,
        default_context_id: Uuid,
    ) -> Result<Vec<(Uuid, i64)>, RepositoryError> {
        let lines: Vec<(Uuid, i64)> = sqlx::query_as(
            r#"SELECT DISTINCT av.record_id, r.blueprint_version FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = av.workspace_id
               JOIN records r ON r.id = av.record_id AND r.workspace_id = av.workspace_id
                AND r.deleted_at IS NULL
               WHERE av.workspace_id = $1 AND av.relationship_target_record_id = $2
                 AND av.active AND av.context_id = $3 AND a.code = $4 AND r.blueprint_id = $5
               ORDER BY av.record_id
               LIMIT $6"#,
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .bind(default_context_id)
        .bind(relationship)
        .bind(line.blueprint_id)
        .bind(MAX_MOVEMENT_LINES as i64 + 1)
        .fetch_all(&mut **transaction)
        .await?;
        if lines.len() > MAX_MOVEMENT_LINES {
            return Err(RepositoryError::MovementLinesExceeded {
                limit: MAX_MOVEMENT_LINES,
            });
        }
        Ok(lines)
    }

    /// Applies the movements of the records linked to `record` whose
    /// relationship triggers its status changes match, such as the material
    /// lines of an approved production order. All of them apply, or the
    /// save fails.
    ///
    /// The lines share what they read of the catalog, as the operations of a
    /// record batch do: see [`super::super::batch_memo`].
    pub(super) async fn apply_line_movements_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        changes: &[StatusChange],
        default_context_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let lines = self
            .line_blueprints(transaction, record.blueprint_id, record.blueprint_version)
            .await?;
        if lines.is_empty() {
            return Ok(());
        }
        if self.batch_memo().is_some() {
            return self
                .apply_lines_in(transaction, record, lines, changes, default_context_id)
                .await;
        }
        let batch = self.with_batch_memo();
        // The save locked `record`, so it holds the record-writes lock; the
        // relationship lock is taken again on first use.
        batch.claim_batch_connection(transaction, false);
        batch
            .apply_lines_in(transaction, record, lines, changes, default_context_id)
            .await?;
        // The lines' events precede the one of the save that applied them.
        batch.flush_batch_memo(transaction).await
    }

    async fn apply_lines_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        lines: Vec<LineBlueprint>,
        changes: &[StatusChange],
        default_context_id: Uuid,
    ) -> Result<(), RepositoryError> {
        for line in lines {
            // Sorted, so that every save applies and locks them in one order.
            let mut by_relationship: BTreeMap<&str, Vec<&MovementDefinition>> = BTreeMap::new();
            for movement in &line.movements {
                for trigger in &movement.apply_on {
                    if let Some(relationship) = trigger.relationship.as_deref()
                        && changes
                            .iter()
                            .any(|change| transition_matches(trigger, change, default_context_id))
                    {
                        let triggered = by_relationship.entry(relationship).or_default();
                        if !triggered.iter().any(|known| known.code == movement.code) {
                            triggered.push(movement);
                        }
                    }
                }
            }
            for (relationship, triggered) in by_relationship {
                // Declaration order, whatever order the triggers matched in.
                let mut triggered = triggered;
                triggered.sort_by_key(|movement| {
                    line.movements
                        .iter()
                        .position(|declared| declared.code == movement.code)
                });
                for (line_id, _) in self
                    .linked_lines(
                        transaction,
                        &line,
                        relationship,
                        record.id,
                        default_context_id,
                    )
                    .await?
                {
                    let line_record = self.lock_record(transaction, line_id).await?;
                    let inputs = self
                        .saved_inputs(transaction, line_id, default_context_id)
                        .await?;
                    let prepared = self
                        .prepare_triggered_in(
                            transaction,
                            &line_record,
                            &triggered,
                            &inputs,
                            default_context_id,
                        )
                        .await?;
                    if prepared.is_empty() {
                        continue;
                    }
                    let (_, changes, event) = self
                        .update_record_from_movement_in(
                            transaction,
                            line_id,
                            UpdateRecordFormRequest {
                                expected_updated_at: None,
                                values: movement_record_values(&prepared, default_context_id),
                                relationships: Vec::new(),
                                remove_values: Vec::new(),
                                system_tags: None,
                                system_metadata: None,
                            },
                        )
                        .await?;
                    self.for_movement_target(
                        MOVEMENT_LINE_AUDIT_ACTION,
                        line_id,
                        &prepared[0].code,
                    )
                    .stage_record_mutation(transaction, changes, event)
                    .await?;
                    self.apply_movements_in(
                        transaction,
                        &line_record,
                        &prepared,
                        default_context_id,
                    )
                    .await?;
                }
            }
        }
        Ok(())
    }
}
