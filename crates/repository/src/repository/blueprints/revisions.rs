//! Creating, validating and publishing blueprint revisions.

use super::*;

impl AttricatRepository {
    pub async fn create_blueprint(
        &self,
        input: CreateBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let result = self
            .create_blueprint_in_transaction(&mut transaction, Uuid::new_v4(), input)
            .await?;
        self.commit_mutation_with_event(
            transaction,
            blueprint_event(self, BLUEPRINT_CREATED_V1, &result.blueprint),
        )
        .await?;
        self.get_blueprint_by_code_and_version(&result.blueprint.code, result.blueprint.version)
            .await?
            .ok_or(RepositoryError::NotFound("blueprint"))
    }

    /// Shared mutation seam for callers that atomically persist additional
    /// evidence with an ordinary first blueprint revision.
    pub(in super::super) async fn create_blueprint_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        input: CreateBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        let compiled =
            compile_new_definition(transaction, self.workspace_id.0, &input.definition).await?;
        // Serialize all blueprint/context writers for one workspace code. The
        // shared logical namespace is required by solution-pack mappings and
        // also prevents ordinary creates from racing an applying plan.
        let workspace_id = self.workspace_id.0;
        super::super::lock_workspace_resource_code(transaction, workspace_id, &compiled.code)
            .await?;
        if !super::super::workspace_resource_code_matches(transaction, workspace_id, &compiled.code)
            .await?
            .is_empty()
        {
            return Err(RepositoryError::CodeTaken(CodedResource::Blueprint));
        }
        self.insert_blueprint_revision_in_transaction(
            transaction,
            blueprint_id,
            1,
            input.definition,
            compiled,
        )
        .await
    }

    pub async fn create_blueprint_revision(
        &self,
        blueprint_id: Uuid,
        input: CreateBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let result = self
            .create_blueprint_revision_in_transaction(&mut transaction, blueprint_id, input)
            .await?;
        self.commit_mutation_with_event(
            transaction,
            blueprint_event(self, BLUEPRINT_REVISION_CREATED_V1, &result.blueprint),
        )
        .await?;
        self.get_blueprint_by_code_and_version(&result.blueprint.code, result.blueprint.version)
            .await?
            .ok_or(RepositoryError::NotFound("blueprint"))
    }

    /// Runs every check that creating the blueprint, or its next revision when
    /// `blueprint_id` is given, would run, then rolls back so nothing is stored.
    pub async fn validate_blueprint(
        &self,
        blueprint_id: Option<Uuid>,
        input: CreateBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let result = match blueprint_id {
            Some(blueprint_id) => {
                self.create_blueprint_revision_in_transaction(&mut transaction, blueprint_id, input)
                    .await
            }
            None => {
                self.create_blueprint_in_transaction(&mut transaction, Uuid::new_v4(), input)
                    .await
            }
        };
        transaction.rollback().await?;
        match (blueprint_id, result) {
            // Saving would store nothing new, but the definition itself is
            // fine: it is the revision it matches.
            (Some(blueprint_id), Err(RepositoryError::BlueprintRevisionUnchanged { version })) => {
                self.get_blueprint_revision(blueprint_id, version)
                    .await?
                    .ok_or(RepositoryError::NotFound("blueprint version"))
            }
            (_, result) => result,
        }
    }

    /// Serializes changes to one blueprint on its first revision, which never
    /// changes. Locking the latest instead would let a waiter resume on a
    /// revision that is no longer the latest and reuse its successor's
    /// version, so callers read the latest afterwards in its own statement.
    pub(super) async fn lock_blueprint_family(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query(
            "SELECT 1 FROM blueprints WHERE id = $1 AND workspace_id = $2 ORDER BY version LIMIT 1 FOR UPDATE",
        )
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    async fn create_blueprint_revision_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        input: CreateBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        self.lock_blueprint_family(transaction, blueprint_id)
            .await?;
        let latest = sqlx::query_as::<_, LatestBlueprint>(
            "SELECT version, code, definition_hash FROM blueprints WHERE id = $1 AND workspace_id = $2 ORDER BY version DESC LIMIT 1",
        )
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(RepositoryError::NotFound("blueprint"))?;

        let compiled =
            compile_new_definition(transaction, self.workspace_id.0, &input.definition).await?;
        if latest.code.as_deref() != Some(compiled.code.as_str()) {
            return Err(RepositoryError::InvalidBlueprintDefinition(
                "blueprint code cannot change across revisions".to_owned(),
            ));
        }
        // Only the latest revision counts: returning to an earlier definition,
        // such as removing a field the latest revision added, is a change.
        if latest.definition_hash == compiled.raw_definition_hash {
            return Err(RepositoryError::BlueprintRevisionUnchanged {
                version: latest.version,
            });
        }
        self.validate_generated_resets(transaction, blueprint_id, &compiled)
            .await?;

        self.insert_blueprint_revision_in_transaction(
            transaction,
            blueprint_id,
            latest.version + 1,
            input.definition,
            compiled,
        )
        .await
    }

    /// Refuses a revision that changes the `reset` of an attribute an earlier
    /// revision of the family generated. Counters are keyed by attribute code
    /// and period, so a new `reset` reads a different period and restarts
    /// numbering at `start`, handing out numbers earlier records already hold.
    /// `start` may change: it only seeds a period that has no counter yet,
    /// and each period of a resetting attribute renders its own date tokens.
    /// The caller holds the family's revision lock.
    async fn validate_generated_resets(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        compiled: &attricat_blueprint::CompiledBlueprint,
    ) -> Result<(), RepositoryError> {
        let requested: HashMap<_, _> = compiled
            .attributes
            .iter()
            .filter_map(|attribute| {
                attribute
                    .generated
                    .as_ref()
                    .map(|generated| (attribute.code.as_str(), generated.reset))
            })
            .collect();
        if requested.is_empty() {
            return Ok(());
        }
        // Every earlier declaration of an attribute agrees on `reset`, so the
        // latest one stands for all of them.
        let previous = sqlx::query_as::<_, (String, sqlx::types::Json<GeneratedValue>)>(
            r#"SELECT DISTINCT ON (code) code, generated FROM attributes
               WHERE workspace_id = $1 AND blueprint_id = $2 AND generated IS NOT NULL
               ORDER BY code, blueprint_version DESC"#,
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .fetch_all(&mut **transaction)
        .await?;
        for (attribute, previous) in previous {
            if let Some(&requested) = requested.get(attribute.as_str())
                && requested != previous.0.reset
            {
                return Err(RepositoryError::GeneratedResetChanged {
                    attribute,
                    previous: previous.0.reset,
                    requested,
                });
            }
        }
        Ok(())
    }

    async fn insert_blueprint_revision_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        version: i64,
        definition: String,
        compiled: attricat_blueprint::CompiledBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        let includes = serde_json::to_value(&compiled.includes).map_err(|error| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "could not serialize generated includes: {error}"
            ))
        })?;
        let views = serde_json::to_value(&compiled.views).map_err(|error| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "could not serialize generated views: {error}"
            ))
        })?;
        let unique_keys = serde_json::to_value(&compiled.unique_keys).map_err(|error| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "could not serialize unique keys: {error}"
            ))
        })?;
        let movements = serde_json::to_value(&compiled.movements).map_err(|error| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "could not serialize movements: {error}"
            ))
        })?;
        validate_duplicate_values(&compiled)?;
        let duplicate = compiled
            .duplicate
            .as_ref()
            .map(|policy| serde_json::to_value(policy).expect("duplicate policy serializes"));
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(
            AssertSqlSafe(format!(r#"INSERT INTO blueprints (id, workspace_id, code, name, kind, version, includes, views, record_schema, status, definition, definition_hash, unique_keys, movements, duplicate)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'draft', $10, $11, $12, $13, $14)
               RETURNING {BLUEPRINT_COLUMNS}"#)),
        )
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .bind(compiled.code)
        .bind(compiled.name)
        .bind(compiled.kind.as_str())
        .bind(version)
        .bind(includes)
        .bind(views)
        .bind(compiled.record_schema)
        .bind(definition)
        .bind(compiled.raw_definition_hash)
        .bind(unique_keys)
        .bind(movements)
        .bind(duplicate)
        .fetch_one(&mut **transaction)
        .await?
        .into_domain();

        let mut attributes = Vec::with_capacity(compiled.attributes.len());
        for attribute in compiled.attributes {
            validate_attribute_default_value(&attribute)?;
            attributes.push(
                sqlx::query_as::<_, Db<Attribute>>(
                    r#"INSERT INTO attributes (id, workspace_id, blueprint_id, blueprint_version, code, name, value_type, value_schema, extension_type, default_value, default_from, file_policy, target_blueprint_code, cardinality, target_cardinality, tags, context_fallback, context_editable, readonly, position, target_blueprint_codes, hierarchy, generated, balance, target_scope, picker_filter, lock_when_referenced, owned_blueprint_code, back_link)
                       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29)
                       RETURNING id, blueprint_id, blueprint_version, code, name, value_type, value_schema, extension_type, default_value, default_from, file_policy, target_blueprint_code, target_blueprint_codes, cardinality, target_cardinality, hierarchy, tags, context_fallback, context_editable, readonly, lock_when_referenced, owned_blueprint_code, back_link, generated, balance, target_scope, picker_filter, position, created_at, updated_at, deleted_at"#,
                )
                .bind(Uuid::new_v4())
                .bind(self.workspace_id.0)
                .bind(blueprint_id)
                .bind(version)
                .bind(attribute.code)
                .bind(attribute.name)
                .bind(attribute.value_type.as_str())
                .bind(attribute.value_schema)
                .bind(attribute.extension_type)
                .bind(attribute.default_value)
                .bind(attribute.default_from)
                .bind(attribute.file_policy.map(|policy| serde_json::to_value(policy).expect("file policy serializes")))
                .bind(attribute.target_blueprint)
                .bind(attribute.cardinality.map(Cardinality::as_str))
                .bind(attribute.target_cardinality.map(Cardinality::as_str))
                .bind(serde_json::to_value(attribute.tags).expect("attribute tags serialize"))
                .bind(attribute.context_fallback.as_str())
                .bind(attribute.context_editable.as_str())
                .bind(attribute.readonly)
                .bind(attribute.position)
                .bind(if attribute.target_blueprints.len() > 1 {
                    attribute.target_blueprints
                } else {
                    Vec::new()
                })
                .bind(attribute.hierarchy)
                .bind(attribute.generated.map(|generated| serde_json::to_value(generated).expect("generated value serializes")))
                .bind(attribute.balance.map(|balance| serde_json::to_value(balance).expect("balance policy serializes")))
                .bind(attribute.target_scope.map(|scope| serde_json::to_value(scope).expect("target scope serializes")))
                .bind((!attribute.picker_filter.is_empty()).then(|| serde_json::to_value(&attribute.picker_filter).expect("picker filter serializes")))
                .bind(attribute.lock_when_referenced)
                .bind(attribute.owned_records.as_ref().map(|owned| owned.blueprint.clone()))
                .bind(attribute.owned_records.map(|owned| owned.back_link))
                .fetch_one(&mut **transaction)
                .await?
                .into_domain(),
            );
        }

        let selected = selected_descriptions(
            &mut **transaction,
            self.workspace_id.0,
            &blueprint.definition,
        )
        .await?;
        describe_attributes(&blueprint.definition, &mut attributes, &selected);
        Ok(BlueprintWithAttributes {
            blueprint,
            attributes,
            table_path_attributes: Vec::new(),
            owner: None,
        })
    }

    /// Publishes a draft revision. Enabled rules the revision no longer fits
    /// are returned as warnings, and their managers notified.
    pub async fn publish_blueprint_revision(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<PublishedBlueprint, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL
               FOR UPDATE"#
        )))
        .bind(blueprint_id)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut *transaction)
        .await?
        .into_domain()
        .ok_or(RepositoryError::NotFound("blueprint version"))?;
        let (rule_warnings, reference_warnings) = if blueprint.status == RevisionStatus::Draft {
            // Installed renderers and target revisions can change after a draft
            // is saved, so repeat resolution at the publication boundary.
            let compiled = crate::blueprint_resolver::compile_definition(
                &mut transaction,
                self.workspace_id.0,
                &blueprint.definition,
            )
            .await?;
            // A draft may sit while its provider is upgraded. Publication is
            // the pinning boundary, so persist the freshly resolved immutable
            // declaration rather than relying on the earlier draft snapshot.
            for attribute in compiled
                .attributes
                .iter()
                .filter(|attribute| attribute.extension_type.is_some())
            {
                validate_attribute_default_value(attribute)?;
                sqlx::query(
                    "UPDATE attributes SET value_type = $1, value_schema = $2, extension_type = $3, updated_at = now() WHERE blueprint_id = $4 AND blueprint_version = $5 AND code = $6 AND workspace_id = $7",
                )
                .bind(attribute.value_type.as_str())
                .bind(&attribute.value_schema)
                .bind(&attribute.extension_type)
                .bind(blueprint_id)
                .bind(version)
                .bind(&attribute.code)
                .bind(self.workspace_id.0)
                .execute(&mut *transaction)
                .await?;
            }
            self.validate_publication_roles(&mut transaction, &blueprint.definition)
                .await?;
            self.ensure_targets_not_archived(&mut transaction, blueprint_id, version)
                .await?;
            self.validate_publication_movements(&mut transaction, &compiled)
                .await?;
            let includes_published = sqlx::query_scalar::<_, bool>(
                r#"SELECT NOT EXISTS (
                       SELECT 1
                       FROM jsonb_array_elements($1) include
                       WHERE NOT EXISTS (
                           SELECT 1
                           FROM blueprints included
                           WHERE included.code = include ->> 'code'
                             AND included.workspace_id = $2
                             AND included.version = (include ->> 'version')::bigint
                             AND included.kind = 'mixin'
                             AND included.status = 'published'
                             AND included.deleted_at IS NULL
                       )
                   )"#,
            )
            .bind(&blueprint.includes)
            .bind(self.workspace_id.0)
            .fetch_one(&mut *transaction)
            .await?;
            if !includes_published {
                return Err(RepositoryError::BlueprintNotPublished);
            }
            let previous_constraints = self
                .enforced_structural_constraints(&mut transaction, blueprint_id)
                .await?;
            sqlx::query(
                "UPDATE blueprints SET status = 'published', published_at = now(), updated_at = now() WHERE id = $1 AND version = $2 AND workspace_id = $3",
            )
            .bind(blueprint_id)
            .bind(version)
            .bind(self.workspace_id.0)
            .execute(&mut *transaction)
            .await?;
            advance_generation(&mut transaction, self.workspace_id.0, Generation::Attricat).await?;
            self.apply_published_structural_constraints(
                &mut transaction,
                blueprint_id,
                &previous_constraints,
            )
            .await?;
            self.sync_blueprint_connector_jobs(
                &mut transaction,
                blueprint_id,
                version,
                &blueprint.definition,
            )
            .await?;
            let rule_warnings = self
                .warn_about_rules_not_fitting(&mut transaction, &blueprint)
                .await?;
            let reference_warnings = self
                .target_reference_warnings(&mut transaction, &compiled)
                .await?;
            self.commit_mutation_with_event(
                transaction,
                blueprint_event(self, BLUEPRINT_PUBLISHED_V1, &blueprint),
            )
            .await?;
            (rule_warnings, reference_warnings)
        } else {
            self.commit_mutation(transaction).await?;
            (Vec::new(), Vec::new())
        };
        Ok(PublishedBlueprint {
            blueprint: self
                .get_blueprint_revision(blueprint_id, version)
                .await?
                .ok_or(RepositoryError::NotFound("blueprint version"))?,
            rule_warnings,
            reference_warnings,
        })
    }

    pub(in super::super) async fn publish_blueprint_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<Blueprint, RepositoryError> {
        let mut blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL
               FOR UPDATE"#
        )))
        .bind(blueprint_id)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction)
        .await?
        .into_domain()
        .ok_or(RepositoryError::NotFound("blueprint version"))?;
        if blueprint.status == RevisionStatus::Draft {
            let compiled =
                compile_definition(transaction, self.workspace_id.0, &blueprint.definition).await?;
            self.validate_publication_roles(transaction, &blueprint.definition)
                .await?;
            self.ensure_targets_not_archived(transaction, blueprint_id, version)
                .await?;
            self.validate_publication_movements(transaction, &compiled)
                .await?;
            let includes_published = sqlx::query_scalar::<_, bool>(
                r#"SELECT NOT EXISTS (
                       SELECT 1 FROM jsonb_array_elements($1) include
                       WHERE NOT EXISTS (
                           SELECT 1 FROM blueprints included
                           WHERE included.code = include ->> 'code'
                             AND included.workspace_id = $2
                             AND included.version = (include ->> 'version')::bigint
                             AND included.kind = 'mixin'
                             AND included.status = 'published'
                             AND included.deleted_at IS NULL))"#,
            )
            .bind(&blueprint.includes)
            .bind(self.workspace_id.0)
            .fetch_one(&mut **transaction)
            .await?;
            if !includes_published {
                return Err(RepositoryError::BlueprintNotPublished);
            }
            let previous_constraints = self
                .enforced_structural_constraints(transaction, blueprint_id)
                .await?;
            blueprint = sqlx::query_as::<_, Db<Blueprint>>(
                AssertSqlSafe(format!(r#"UPDATE blueprints SET status = 'published', published_at = now(), updated_at = now()
                   WHERE id = $1 AND version = $2 AND workspace_id = $3
                   RETURNING {BLUEPRINT_COLUMNS}"#)),
            )
            .bind(blueprint_id)
            .bind(version)
            .bind(self.workspace_id.0)
            .fetch_one(&mut **transaction)
            .await?
            .into_domain();
            advance_generation(transaction, self.workspace_id.0, Generation::Attricat).await?;
            self.apply_published_structural_constraints(
                transaction,
                blueprint_id,
                &previous_constraints,
            )
            .await?;
            self.sync_blueprint_connector_jobs(
                transaction,
                blueprint_id,
                version,
                &blueprint.definition,
            )
            .await?;
        }
        Ok(blueprint)
    }

    async fn validate_publication_roles(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        definition: &str,
    ) -> Result<(), RepositoryError> {
        let publication = parse(definition)
            .map_err(RepositoryError::invalid_blueprint_definition)?
            .publication;
        if publication.retain_on_edit_roles.is_empty() {
            return Ok(());
        }
        let workspace_id = self.workspace_id.0;
        let known_roles: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM roles WHERE code = ANY($1) AND (is_system OR workspace_id = $2)",
        )
        .bind(&publication.retain_on_edit_roles)
        .bind(workspace_id)
        .fetch_one(&mut **transaction)
        .await?;
        if known_roles != publication.retain_on_edit_roles.len() as i64 {
            return Err(RepositoryError::InvalidBlueprintDefinition(
                "publication retain_on_edit_roles contains an unknown workspace role".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Each `duplicate.values` entry must be a valid value of its attribute, as
/// a `default_value` must.
fn validate_duplicate_values(
    compiled: &attricat_blueprint::CompiledBlueprint,
) -> Result<(), RepositoryError> {
    let Some(policy) = &compiled.duplicate else {
        return Ok(());
    };
    for (code, value) in &policy.values {
        let Some(attribute) = compiled.attributes.iter().find(|a| a.code == *code) else {
            continue;
        };
        let invalid = |reason: String| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "duplicate value for attribute '{code}' {reason}"
            ))
        };
        let native = NativeValue::parse(attribute.value_type, value.clone())
            .map_err(|_| invalid("does not match its value type".into()))?;
        if let Some(schema) = &attribute.value_schema
            && let Some(error) = validate_json_schema(schema, &native.json())
                .map_err(RepositoryError::invalid_blueprint_definition)?
                .into_iter()
                .next()
        {
            return Err(invalid(format!(
                "does not match its schema at '{}': {}",
                error.instance_path, error.message
            )));
        }
    }
    Ok(())
}

