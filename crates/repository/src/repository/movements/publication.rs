//! Checking movement definitions against the blueprints they name at publication.

use super::*;

impl AttricatRepository {
    /// Checks the movements, target scopes and picker filters of a revision
    /// about to be published against the blueprints they reference.
    pub(in super::super) async fn validate_publication_movements(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
    ) -> Result<(), RepositoryError> {
        for movement in &compiled.movements {
            self.validate_movement_targets(transaction, compiled, movement)
                .await?;
            self.validate_movement_triggers(transaction, compiled, movement)
                .await?;
        }
        for attribute in &compiled.attributes {
            self.validate_target_scope(transaction, compiled, attribute)
                .await?;
            self.validate_picker_filter(transaction, compiled, attribute)
                .await?;
        }
        self.validate_owned_records(transaction, compiled).await?;
        Ok(())
    }

    /// Checks a revision's `owned_records` against the blueprints they own,
    /// and the revision against the published blueprints that own its
    /// records: each back link must fit (see [`back_link_problem`]) and a
    /// blueprint's records are part of one kind of record at most. An owned
    /// blueprint not yet published is checked when it is.
    pub(super) async fn validate_owned_records(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
    ) -> Result<(), RepositoryError> {
        let invalid = |problem: String| Err(RepositoryError::InvalidBlueprintDefinition(problem));
        for attribute in &compiled.attributes {
            let Some(owned) = &attribute.owned_records else {
                continue;
            };
            if let Some(shape) = self
                .published_back_link(transaction, &owned.blueprint, &owned.back_link)
                .await?
                && let Some(problem) =
                    back_link_problem(&attribute.code, owned, &compiled.code, shape.as_ref())
            {
                return invalid(problem);
            }
            let others: Vec<String> = sqlx::query_scalar(
                r#"SELECT latest.code FROM (
                       SELECT DISTINCT ON (id) id, version, code FROM blueprints
                       WHERE workspace_id = $1 AND kind = $3 AND status = $4 AND deleted_at IS NULL
                       ORDER BY id, version DESC) latest
                   JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
                    AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
                   WHERE a.owned_blueprint_code = $2 AND latest.code <> $5
                   ORDER BY latest.code"#,
            )
            .bind(self.workspace_id.0)
            .bind(&owned.blueprint)
            .bind(BlueprintKind::Record.as_str())
            .bind(RevisionStatus::Published.as_str())
            .bind(&compiled.code)
            .fetch_all(&mut **transaction)
            .await?;
            if let Some(other) = others.first() {
                return invalid(format!(
                    "owned_records attribute '{}' owns records of '{}', which '{other}' already owns; records are part of one kind of record at most",
                    attribute.code, owned.blueprint
                ));
            }
        }
        // The published owners of this blueprint's records.
        let owners: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT latest.code, a.code, a.back_link FROM (
                   SELECT DISTINCT ON (id) id, version, code FROM blueprints
                   WHERE workspace_id = $1 AND kind = $3 AND status = $4 AND deleted_at IS NULL
                   ORDER BY id, version DESC) latest
               JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
                AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
               WHERE a.owned_blueprint_code = $2 AND a.back_link IS NOT NULL
                 AND latest.code <> $2
               ORDER BY latest.code"#,
        )
        .bind(self.workspace_id.0)
        .bind(&compiled.code)
        .bind(BlueprintKind::Record.as_str())
        .bind(RevisionStatus::Published.as_str())
        .fetch_all(&mut **transaction)
        .await?;
        for (owner_code, attribute_code, back_link) in owners {
            let owned = attricat_blueprint::OwnedRecords {
                blueprint: compiled.code.clone(),
                back_link,
            };
            if let Some(problem) = back_link_problem(
                &attribute_code,
                &owned,
                &owner_code,
                BackLinkShape::of(compiled, &owned.back_link).as_ref(),
            ) {
                return invalid(format!("blueprint '{owner_code}' {problem}"));
            }
        }
        Ok(())
    }

    /// The shape of attribute `back_link` of the latest published revision
    /// of the blueprint `code`: `None` when it has none, `Some(None)` when
    /// the revision lacks the attribute.
    pub(super) async fn published_back_link(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        code: &str,
        back_link: &str,
    ) -> Result<Option<Option<BackLinkShape>>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row {
            record_schema: Option<Value>,
            movements: Value,
            value_type: Option<String>,
            cardinality: Option<String>,
            context_editable: Option<String>,
            target_blueprint_code: Option<String>,
            target_blueprint_codes: Option<Vec<String>>,
        }
        let row: Option<Row> = sqlx::query_as(
            r#"SELECT b.record_schema, b.movements, a.value_type, a.cardinality, a.context_editable,
                      a.target_blueprint_code, a.target_blueprint_codes
               FROM (SELECT id, version, record_schema, movements FROM blueprints
                     WHERE workspace_id = $1 AND code = $2 AND status = $4 AND deleted_at IS NULL
                     ORDER BY version DESC LIMIT 1) b
               LEFT JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = b.id
                AND a.blueprint_version = b.version AND a.code = $3 AND a.deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(code)
        .bind(back_link)
        .bind(RevisionStatus::Published.as_str())
        .fetch_optional(&mut **transaction)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let Some(value_type) = row.value_type.as_deref().and_then(ValueType::parse) else {
            return Ok(Some(None));
        };
        let movements: Vec<MovementDefinition> =
            serde_json::from_value(row.movements).unwrap_or_default();
        let mut target_codes = row.target_blueprint_codes.unwrap_or_default();
        if let Some(target) = row.target_blueprint_code
            && target_codes.is_empty()
        {
            target_codes.push(target);
        }
        Ok(Some(Some(BackLinkShape {
            value_type,
            cardinality: row.cardinality.as_deref().and_then(Cardinality::parse),
            context_editable: row
                .context_editable
                .as_deref()
                .and_then(attricat_domain::attribute_options::ContextEditable::parse)
                .unwrap_or(attricat_domain::attribute_options::ContextEditable::All),
            target_codes,
            required: row
                .record_schema
                .as_ref()
                .and_then(|schema| schema.get("required"))
                .and_then(Value::as_array)
                .is_some_and(|required| {
                    required.iter().any(|code| code.as_str() == Some(back_link))
                }),
            movement_managed: movements.iter().any(|movement| {
                movement.target.relationship == back_link && !movement.target.editable
            }),
        })))
    }

    /// The relationships of published record blueprints, this one included,
    /// whose `picker_filter` or `target_scope` the just-published `target`
    /// revision no longer fits: their record pickers fail until they are
    /// fixed. Publication is not refused for them, as the target may be
    /// published before the blueprints that follow it.
    pub(in super::super) async fn target_reference_warnings(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        target: &CompiledBlueprint,
    ) -> Result<Vec<ReferenceWarning>, RepositoryError> {
        if target.kind != BlueprintKind::Record {
            return Ok(Vec::new());
        }
        let owners: Vec<TargetReferenceRow> = sqlx::query_as(
            r#"WITH latest AS (
                   SELECT DISTINCT ON (id) id, version, code, name FROM blueprints
                   WHERE workspace_id = $1 AND kind = $3 AND status = $4 AND deleted_at IS NULL
                   ORDER BY id, version DESC
               )
               SELECT latest.id AS blueprint_id, latest.code AS blueprint_code,
                      latest.name AS blueprint_name, a.code AS attribute_code,
                      a.target_blueprint_code, a.target_blueprint_codes,
                      a.picker_filter, a.target_scope
               FROM latest
               JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
                AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
               WHERE (a.picker_filter IS NOT NULL OR a.target_scope IS NOT NULL)
                 AND (a.target_blueprint_code = $2 OR $2 = ANY(a.target_blueprint_codes))
               ORDER BY latest.code, a.code"#,
        )
        .bind(self.workspace_id.0)
        .bind(&target.code)
        .bind(BlueprintKind::Record.as_str())
        .bind(RevisionStatus::Published.as_str())
        .fetch_all(&mut **transaction)
        .await?;
        let shapes = attribute_shapes(target);
        let shape = |code: &str| shapes.get(code).copied();
        let mut warnings = Vec::new();
        for owner in owners {
            let mut warn = |setting, message| {
                warnings.push(ReferenceWarning {
                    blueprint_id: owner.blueprint_id,
                    blueprint_code: owner.blueprint_code.clone(),
                    blueprint_name: owner.blueprint_name.clone(),
                    attribute_code: owner.attribute_code.clone(),
                    setting,
                    message,
                });
            };
            // A single target is stored only in `target_blueprint_code`.
            let only_target = if owner.target_blueprint_codes.is_empty() {
                owner.target_blueprint_code.as_deref() == Some(target.code.as_str())
            } else {
                owner.target_blueprint_codes == [target.code.as_str()]
            };
            if only_target
                && let Some(conditions) = owner.picker_filter.as_ref().and_then(|value| {
                    serde_json::from_value::<Vec<PickerFilter>>(value.clone()).ok()
                })
                && let Some(problem) =
                    picker_filter_problem(&owner.attribute_code, &conditions, &target.code, shape)
            {
                warn(TargetReferenceSetting::PickerFilter, problem);
            }
            if owner.target_blueprint_code.as_deref() == Some(target.code.as_str())
                && let Some(scope) = owner
                    .target_scope
                    .as_ref()
                    .and_then(|value| serde_json::from_value::<TargetScope>(value.clone()).ok())
                && let Some(problem) =
                    target_scope_problem(&owner.attribute_code, &scope, &target.code, shape)
            {
                warn(TargetReferenceSetting::TargetScope, problem);
            }
        }
        Ok(warnings)
    }

    /// A picker filter's conditions name attributes of the target blueprint,
    /// with an operator and value that suit each one's type, as record search
    /// checks a filter. Like a scope, it is not checked while the target has
    /// no published revision.
    pub(super) async fn validate_picker_filter(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
        attribute: &EffectiveAttribute,
    ) -> Result<(), RepositoryError> {
        if attribute.picker_filter.is_empty() {
            return Ok(());
        }
        let Some(target_code) = picker_filter_target(attribute) else {
            return Ok(());
        };
        let Some(shapes) = self
            .target_shapes(transaction, compiled, target_code)
            .await?
        else {
            return Ok(());
        };
        match picker_filter_problem(
            &attribute.code,
            &attribute.picker_filter,
            target_code,
            |code| shapes.get(code).copied(),
        ) {
            Some(problem) => Err(RepositoryError::InvalidBlueprintDefinition(problem)),
            None => Ok(()),
        }
    }

    pub(super) async fn validate_movement_targets(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
        movement: &MovementDefinition,
    ) -> Result<(), RepositoryError> {
        let invalid = |message: String| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "movement '{}' is invalid: {message}",
                movement.code
            ))
        };
        let target_code = &movement.target.blueprint;
        let target = self
            .published_blueprint(transaction, target_code)
            .await?
            .ok_or_else(|| {
                invalid(format!(
                    "target blueprint '{target_code}' has no published revision"
                ))
            })?;
        if !target
            .attributes
            .get(&movement.target.balance)
            .is_some_and(|attribute| attribute.balance.is_some())
        {
            return Err(invalid(format!(
                "'{}' is not a balance attribute of '{target_code}'",
                movement.target.balance
            )));
        }
        let key = target
            .unique_keys
            .iter()
            .find(|key| key.code == movement.target.key)
            .ok_or_else(|| {
                invalid(format!(
                    "'{target_code}' has no unique key '{}'",
                    movement.target.key
                ))
            })?;
        if key.scope != UniqueKeyScope::Workspace {
            return Err(invalid(format!(
                "unique key '{}' must have workspace scope",
                key.code
            )));
        }
        let key_attributes: BTreeSet<&str> = key.attributes.iter().map(String::as_str).collect();
        let mapped: BTreeSet<&str> = movement.target.values.keys().map(String::as_str).collect();
        if key_attributes != mapped {
            return Err(invalid(format!(
                "target values must map exactly the attributes of unique key '{}': {}",
                key.code,
                key.attributes.join(", ")
            )));
        }
        let own = |code: &str| {
            compiled
                .attributes
                .iter()
                .find(|attribute| attribute.code == code)
        };
        for (key_attribute, source) in &movement.target.values {
            let (Some(target_attribute), Some(source)) =
                (target.attributes.get(key_attribute), own(source))
            else {
                return Err(invalid(format!("unknown key attribute '{key_attribute}'")));
            };
            let same_targets = source.value_type != ValueType::Relationship
                // Target lists compare as sets: their order is not meaningful.
                || target_attribute.targets().iter().collect::<BTreeSet<_>>()
                    == source.target_blueprints.iter().collect::<BTreeSet<_>>();
            if target_attribute.value_type() != Some(source.value_type) || !same_targets {
                return Err(invalid(format!(
                    "'{}' and key attribute '{key_attribute}' of '{target_code}' must have the same type and targets",
                    source.code
                )));
            }
        }
        if let Some(factor) = &movement.factor {
            let relationship = own(&factor.relationship)
                .ok_or_else(|| invalid(format!("unknown attribute '{}'", factor.relationship)))?;
            let factor_code = &relationship.target_blueprints[0];
            let factor_blueprint = self
                .published_blueprint(transaction, factor_code)
                .await?
                .ok_or_else(|| {
                    invalid(format!(
                        "factor blueprint '{factor_code}' has no published revision"
                    ))
                })?;
            if !factor_blueprint
                .attributes
                .get(&factor.attribute)
                .and_then(ReferencedAttribute::value_type)
                .is_some_and(|value_type| {
                    matches!(value_type, ValueType::Number | ValueType::Integer)
                })
            {
                return Err(invalid(format!(
                    "factor '{}' must be a number or integer attribute of '{factor_code}'",
                    factor.attribute
                )));
            }
        }
        Ok(())
    }

    /// A trigger through a relationship names a status of the linked
    /// blueprint, and options of that status.
    pub(super) async fn validate_movement_triggers(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
        movement: &MovementDefinition,
    ) -> Result<(), RepositoryError> {
        let invalid = |message: String| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "movement '{}' is invalid: {message}",
                movement.code
            ))
        };
        for trigger in &movement.apply_on {
            let Some(relationship) = &trigger.relationship else {
                continue;
            };
            let Some(linked) = compiled
                .attributes
                .iter()
                .find(|attribute| &attribute.code == relationship)
                .and_then(|attribute| attribute.target_blueprints.first())
            else {
                return Err(invalid(format!("unknown relationship '{relationship}'")));
            };
            let schema = if linked == &compiled.code {
                compiled
                    .attributes
                    .iter()
                    .find(|attribute| attribute.code == trigger.attribute)
                    .and_then(|attribute| attribute.value_schema.clone())
            } else {
                self.published_blueprint(transaction, linked)
                    .await?
                    .ok_or_else(|| {
                        invalid(format!("blueprint '{linked}' has no published revision"))
                    })?
                    .attributes
                    .get(&trigger.attribute)
                    .and_then(|attribute| attribute.value_schema.clone())
            };
            let options: Vec<String> = schema
                .as_ref()
                .filter(|schema| {
                    schema
                        .get(attricat_validation::status::STATUS_KEY)
                        .is_some()
                })
                .map(|schema| {
                    attricat_validation::status::status_option_labels(schema)
                        .into_iter()
                        .map(|(code, _)| code.to_owned())
                        .collect()
                })
                .ok_or_else(|| {
                    invalid(format!(
                        "'{}' is not a status attribute of '{linked}'",
                        trigger.attribute
                    ))
                })?;
            for option in std::iter::once(&trigger.to).chain(&trigger.from) {
                if !options.contains(option) {
                    return Err(invalid(format!(
                        "'{option}' is not an option of status '{}' of '{linked}'",
                        trigger.attribute
                    )));
                }
            }
        }
        Ok(())
    }

    /// A scope names a relationship of the target blueprint that links to
    /// the same blueprint as the scoped record's `equals`. A target without a
    /// published revision has no records to offer yet, so it is not checked.
    pub(super) async fn validate_target_scope(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
        attribute: &EffectiveAttribute,
    ) -> Result<(), RepositoryError> {
        let Some(scope) = &attribute.target_scope else {
            return Ok(());
        };
        let Some(target_code) = target_scope_target(attribute) else {
            return Ok(());
        };
        let Some(shapes) = self
            .target_shapes(transaction, compiled, target_code)
            .await?
        else {
            return Ok(());
        };
        match target_scope_problem(&attribute.code, scope, target_code, |code| {
            shapes.get(code).copied()
        }) {
            Some(problem) => Err(RepositoryError::InvalidBlueprintDefinition(problem)),
            None => Ok(()),
        }
    }

    /// The attributes of `target_code` a relationship of `compiled` is checked
    /// against: those about to be published when it targets its own blueprint,
    /// otherwise the published ones. `None` when it has no published revision.
    async fn target_shapes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        compiled: &CompiledBlueprint,
        target_code: &str,
    ) -> Result<Option<HashMap<String, TargetAttributeShape>>, RepositoryError> {
        if target_code == compiled.code {
            return Ok(Some(attribute_shapes(compiled)));
        }
        Ok(self
            .published_blueprint(transaction, target_code)
            .await?
            .map(|target| {
                target
                    .attributes
                    .into_iter()
                    .filter_map(|(code, attribute)| Some((code, attribute.shape()?)))
                    .collect()
            }))
    }

    pub(super) async fn published_blueprint(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        code: &str,
    ) -> Result<Option<PublishedBlueprint>, RepositoryError> {
        let Some((blueprint_id, version, unique_keys)) =
            sqlx::query_as::<_, (Uuid, i64, serde_json::Value)>(concat!(
                "SELECT id, version, unique_keys",
                latest_published_record_blueprint_sql!()
            ))
            .bind(self.workspace_id.0)
            .bind(code)
            .fetch_optional(&mut **transaction)
            .await?
        else {
            return Ok(None);
        };
        let unique_keys = serde_json::from_value(unique_keys)
            .map_err(RepositoryError::invalid_blueprint_definition)?;
        let attributes = sqlx::query_as::<_, ReferencedAttribute>(
            r#"SELECT code, value_type, cardinality, target_blueprint_code,
                      target_blueprint_codes, balance, value_schema
               FROM attributes
               WHERE workspace_id = $1 AND blueprint_id = $2 AND blueprint_version = $3
                 AND deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(version)
        .fetch_all(&mut **transaction)
        .await?
        .into_iter()
        .map(|attribute| (attribute.code.clone(), attribute))
        .collect();
        Ok(Some(PublishedBlueprint {
            unique_keys,
            attributes,
        }))
    }
}

/// The attributes of a compiled revision by code.
fn attribute_shapes(compiled: &CompiledBlueprint) -> HashMap<String, TargetAttributeShape> {
    compiled
        .attributes
        .iter()
        .map(|attribute| {
            (
                attribute.code.clone(),
                TargetAttributeShape::from(attribute),
            )
        })
        .collect()
}
