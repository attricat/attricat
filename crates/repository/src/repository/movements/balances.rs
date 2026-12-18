//! Finding movement targets by unique key and applying balance changes to them.

use super::*;

/// Decodes a revision's stored movements.
pub(super) fn parse_movements(
    movements: Value,
) -> Result<Vec<MovementDefinition>, RepositoryError> {
    serde_json::from_value(movements).map_err(RepositoryError::invalid_blueprint_definition)
}

/// The relationships whose records' statuses trigger `movements`.
pub(super) fn trigger_relationships<'a>(
    movements: impl IntoIterator<Item = &'a MovementDefinition>,
) -> BTreeSet<&'a str> {
    movements
        .into_iter()
        .flat_map(|movement| &movement.apply_on)
        .filter_map(|trigger| trigger.relationship.as_deref())
        .collect()
}

/// The value `values` hold for attribute `code` in the default context.
pub(super) fn default_value<'a>(
    values: &'a RecordValues,
    code: &str,
    default_context_id: Uuid,
) -> Option<&'a DirectValue> {
    values
        .attributes
        .get(code)
        .and_then(|attribute| attribute.by_context.get(&default_context_id))
}

/// A scalar value core writes for attribute `code` in the default context.
pub(super) fn scalar_value(
    code: &str,
    default_context_id: Uuid,
    value: Value,
) -> NewAttributeValue {
    NewAttributeValue::Scalar {
        attribute_id: None,
        attribute_code: Some(code.to_owned()),
        context_id: Some(default_context_id),
        value,
    }
}

/// A link core writes for relationship `code` in the default context.
pub(super) fn relationship_value(
    code: &str,
    default_context_id: Uuid,
    target_record_id: Uuid,
) -> NewAttributeValue {
    NewAttributeValue::Relationship {
        attribute_id: None,
        attribute_code: Some(code.to_owned()),
        context_id: Some(default_context_id),
        target_record_id,
    }
}

