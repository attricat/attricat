//! Guards that keep applied movements consistent across edits, status changes and deletion.

use std::collections::hash_map::Entry;

use super::*;

impl AttricatRepository {
    /// The status attributes of `record_id` that `values` write; only these
    /// can trigger movements.
    pub(in super::super) async fn written_status_codes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        values: &[NewAttributeValue],
    ) -> Result<Vec<String>, RepositoryError> {
        let (ids, codes): (Vec<Uuid>, Vec<String>) = values
            .iter()
            .filter_map(|value| match value {
                NewAttributeValue::Scalar {
                    attribute_id,
                    attribute_code,
                    ..
                } => Some((attribute_id, attribute_code)),
                NewAttributeValue::Relationship { .. } => None,
            })
            .fold(
                (Vec::new(), Vec::new()),
                |(mut ids, mut codes), (id, code)| {
                    ids.extend(*id);
                    codes.extend(code.clone());
                    (ids, codes)
                },
            );
        if ids.is_empty() && codes.is_empty() {
            return Ok(Vec::new());
        }
        // A batch answers once per revision and set of written attributes.
        const MEMO: &str = "written_status_codes";
        let memo = self.batch_memo_on(transaction);
        let memo_key = memo
            .and_then(|memo| memo.record_revision(record_id))
            .map(|revision| (revision, ids.clone(), codes.clone()));
        if let (Some(memo), Some(key)) = (memo, &memo_key)
            && let Some(written) = memo.cached::<Vec<String>>(MEMO, key)
        {
            return Ok(written);
        }
        let written: Vec<String> = sqlx::query_scalar(
            r#"SELECT DISTINCT a.code FROM attributes a
               JOIN records r ON r.blueprint_id = a.blueprint_id
                AND r.blueprint_version = a.blueprint_version AND r.workspace_id = a.workspace_id
               WHERE r.workspace_id = $1 AND r.id = $2 AND a.deleted_at IS NULL
                 AND (a.id = ANY($3) OR a.code = ANY($4))
                 AND a.value_schema ? $5"#,
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .bind(&ids)
        .bind(&codes)
        .bind(attricat_validation::status::STATUS_KEY)
        .fetch_all(&mut **transaction)
        .await?;
        if let (Some(memo), Some(key)) = (self.batch_memo(), &memo_key) {
            memo.cache(MEMO, key, written.clone());
        }
        Ok(written)
    }

    /// Locks, in ID order, the rows a status change of `record_id` may move:
    /// the record, the targets of its status-triggered movements and its
    /// lines with theirs. The update seam locks the record first otherwise,
    /// against the lock order. Only a write of a trigger status attribute
    /// needs it.
    pub(in super::super) async fn pre_lock_movement_rows(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        written: &[String],
    ) -> Result<(), RepositoryError> {
        if written.is_empty() {
            return Ok(());
        }
        let Some((blueprint_id, blueprint_version)) = sqlx::query_as::<_, (Uuid, i64)>(
            r#"SELECT blueprint_id, blueprint_version
               FROM records WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .fetch_optional(&mut **transaction)
        .await?
        else {
            return Ok(());
        };
        let movements = self
            .revision_movements(transaction, blueprint_id, blueprint_version)
            .await?;
        let own: Vec<&MovementDefinition> = movements
            .iter()
            .filter(|movement| {
                movement.apply_on.iter().any(|trigger| {
                    trigger.relationship.is_none() && written.contains(&trigger.attribute)
                })
            })
            .collect();
        let lines: Vec<LineBlueprint> = self
            .line_blueprints(transaction, blueprint_id, blueprint_version)
            .await?
            .into_iter()
            .filter(|line| {
                line.movements.iter().any(|movement| {
                    movement.apply_on.iter().any(|trigger| {
                        trigger.relationship.is_some() && written.contains(&trigger.attribute)
                    })
                })
            })
            .collect();
        if own.is_empty() && lines.is_empty() {
            return Ok(());
        }
        let default_context_id = self.default_movement_context(transaction).await?;
        // Movements write their target links: the relationship lock comes
        // before any record row.
        self.lock_relationship_cardinality_writes(transaction)
            .await?;
        let mut rows = BTreeSet::from([record_id]);
        if !own.is_empty() {
            let (_, value_types) = self
                .revision_value_types(transaction, blueprint_id, blueprint_version)
                .await?;
            self.collect_movement_targets(
                transaction,
                record_id,
                &own,
                &value_types,
                default_context_id,
                &mut rows,
            )
            .await?;
        }
        for line in &lines {
            // The lines share a few revisions of one blueprint.
            let mut line_value_types: HashMap<i64, HashMap<String, ValueType>> = HashMap::new();
            let triggered: Vec<&MovementDefinition> = line
                .movements
                .iter()
                .filter(|movement| {
                    movement
                        .apply_on
                        .iter()
                        .any(|trigger| trigger.relationship.is_some())
                })
                .collect();
            let relationships = trigger_relationships(triggered.iter().copied());
            for relationship in relationships {
                for (line_id, line_version) in self
                    .linked_lines(
                        transaction,
                        line,
                        relationship,
                        record_id,
                        default_context_id,
                    )
                    .await?
                {
                    rows.insert(line_id);
                    let value_types = match line_value_types.entry(line_version) {
                        Entry::Occupied(known) => known.into_mut(),
                        Entry::Vacant(unknown) => {
                            let (_, value_types) = self
                                .revision_value_types(transaction, line.blueprint_id, line_version)
                                .await?;
                            unknown.insert(value_types)
                        }
                    };
                    self.collect_movement_targets(
                        transaction,
                        line_id,
                        &triggered,
                        value_types,
                        default_context_id,
                        &mut rows,
                    )
                    .await?;
                }
            }
        }
        self.lock_records(transaction, &rows).await
    }

    /// Adds the existing targets of `owner_id`'s `movements`, found from its
    /// saved values, to `rows`. `value_types` are those of its revision.
    pub(super) async fn collect_movement_targets(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        owner_id: Uuid,
        movements: &[&MovementDefinition],
        value_types: &HashMap<String, ValueType>,
        default_context_id: Uuid,
        rows: &mut BTreeSet<Uuid>,
    ) -> Result<(), RepositoryError> {
        if movements.is_empty() {
            return Ok(());
        }
        let inputs = self
            .saved_inputs(transaction, owner_id, default_context_id)
            .await?;
        for movement in movements {
            if let Some(target) = self
                .movement_target_lookup(
                    transaction,
                    movement,
                    &inputs,
                    value_types,
                    default_context_id,
                )
                .await?
            {
                rows.insert(target);
            }
        }
        Ok(())
    }

    /// Rejects a change to a value a movement read or set when it applied:
    /// it applied once, so the balance would no longer match. A movement
    /// target's key values are kept the same way: movements found the target
    /// by them. Values are compared in the default context, the only one
    /// these values are editable in. A movement that has not applied yet,
    /// such as one waiting for an order's approval, leaves its values free.
    pub(in super::super) async fn ensure_movement_values_unchanged(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        if write.new_record {
            return Ok(());
        }
        // Movement flags are only ever set on blueprint attributes, never
        // record-scoped ones.
        let has_movements = write
            .attributes()
            .iter()
            .any(|attribute| attribute.movement_input || attribute.movement_managed);
        let mut guarded: Vec<(String, bool)> = write
            .attributes()
            .iter()
            .filter(|attribute| {
                attribute.movement_key && !attribute.movement_input && !attribute.movement_managed
            })
            .map(|attribute| (attribute.code.clone(), true))
            .collect();
        if has_movements {
            let applied = self
                .applied_movements_before(transaction, record.id)
                .await?;
            if !applied.is_empty() {
                let movements = self
                    .revision_movements(transaction, record.blueprint_id, record.blueprint_version)
                    .await?;
                let codes: BTreeSet<String> = movements
                    .iter()
                    .filter(|movement| applied.contains(&movement.code))
                    .flat_map(|movement| {
                        movement
                            .input_attributes()
                            .chain(movement.managed_attributes())
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .collect();
                guarded.extend(codes.into_iter().map(|code| (code, false)));
            }
        }
        if guarded.is_empty() {
            return Ok(());
        }
        let default_context_id = write.default_context_id()?;
        let (before, after) = self.before_and_after(transaction, write, record.id).await?;
        let input = |values: &RecordValues, code: &str| {
            default_value(values, code, default_context_id).map(DirectValue::key_input)
        };
        // A target key may be set when it has no value yet, as a target
        // created earlier in this transaction is, but never changed.
        if let Some((code, target_key)) = guarded.into_iter().find(|(code, target_key)| {
            let previous = input(&before, code);
            (previous.is_some() || !target_key) && previous != input(&after, code)
        }) {
            return Err(if target_key {
                RepositoryError::MovementTargetKeyImmutable { attribute: code }
            } else {
                RepositoryError::MovementImmutable { attribute: code }
            });
        }
        Ok(())
    }

    /// The lines of a record whose status applied their movements are
    /// settled: none can be added, moved to it or away from it. A line's own
    /// applied values are guarded by
    /// [`Self::ensure_movement_values_unchanged`].
    pub(in super::super) async fn ensure_movement_lines_open(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        if !write
            .attributes()
            .iter()
            .any(|attribute| attribute.movement_input)
        {
            return Ok(());
        }
        let movements = self
            .revision_movements(transaction, record.blueprint_id, record.blueprint_version)
            .await?;
        let relationships = trigger_relationships(&movements);
        if relationships.is_empty() {
            return Ok(());
        }
        let default_context_id = write.default_context_id()?;
        let (before, after) = self.before_and_after(transaction, write, record.id).await?;
        for relationship in relationships {
            let linked = |values: &RecordValues| {
                default_value(values, relationship, default_context_id)
                    .and_then(|value| linked_ids(value).first().copied())
            };
            let (previous, current) = (linked(&before), linked(&after));
            if previous == current && !write.new_record {
                continue;
            }
            for order_id in [previous, current].into_iter().flatten() {
                self.ensure_lines_open_for(
                    transaction,
                    record.blueprint_id,
                    relationship,
                    order_id,
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Refuses a change to the lines of `order_id` of one blueprint once
    /// its status applied any of their movements before this transaction.
    /// Lines of another blueprint settle separately, so an approved order's
    /// output lines stay open until its completion applies them.
    pub(super) async fn ensure_lines_open_for(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        line_blueprint_id: Uuid,
        relationship: &str,
        order_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let settled: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (
                   SELECT 1 FROM record_movement_applications m
                   JOIN attribute_values av ON av.record_id = m.record_id
                    AND av.workspace_id = m.workspace_id AND av.active
                    AND av.relationship_target_record_id = $2
                   JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = av.workspace_id
                    AND a.code = $3
                   JOIN records line ON line.id = m.record_id AND line.workspace_id = m.workspace_id
                    AND line.blueprint_id = $4 AND line.deleted_at IS NULL
                   WHERE m.workspace_id = $1 AND m.applied_at <> now())"#,
        )
        .bind(self.workspace_id.0)
        .bind(order_id)
        .bind(relationship)
        .bind(line_blueprint_id)
        .fetch_one(&mut **transaction)
        .await?;
        if settled {
            return Err(RepositoryError::MovementLinesLocked { order_id });
        }
        Ok(())
    }

    /// A record a movement applied to is reversed, never deleted; a line of
    /// a settled order stays with it; and a record that still holds a
    /// balance keeps it. Solution-pack samples are removed together, so they
    /// are exempt.
    pub(in super::super) async fn ensure_movement_deletable(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        if record.is_sample {
            return Ok(());
        }
        if !self
            .applied_movements(transaction, record.id)
            .await?
            .is_empty()
        {
            return Err(RepositoryError::MovementRecordUndeletable);
        }
        let movements = self
            .revision_movements(transaction, record.blueprint_id, record.blueprint_version)
            .await?;
        let relationships = trigger_relationships(&movements);
        if !relationships.is_empty() {
            let default_context_id = self.default_movement_context(transaction).await?;
            let inputs = self
                .saved_inputs(transaction, record.id, default_context_id)
                .await?;
            for relationship in relationships {
                if let Some(order_id) = inputs.relationship(relationship) {
                    self.ensure_lines_open_for(
                        transaction,
                        record.blueprint_id,
                        relationship,
                        order_id,
                    )
                    .await?;
                }
            }
        }
        let balances: Vec<String> = sqlx::query_scalar(
            r#"SELECT code FROM attributes
               WHERE workspace_id = $1 AND blueprint_id = $2 AND blueprint_version = $3
                 AND record_id IS NULL AND balance IS NOT NULL AND deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(record.blueprint_id)
        .bind(record.blueprint_version)
        .fetch_all(&mut **transaction)
        .await?;
        if balances.is_empty() {
            return Ok(());
        }
        let default_context_id = self.default_movement_context(transaction).await?;
        for attribute in balances {
            if let Some(balance) = self
                .default_context_number(transaction, record.id, &attribute, default_context_id)
                .await?
                .filter(|balance| !balance.is_zero())
            {
                return Err(RepositoryError::BalanceRecordNotEmpty { attribute, balance });
            }
        }
        Ok(())
    }
}
