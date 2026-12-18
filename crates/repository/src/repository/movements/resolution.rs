//! Resolving a record's movements and their reversals from submitted values.

use super::*;

impl PreparedMovement {
    /// The values core sets on the movement record: its target, unless the
    /// record holds it already, and, when declared, the moved amount.
    pub(super) fn record_values(&self, default_context_id: Uuid) -> Vec<NewAttributeValue> {
        let mut values = Vec::new();
        if !self.picked {
            values.push(relationship_value(
                &self.target_relationship,
                default_context_id,
                self.target_id,
            ));
        }
        if let Some(result) = &self.result {
            values.push(scalar_value(
                result,
                default_context_id,
                decimal_json(self.signed_amount),
            ));
        }
        values.extend(self.copied.iter().cloned());
        values
    }
}

impl SubmittedValues {
    /// The last value submitted for each attribute in the default context,
    /// as the create writes it.
    pub(super) fn new(
        values: &[NewAttributeValue],
        codes: &HashMap<Uuid, String>,
        default_context_id: Uuid,
    ) -> Self {
        let mut submitted = HashMap::new();
        for value in values {
            let (attribute_id, attribute_code, context_id, value) = match value {
                NewAttributeValue::Scalar {
                    attribute_id,
                    attribute_code,
                    context_id,
                    value,
                } => (
                    attribute_id,
                    attribute_code,
                    context_id,
                    Submitted::Scalar(value.clone()),
                ),
                NewAttributeValue::Relationship {
                    attribute_id,
                    attribute_code,
                    context_id,
                    target_record_id,
                } => (
                    attribute_id,
                    attribute_code,
                    context_id,
                    Submitted::Relationship(*target_record_id),
                ),
            };
            if context_id.is_some_and(|id| id != default_context_id) {
                continue;
            }
            let code = attribute_code
                .clone()
                .or_else(|| attribute_id.and_then(|id| codes.get(&id).cloned()));
            if let Some(code) = code {
                submitted.insert(code, value);
            }
        }
        Self(submitted)
    }

    /// A saved record's default-context values. Numbers keep their exact
    /// decimal text.
    pub(super) fn saved(record: &RecordValues, default_context_id: Uuid) -> Self {
        let mut submitted = HashMap::new();
        for (code, attribute) in &record.attributes {
            if attribute.record_scoped {
                continue;
            }
            let Some(direct) = attribute.by_context.get(&default_context_id) else {
                continue;
            };
            let value = if attribute.value_type == ValueType::Relationship {
                match linked_ids(direct).first() {
                    Some(target) => Submitted::Relationship(*target),
                    None => continue,
                }
            } else {
                Submitted::Scalar(direct.key_input())
            };
            submitted.insert(code.clone(), value);
        }
        Self(submitted)
    }

    pub(super) fn get(&self, code: &str) -> Option<&Submitted> {
        self.0.get(code)
    }

    pub(super) fn relationship(&self, code: &str) -> Option<Uuid> {
        match self.get(code) {
            Some(Submitted::Relationship(target)) => Some(*target),
            _ => None,
        }
    }

    pub(super) fn decimal(&self, code: &str) -> Option<Decimal> {
        match self.get(code) {
            Some(Submitted::Scalar(Value::Number(number))) => number.to_string().parse().ok(),
            Some(Submitted::Scalar(Value::String(text))) => text.parse().ok(),
            _ => None,
        }
    }
}