impl AttricatRepository {
    /// The latest published revision of a movement's target blueprint and
    /// the unique key that finds its target.
    pub(super) async fn target_unique_key(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        movement: &MovementDefinition,
    ) -> Result<(Uuid, i64, EnforcedUniqueKey), RepositoryError> {
        // A batch resolves each target once, as it resolves its creates'
        // revisions once.
        const MEMO: &str = "movement_target_key";
        let memo_key = (&movement.target.blueprint, &movement.target.key);
        if let Some(found) = self
            .batch_memo()
            .and_then(|memo| memo.cached::<(Uuid, i64, EnforcedUniqueKey)>(MEMO, &memo_key))
        {
            return Ok(found);
        }
        let workspace_id = self.workspace_id.0;
        let blueprint = &movement.target.blueprint;
        let (blueprint_id, version): (Uuid, i64) = sqlx::query_as(concat!(
            "SELECT id, version",
            latest_published_record_blueprint_sql!()
        ))
        .bind(workspace_id)
        .bind(blueprint)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or_else(|| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "movement '{}' targets blueprint '{blueprint}', which has no published revision",
                movement.code
            ))
        })?;
        let key = super::super::structural_constraints::enforced_unique_keys(
            transaction,
            workspace_id,
            blueprint_id,
        )
        .await?
        .into_iter()
        .find(|key| key.code == movement.target.key)
        .ok_or_else(|| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "movement '{}' needs unique key '{}' of '{blueprint}'",
                movement.code, movement.target.key
            ))
        })?;
        if let Some(memo) = self.batch_memo() {
            memo.cache(MEMO, &memo_key, (blueprint_id, version, key.clone()));
        }
        Ok((blueprint_id, version, key))
    }

    /// Locks the target a client picked for an editable movement and
    /// returns the key values the record lacks, copied from the target. It
    /// must be a live record of the target blueprint, and the key values the
    /// record has must be the target's: `422 movement_target_mismatch`.
    pub(super) async fn picked_target_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        movement: &MovementDefinition,
        picked: Uuid,
        inputs: &SubmittedValues,
        value_types: &HashMap<String, ValueType>,
        default_context_id: Uuid,
    ) -> Result<Vec<NewAttributeValue>, RepositoryError> {
        let (blueprint_id, _, key) = self.target_unique_key(transaction, movement).await?;
        let target = self
            .lock_record(transaction, picked)
            .await
            .map_err(|error| match error {
                RepositoryError::NotFound(_) => {
                    RepositoryError::NotFound("relationship target record")
                }
                error => error,
            })?;
        if target.blueprint_id != blueprint_id {
            return Err(RepositoryError::RelationshipTargetTypeMismatch);
        }
        let target_values = self
            .saved_inputs(transaction, picked, default_context_id)
            .await?;
        let mut copied = Vec::new();
        for (key_attribute, source) in &movement.target.values {
            let value_type = value_types.get(source).copied();
            let mismatch = || RepositoryError::MovementTargetMismatch {
                attribute: source.clone(),
                key_attribute: key_attribute.clone(),
                record_id: picked,
            };
            match (inputs.get(source), target_values.get(key_attribute)) {
                (Some(given), Some(held)) => {
                    if !same_key_value(value_type, key.case_sensitive, given, held) {
                        return Err(mismatch());
                    }
                }
                (Some(_), None) => return Err(mismatch()),
                (None, Some(held)) => copied.push(match held.clone() {
                    Submitted::Relationship(linked) => {
                        relationship_value(source, default_context_id, linked)
                    }
                    Submitted::Scalar(value) => {
                        scalar_value(source, default_context_id, typed_scalar(value_type, value))
                    }
                }),
                (None, None) => {}
            }
        }
        Ok(copied)
    }

    /// The target blueprint, unique key and normalized key hash a movement's
    /// inputs find its target by, and the values a missing target is
    /// created with.
    pub(super) async fn movement_target_key(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        movement: &MovementDefinition,
        inputs: &SubmittedValues,
        value_types: &HashMap<String, ValueType>,
        default_context_id: Uuid,
    ) -> Result<TargetKey, RepositoryError> {
        let missing = || RepositoryError::MovementTargetMissing {
            blueprint: movement.target.blueprint.clone(),
            key: movement.target.key.clone(),
        };
        let (blueprint_id, version, key) = self.target_unique_key(transaction, movement).await?;
        let mut components = Vec::with_capacity(key.attributes.len());
        let mut create_values = Vec::with_capacity(key.attributes.len());
        for key_attribute in &key.attributes {
            let source = movement
                .target
                .values
                .get(key_attribute)
                .ok_or_else(missing)?;
            let value_type = *value_types.get(source).ok_or_else(missing)?;
            let (input, create_value) = match inputs.get(source).ok_or_else(missing)? {
                Submitted::Relationship(target) => (
                    Value::String(target.to_string()),
                    relationship_value(key_attribute, default_context_id, *target),
                ),
                Submitted::Scalar(value) => (
                    value.clone(),
                    scalar_value(key_attribute, default_context_id, value.clone()),
                ),
            };
            components.push(
                attricat_validation::unique_key::normalize_key_component(
                    value_type,
                    &input,
                    key.case_sensitive,
                )
                .ok_or_else(missing)?,
            );
            create_values.push(create_value);
        }
        Ok(TargetKey {
            blueprint_id,
            version,
            key_code: key.code,
            hash: key_hash(&Value::Array(components)),
            create_values,
        })
    }

    /// The existing target of a movement, without locking it.
    pub(super) async fn movement_target_lookup(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        movement: &MovementDefinition,
        inputs: &SubmittedValues,
        value_types: &HashMap<String, ValueType>,
        default_context_id: Uuid,
    ) -> Result<Option<Uuid>, RepositoryError> {
        if let Some(picked) = picked_target(movement, inputs) {
            return Ok(Some(picked));
        }
        let Ok(key) = self
            .movement_target_key(
                transaction,
                movement,
                inputs,
                value_types,
                default_context_id,
            )
            .await
        else {
            // Missing inputs fail later, when the movement applies.
            return Ok(None);
        };
        self.target_by_key(transaction, &key, default_context_id, false)
            .await
    }

    /// The live record `key` finds in the default context, locked for
    /// update when `lock` is set.
    pub(super) async fn target_by_key(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        key: &TargetKey,
        default_context_id: Uuid,
        lock: bool,
    ) -> Result<Option<Uuid>, RepositoryError> {
        let sql = if lock {
            concat!(target_by_key_sql!(), " FOR UPDATE OF e")
        } else {
            target_by_key_sql!()
        };
        Ok(sqlx::query_scalar(sql)
            .bind(self.workspace_id.0)
            .bind(key.blueprint_id)
            .bind(&key.key_code)
            .bind(default_context_id)
            .bind(&key.hash)
            .fetch_optional(&mut **transaction)
            .await?)
    }

    /// Finds the movement's target by its unique key and locks it, or
    /// creates it with the key values when the movement allows. Concurrent
    /// movements to one missing target serialize on the key, so only the
    /// first creates it.
    pub(super) async fn movement_target_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        movement: &MovementDefinition,
        inputs: &SubmittedValues,
        value_types: &HashMap<String, ValueType>,
        default_context_id: Uuid,
        sample: bool,
    ) -> Result<Uuid, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let key = self
            .movement_target_key(
                transaction,
                movement,
                inputs,
                value_types,
                default_context_id,
            )
            .await?;
        // The record-writer lock comes before any record row lock.
        lock_record_writes(transaction, workspace_id, false).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!(
                "movement-target-key:{workspace_id}:{}:{}:{}",
                key.blueprint_id, key.key_code, key.hash
            ))
            .execute(&mut **transaction)
            .await?;
        let found = self
            .target_by_key(transaction, &key, default_context_id, true)
            .await?;
        if let Some(target_id) = found {
            return Ok(target_id);
        }
        if !movement.target.create_missing {
            return Err(RepositoryError::MovementTargetMissing {
                blueprint: movement.target.blueprint.clone(),
                key: movement.target.key.clone(),
            });
        }
        // A target has no movements of its own to resolve first; boxing
        // breaks the async recursion through the create seam.
        let (target, changes, event) = Box::pin(self.create_record_in_transaction(
            transaction,
            ChosenIdRecordCreate {
                record_id: Uuid::new_v4(),
                blueprint_id: key.blueprint_id,
                blueprint_version: key.version,
                values: key.create_values,
                files: CreateFileValues::None,
                system_tags: if sample {
                    vec![super::super::SAMPLE_SYSTEM_TAG.to_owned()]
                } else {
                    Vec::new()
                },
                system_metadata: json!({}),
                host_sample_marker: sample,
            },
        ))
        .await?;
        self.for_movement_target(MOVEMENT_TARGET_AUDIT_ACTION, target.id, &movement.code)
            .stage_record_mutation(transaction, changes, event)
            .await?;
        Ok(target.id)
    }

    /// Changes each target's balance by its movement's amount, records the
    /// application, and stages the targets' updates.
    pub(in super::super) async fn apply_movements_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        movements: &[PreparedMovement],
        default_context_id: Uuid,
    ) -> Result<(), RepositoryError> {
        for movement in movements {
            self.apply_balance_in(transaction, record, movement, default_context_id)
                .await?;
            // The balance change above holds the target's row lock until
            // commit, so the target's next sequence is the order its
            // balances changed in.
            sqlx::query(
                r#"INSERT INTO record_movement_applications
                       (workspace_id, record_id, movement_code, target_record_id, balance_code,
                        amount, direction, sequence)
                   VALUES ($1, $2, $3, $4, $5, $6, $7,
                           (SELECT COALESCE(MAX(sequence), 0) + 1 FROM record_movement_applications
                            WHERE workspace_id = $1 AND target_record_id = $4))"#,
            )
            .bind(self.workspace_id.0)
            .bind(record.id)
            .bind(&movement.code)
            .bind(movement.target_id)
            .bind(&movement.balance)
            .bind(movement.amount)
            .bind(movement.direction.as_str())
            .execute(&mut **transaction)
            .await?;
        }
        Ok(())
    }

    /// One movement's balance change on its locked target. The balance's
    /// `min` applies to it minus its `reserved` balance, and a change to a
    /// reserved balance keeps the balance holding it at its `min`.
    pub(super) async fn apply_balance_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        movement: &PreparedMovement,
        default_context_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let balances: Vec<(String, String, sqlx::types::Json<BalancePolicy>)> = sqlx::query_as(
            r#"SELECT a.code, a.value_type, a.balance FROM attributes a
               JOIN records r ON r.blueprint_id = a.blueprint_id
                AND r.blueprint_version = a.blueprint_version AND r.workspace_id = a.workspace_id
               WHERE r.workspace_id = $1 AND r.id = $2 AND a.balance IS NOT NULL
                 AND a.record_id IS NULL AND a.deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(movement.target_id)
        .fetch_all(&mut **transaction)
        .await?;
        let policy_of = |code: &str| {
            balances
                .iter()
                .find(|(balance, _, _)| balance == code)
                .map(|(_, value_type, policy)| (value_type.as_str(), &policy.0))
        };
        let (value_type, policy) = policy_of(&movement.balance).ok_or_else(|| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "movement '{}' changes '{}', which is not a balance of its target's revision",
                movement.code, movement.balance
            ))
        })?;
        let current = self
            .default_context_number(
                transaction,
                movement.target_id,
                &movement.balance,
                default_context_id,
            )
            .await?
            .unwrap_or(Decimal::ZERO);
        let balance = match movement.direction {
            MovementDirection::In => current.checked_add(movement.amount),
            MovementDirection::Out => current.checked_sub(movement.amount),
        }
        .ok_or_else(|| RepositoryError::MovementQuantityInvalid {
            attribute: movement.quantity.clone(),
        })?;
        if ValueType::parse(value_type) == Some(ValueType::Integer) && !balance.fract().is_zero() {
            return Err(RepositoryError::MovementQuantityInvalid {
                attribute: movement.quantity.clone(),
            });
        }
        // This balance, less what its reserved balance holds.
        if let Some(minimum) = policy.min {
            let held = match &policy.reserved {
                Some(reserved) => Some(
                    self.default_context_number(
                        transaction,
                        movement.target_id,
                        reserved,
                        default_context_id,
                    )
                    .await?
                    .unwrap_or(Decimal::ZERO),
                ),
                None => None,
            };
            if balance - held.unwrap_or(Decimal::ZERO) < minimum {
                return Err(RepositoryError::BalanceBelowMinimum(Box::new(
                    super::super::error::BalanceShortage {
                        attribute: movement.balance.clone(),
                        record_id: movement.target_id,
                        available: current - held.unwrap_or(Decimal::ZERO),
                        requested: movement.amount,
                        minimum,
                        reserved: held,
                    },
                )));
            }
        }
        // A balance that holds part of another, such as reserved stock,
        // cannot hold more than the other allows.
        for (holder, _, holder_policy) in &balances {
            if holder_policy.0.reserved.as_deref() != Some(movement.balance.as_str()) {
                continue;
            }
            let Some(minimum) = holder_policy.0.min else {
                continue;
            };
            let total = self
                .default_context_number(transaction, movement.target_id, holder, default_context_id)
                .await?
                .unwrap_or(Decimal::ZERO);
            if total - balance < minimum {
                return Err(RepositoryError::BalanceBelowMinimum(Box::new(
                    super::super::error::BalanceShortage {
                        attribute: holder.clone(),
                        record_id: movement.target_id,
                        available: total - current,
                        requested: movement.amount,
                        minimum,
                        reserved: Some(current),
                    },
                )));
            }
        }
        let (_, changes, event) = self
            .update_record_from_movement_in(
                transaction,
                movement.target_id,
                UpdateRecordFormRequest {
                    expected_updated_at: None,
                    values: vec![scalar_value(
                        &movement.balance,
                        default_context_id,
                        decimal_json(balance),
                    )],
                    relationships: Vec::new(),
                    remove_values: Vec::new(),
                    system_tags: None,
                    system_metadata: None,
                },
            )
            .await?;
        let mut repository = self.for_movement_target(
            MOVEMENT_BALANCE_AUDIT_ACTION,
            movement.target_id,
            &movement.code,
        );
        if let Some(audit) = repository.audit_context.as_mut()
            && let Value::Object(metadata) = &mut audit.metadata
        {
            metadata.insert(
                MOVEMENT_AUDIT_METADATA_KEY.to_owned(),
                json!({
                    "code": movement.code,
                    "record_id": record.id,
                    "direction": movement.direction.as_str(),
                    "balance": movement.balance,
                    "amount": movement.amount.normalize().to_string(),
                }),
            );
        }
        repository
            .stage_record_mutation(transaction, changes, event)
            .await
    }

    /// A record's current number or integer in the default context.
    pub(super) async fn default_context_number(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_code: &str,
        default_context_id: Uuid,
    ) -> Result<Option<Decimal>, RepositoryError> {
        Ok(sqlx::query_scalar::<_, Option<Decimal>>(
            r#"SELECT COALESCE(av.value_number, av.value_integer::numeric)
               FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = av.workspace_id
               WHERE av.workspace_id = $1 AND av.record_id = $2 AND a.code = $3
                 AND av.context_id = $4 AND av.active
                 AND av.relationship_target_record_id IS NULL AND a.record_id IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .bind(attribute_code)
        .bind(default_context_id)
        .fetch_optional(&mut **transaction)
        .await?
        .flatten())
    }

    /// The repository auditing a movement's write to `target_id` under
    /// `action`, sharing the request and correlation IDs.
    pub(super) fn for_movement_target(
        &self,
        action: &str,
        target_id: Uuid,
        movement: &str,
    ) -> Self {
        let mut repository = self.clone();
        if let Some(audit) = repository.audit_context.as_mut() {
            audit.action = action.to_owned();
            audit.target = json!({ "type": "record", "id": target_id });
            if let Value::Object(metadata) = &mut audit.metadata {
                metadata.insert(
                    MOVEMENT_AUDIT_METADATA_KEY.to_owned(),
                    json!({ "code": movement }),
                );
            }
        }
        repository
    }
}