fn validate_attribute_default_value(
    attribute: &attricat_blueprint::EffectiveAttribute,
) -> Result<(), RepositoryError> {
    let Some(default_value) = &attribute.default_value else {
        return Ok(());
    };
    let native = NativeValue::parse(attribute.value_type, default_value.clone()).map_err(|_| {
        RepositoryError::InvalidBlueprintDefinition(format!(
            "default value for attribute '{}' does not match its value type",
            attribute.code
        ))
    })?;
    if let Some(schema) = &attribute.value_schema
        && let Some(error) = validate_json_schema(schema, &native.json())
            .map_err(RepositoryError::invalid_blueprint_definition)?
            .into_iter()
            .next()
    {
        return Err(RepositoryError::InvalidBlueprintDefinition(format!(
            "default value for attribute '{}' does not match its schema at '{}': {}",
            attribute.code, error.instance_path, error.message
        )));
    }
    Ok(())
}

/// Compiles a definition that is about to be saved. Stored revisions may still
/// declare the removed `rules` list; new ones may not.
async fn compile_new_definition(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    definition: &str,
) -> Result<attricat_blueprint::CompiledBlueprint, RepositoryError> {
    let compiled = compile_definition(transaction, workspace_id, definition).await?;
    if compiled.embedded_rules {
        return Err(RepositoryError::invalid_blueprint_definition(
            attricat_blueprint::BlueprintError::EmbeddedRules,
        ));
    }
    Ok(compiled)
}