/// The record IDs of a relationship's direct value.
pub(super) fn linked_ids(value: &DirectValue) -> Vec<Uuid> {
    match &value.value {
        Value::Array(targets) => targets
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|target| Uuid::parse_str(target).ok())
            .collect(),
        Value::String(target) => Uuid::parse_str(target).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Whether a submitted reversal input is the original's value; numbers
/// compare by value, so `2` and `2.0` match.
pub(super) fn same_input(given: &Submitted, original: &Submitted) -> bool {
    let decimal = |value: &Value| match value {
        Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
        Value::String(text) => text.parse::<Decimal>().ok(),
        _ => None,
    };
    match (given, original) {
        (Submitted::Relationship(given), Submitted::Relationship(original)) => given == original,
        (Submitted::Scalar(given), Submitted::Scalar(original)) => {
            given == original || (decimal(given).is_some() && decimal(given) == decimal(original))
        }
        _ => false,
    }
}

/// The target a client picked for an editable movement, if any.
pub(super) fn picked_target(
    movement: &MovementDefinition,
    inputs: &SubmittedValues,
) -> Option<Uuid> {
    movement
        .target
        .editable
        .then(|| inputs.relationship(&movement.target.relationship))
        .flatten()
}

/// Whether a record's key value is the target's, compared as the unique key
/// compares them (case-insensitively unless the key is case-sensitive).
pub(super) fn same_key_value(
    value_type: Option<ValueType>,
    case_sensitive: bool,
    given: &Submitted,
    held: &Submitted,
) -> bool {
    let component = |value: &Submitted| {
        let input = match value {
            Submitted::Relationship(target) => Value::String(target.to_string()),
            Submitted::Scalar(value) => value.clone(),
        };
        value_type.and_then(|value_type| {
            attricat_validation::unique_key::normalize_key_component(
                value_type,
                &input,
                case_sensitive,
            )
        })
    };
    match (component(given), component(held)) {
        (Some(given), Some(held)) => given == held,
        _ => same_input(given, held),
    }
}

/// A saved scalar written back: a number's exact decimal text as a number.
pub(super) fn typed_scalar(value_type: Option<ValueType>, value: Value) -> Value {
    match (&value, value_type) {
        (Value::String(text), Some(ValueType::Number | ValueType::Integer)) => {
            text.parse::<Decimal>().map_or(value.clone(), decimal_json)
        }
        _ => value,
    }
}

/// A decimal as the JSON number the value pipeline parses back into it.
pub(super) fn decimal_json(value: Decimal) -> Value {
    serde_json::from_str(&value.normalize().to_string()).expect("a decimal is a JSON number")
}

/// Whether a status change in the default context is one of a movement's
/// own-status triggers.
pub(super) fn own_trigger_matches(
    trigger: &MovementTrigger,
    change: &StatusChange,
    default_context_id: Uuid,
) -> bool {
    trigger.relationship.is_none() && transition_matches(trigger, change, default_context_id)
}

pub(super) fn transition_matches(
    trigger: &MovementTrigger,
    change: &StatusChange,
    default_context_id: Uuid,
) -> bool {
    change.context_id == default_context_id
        && change.attribute_code == trigger.attribute
        && change.after.as_str() == Some(trigger.to.as_str())
        && trigger
            .from
            .as_deref()
            .is_none_or(|from| change.before.as_str() == Some(from))
}

impl AttricatRepository {
    /// The movements of a record blueprint revision; empty for most.
    pub(in super::super) async fn revision_movements(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<Vec<MovementDefinition>, RepositoryError> {
        const MEMO: &str = "revision_movements";
        let key = (blueprint_id, blueprint_version);
        if let Some(movements) = self
            .batch_memo()
            .and_then(|memo| memo.cached::<Vec<MovementDefinition>>(MEMO, &key))
        {
            return Ok(movements);
        }
        let movements: Option<Value> = sqlx::query_scalar(
            "SELECT movements FROM blueprints WHERE workspace_id = $1 AND id = $2 AND version = $3",
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_optional(&mut **transaction)
        .await?;
        let movements = match movements {
            Some(movements) => parse_movements(movements)?,
            None => Vec::new(),
        };
        if let Some(memo) = self.batch_memo() {
            memo.cache(MEMO, &key, movements.clone());
        }
        Ok(movements)
    }

    /// The revision's attribute codes by ID and value types by code.
    pub(super) async fn revision_value_types(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<(HashMap<Uuid, String>, HashMap<String, ValueType>), RepositoryError> {
        const MEMO: &str = "revision_value_types";
        let key = (blueprint_id, blueprint_version);
        if let Some(types) = self.batch_memo().and_then(|memo| {
            memo.cached::<(HashMap<Uuid, String>, HashMap<String, ValueType>)>(MEMO, &key)
        }) {
            return Ok(types);
        }
        let attributes: Vec<(Uuid, String, String)> = sqlx::query_as(
            r#"SELECT id, code, value_type FROM attributes
               WHERE workspace_id = $1 AND blueprint_id = $2 AND blueprint_version = $3
                 AND record_id IS NULL AND deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_all(&mut **transaction)
        .await?;
        let codes: HashMap<Uuid, String> = attributes
            .iter()
            .map(|(id, code, _)| (*id, code.clone()))
            .collect();
        let value_types: HashMap<String, ValueType> = attributes
            .iter()
            .filter_map(|(_, code, value_type)| {
                ValueType::parse(value_type).map(|value_type| (code.clone(), value_type))
            })
            .collect();
        if let Some(memo) = self.batch_memo() {
            memo.cache(MEMO, &key, (codes.clone(), value_types.clone()));
        }
        Ok((codes, value_types))
    }

    /// Resolves the movements a record applies as it is created, from its
    /// submitted `values`: those without status triggers, with their
    /// targets found through their unique keys and locked, or created. A
    /// reversal instead moves back what the record it reverses moved. The
    /// caller holds the relationship lock and has not inserted the record
    /// yet. A sample record's missing target is created as a sample too, so
    /// removing samples removes it.
    pub(in super::super) async fn prepare_movements_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        blueprint_version: i64,
        values: &[NewAttributeValue],
        movements: Vec<MovementDefinition>,
        sample: bool,
    ) -> Result<Vec<PreparedMovement>, RepositoryError> {
        let default_context_id = self.default_movement_context(transaction).await?;
        let (codes, value_types) = self
            .revision_value_types(transaction, blueprint_id, blueprint_version)
            .await?;
        let submitted = SubmittedValues::new(values, &codes, default_context_id);
        if let Some((reversal, original_id)) = movements.iter().find_map(|movement| {
            let reversal = movement.reversal.as_ref()?;
            Some((
                reversal.relationship.clone(),
                submitted.relationship(&reversal.relationship)?,
            ))
        }) {
            return self
                .prepare_reversal_in(
                    transaction,
                    blueprint_id,
                    &movements,
                    &reversal,
                    original_id,
                    &submitted,
                    default_context_id,
                )
                .await;
        }
        let mut prepared = Vec::new();
        for movement in movements
            .iter()
            .filter(|movement| movement.applies_on_create())
        {
            if let Some(picked) = picked_target(movement, &submitted) {
                self.validate_relationship_target(
                    transaction,
                    picked,
                    std::slice::from_ref(&movement.target.blueprint),
                )
                .await?;
            }
            prepared.extend(
                self.resolve_movement(
                    transaction,
                    movement,
                    &submitted,
                    &value_types,
                    default_context_id,
                    sample,
                )
                .await?,
            );
        }
        Ok(prepared)
    }

    pub(super) async fn default_movement_context(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<Uuid, RepositoryError> {
        self.resolve_context_id(transaction, None)
            .await?
            .ok_or(RepositoryError::InvalidContext)
    }

    /// The amount a movement moves and its target, locked or created.
    /// `None` when a `signed` movement's quantity is zero or empty: it moves
    /// nothing, so it does not apply, reads no factor and finds no target.
    pub(super) async fn resolve_movement(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        movement: &MovementDefinition,
        inputs: &SubmittedValues,
        value_types: &HashMap<String, ValueType>,
        default_context_id: Uuid,
        sample: bool,
    ) -> Result<Option<PreparedMovement>, RepositoryError> {
        let quantity = inputs.decimal(&movement.quantity);
        let quantity = if movement.signed {
            match quantity.filter(|quantity| !quantity.is_zero()) {
                Some(quantity) => quantity,
                None => return Ok(None),
            }
        } else {
            quantity
                .filter(|quantity| *quantity > Decimal::ZERO)
                .ok_or_else(|| RepositoryError::MovementQuantityInvalid {
                    attribute: movement.quantity.clone(),
                })?
        };
        let factor = match &movement.factor {
            Some(factor) => match inputs.relationship(&factor.relationship) {
                Some(linked) => self
                    .default_context_number(
                        transaction,
                        linked,
                        &factor.attribute,
                        default_context_id,
                    )
                    .await?
                    .filter(|factor| *factor > Decimal::ZERO)
                    .ok_or_else(|| RepositoryError::MovementFactorInvalid {
                        attribute: factor.attribute.clone(),
                    })?,
                None => Decimal::ONE,
            },
            None => Decimal::ONE,
        };
        let signed_amount = quantity.checked_mul(factor).ok_or_else(|| {
            RepositoryError::MovementQuantityInvalid {
                attribute: movement.quantity.clone(),
            }
        })?;
        // Only a signed quantity can be negative: it moves the other way.
        let direction = if signed_amount.is_sign_negative() {
            movement.direction.reversed()
        } else {
            movement.direction
        };
        let (target_id, picked, copied) = match picked_target(movement, inputs) {
            Some(picked) => {
                let copied = self
                    .picked_target_in(
                        transaction,
                        movement,
                        picked,
                        inputs,
                        value_types,
                        default_context_id,
                    )
                    .await?;
                (picked, true, copied)
            }
            None => (
                self.movement_target_in(
                    transaction,
                    movement,
                    inputs,
                    value_types,
                    default_context_id,
                    sample,
                )
                .await?,
                false,
                Vec::new(),
            ),
        };
        Ok(Some(PreparedMovement {
            code: movement.code.clone(),
            direction,
            quantity: movement.quantity.clone(),
            target_id,
            target_relationship: movement.target.relationship.clone(),
            picked,
            balance: movement.target.balance.clone(),
            result: movement.result.clone(),
            amount: signed_amount.abs(),
            signed_amount,
            copied,
        }))
    }

    /// A reversal of `original_id`: every movement that applied to the
    /// original, moved back the other way in reverse order. The original and
    /// its targets are locked, in ID order, so two reversals of one record
    /// cannot both pass the check that none exists. The reversal's inputs are
    /// the original's: submitted ones must match, and missing ones are
    /// copied.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_reversal_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        movements: &[MovementDefinition],
        reversal: &str,
        original_id: Uuid,
        submitted: &SubmittedValues,
        default_context_id: Uuid,
    ) -> Result<Vec<PreparedMovement>, RepositoryError> {
        let applications = sqlx::query_as::<_, Application>(
            r#"SELECT applied_at, movement_code, target_record_id, balance_code, amount, direction
               FROM record_movement_applications
               WHERE workspace_id = $1 AND record_id = $2"#,
        )
        .bind(self.workspace_id.0)
        .bind(original_id)
        .fetch_all(&mut **transaction)
        .await?;
        // Latest first; one save applied its movements in declaration order.
        let declared = |code: &str| movements.iter().position(|movement| movement.code == code);
        let mut applications = applications;
        applications.sort_by(|first, second| {
            (second.applied_at, declared(&second.movement_code))
                .cmp(&(first.applied_at, declared(&first.movement_code)))
        });
        if applications.is_empty() {
            return Err(RepositoryError::MovementNotApplied {
                record_id: original_id,
            });
        }
        // A set iterates in ID order, the order rows are locked in.
        let rows: BTreeSet<Uuid> = std::iter::once(original_id)
            .chain(
                applications
                    .iter()
                    .map(|application| application.target_record_id),
            )
            .collect();
        for row in rows {
            self.lock_record(transaction, row).await?;
        }
        let original_inputs = self
            .saved_inputs(transaction, original_id, default_context_id)
            .await?;
        if original_inputs.relationship(reversal).is_some() {
            return Err(RepositoryError::MovementReversalOfReversal {
                record_id: original_id,
            });
        }
        let reversed_by: Option<Uuid> = sqlx::query_scalar(
            r#"SELECT av.record_id FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = av.workspace_id
               JOIN records r ON r.id = av.record_id AND r.workspace_id = av.workspace_id
                AND r.deleted_at IS NULL
               WHERE av.workspace_id = $1 AND av.relationship_target_record_id = $2
                 AND av.active AND a.code = $3 AND r.blueprint_id = $4
               LIMIT 1"#,
        )
        .bind(self.workspace_id.0)
        .bind(original_id)
        .bind(reversal)
        .bind(blueprint_id)
        .fetch_optional(&mut **transaction)
        .await?;
        if let Some(reversed_by) = reversed_by {
            return Err(RepositoryError::MovementAlreadyReversed {
                record_id: original_id,
                reversed_by,
            });
        }
        let mut copied_codes = HashSet::new();
        let mut prepared = Vec::with_capacity(applications.len());
        for application in applications {
            let movement = movements
                .iter()
                .find(|movement| movement.code == application.movement_code)
                .ok_or_else(|| {
                    RepositoryError::InvalidBlueprintDefinition(format!(
                        "movement '{}' that applied to record {original_id} is no longer declared",
                        application.movement_code
                    ))
                })?;
            let direction = MovementDirection::parse(&application.direction)
                .ok_or(RepositoryError::InvalidStoredAttributeValue)?;
            // A reversal moves back on the original's target, whichever
            // record a client names.
            if movement.target.editable
                && submitted
                    .relationship(&movement.target.relationship)
                    .is_some_and(|given| given != application.target_record_id)
            {
                return Err(RepositoryError::MovementReversalMismatch {
                    attribute: movement.target.relationship.clone(),
                });
            }
            let inputs = std::iter::once(movement.quantity.as_str())
                .chain(
                    movement
                        .factor
                        .iter()
                        .map(|factor| factor.relationship.as_str()),
                )
                .chain(movement.target.values.values().map(String::as_str));
            let mut copied = Vec::new();
            for code in inputs {
                let Some(original_value) = original_inputs.get(code) else {
                    if submitted.get(code).is_some() {
                        return Err(RepositoryError::MovementReversalMismatch {
                            attribute: code.to_owned(),
                        });
                    }
                    continue;
                };
                match submitted.get(code) {
                    Some(given) if !same_input(given, original_value) => {
                        return Err(RepositoryError::MovementReversalMismatch {
                            attribute: code.to_owned(),
                        });
                    }
                    Some(_) => {}
                    None if copied_codes.insert(code.to_owned()) => {
                        copied.push(match original_value.clone() {
                            Submitted::Relationship(target_record_id) => {
                                relationship_value(code, default_context_id, target_record_id)
                            }
                            Submitted::Scalar(value) => scalar_value(
                                code,
                                default_context_id,
                                // Exact decimal text goes back as a number.
                                match &value {
                                    Value::String(text) => text
                                        .parse::<Decimal>()
                                        .ok()
                                        .filter(|_| movement.quantity == code)
                                        .map_or(value.clone(), decimal_json),
                                    _ => value,
                                },
                            ),
                        });
                    }
                    None => {}
                }
            }
            // The reversal's result is the original's: negative when a
            // signed quantity moved the original against its direction.
            let signed_amount = if direction == movement.direction {
                application.amount
            } else {
                -application.amount
            };
            prepared.push(PreparedMovement {
                code: movement.code.clone(),
                direction: direction.reversed(),
                quantity: movement.quantity.clone(),
                target_id: application.target_record_id,
                target_relationship: movement.target.relationship.clone(),
                picked: false,
                balance: application.balance_code,
                result: movement.result.clone(),
                amount: application.amount,
                signed_amount,
                copied,
            });
        }
        Ok(prepared)
    }

    /// A record's values before this transaction and as this write leaves
    /// them; a record without values reads as empty.
    pub(super) async fn before_and_after(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record_id: Uuid,
    ) -> Result<(RecordValues, RecordValues), RepositoryError> {
        let before = load_record(
            transaction,
            self.workspace_id.0,
            record_id,
            RecordState::Before,
        )
        .await?
        .unwrap_or_default();
        let after = write
            .after_record(transaction, self.workspace_id.0, record_id)
            .await?
            .unwrap_or_default();
        Ok((before, after))
    }

    /// The movement inputs `record_id` holds in the default context, as
    /// saved in this transaction.
    pub(super) async fn saved_inputs(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        default_context_id: Uuid,
    ) -> Result<SubmittedValues, RepositoryError> {
        let values = load_record(
            transaction,
            self.workspace_id.0,
            record_id,
            RecordState::After,
        )
        .await?
        .ok_or(RepositoryError::NotFound("record"))?;
        Ok(SubmittedValues::saved(&values, default_context_id))
    }
}
