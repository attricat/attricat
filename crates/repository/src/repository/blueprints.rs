use super::generations::{Generation, advance_generation};
use super::relationship_paths::{
    LoadedBlueprints, OnceLoader, PathWalkError, walk_relationship_path,
};
use super::values::NativeValue;
use super::*;
use crate::domain_events::{
    BLUEPRINT_CREATED_V1, BLUEPRINT_PUBLISHED_V1, BLUEPRINT_REVISION_CREATED_V1,
    BlueprintRevisionV1, EventSource, EventSourceKind, NewDomainEvent,
};
use crate::extensions::ContributionView;
use crate::model::{BlueprintOwner, PublishedBlueprint, TablePathAttribute};
use crate::persistence_rows::{Db, IntoDomain};
use attricat_blueprint::{AttributeDeclaration, GeneratedValue, parse};
use attricat_cache::{CacheKey, Policy};
use attricat_domain::attribute_options::Cardinality;
use attricat_domain::states::RevisionStatus;
use attricat_validation::validate_json_schema;
use serde_json::json;
use sqlx::AssertSqlSafe;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

/// The `blueprints` columns a [`Blueprint`] row is read from.
const BLUEPRINT_COLUMNS: &str = "id, code, name, kind, version, includes, views, record_schema, status, published_at, created_at, updated_at, deleted_at, definition, definition_hash, movements, duplicate";

/// The `attributes` columns an [`Attribute`] row is read from.
pub(crate) const ATTRIBUTE_COLUMNS: &str = "id, blueprint_id, blueprint_version, code, name, value_type, value_schema, extension_type, default_value, default_from, file_policy, target_blueprint_code, target_blueprint_codes, cardinality, target_cardinality, hierarchy, tags, context_fallback, context_editable, readonly, lock_when_referenced, owned_blueprint_code, back_link, generated, balance, target_scope, picker_filter, position, created_at, updated_at, deleted_at";

/// The ID and version of a blueprint's latest published revision, by code
/// (`$1`) in a workspace (`$2`).
pub(crate) const LATEST_PUBLISHED_BY_CODE: &str = "SELECT id, version FROM blueprints WHERE code = $1 AND workspace_id = $2 AND status = 'published' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1";
/// As [`LATEST_PUBLISHED_BY_CODE`], by blueprint ID (`$1`).
const LATEST_PUBLISHED_BY_ID: &str = "SELECT id, version FROM blueprints WHERE id = $1 AND workspace_id = $2 AND status = 'published' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1";

#[derive(sqlx::FromRow)]
struct LatestBlueprint {
    version: i64,
    code: Option<String>,
    definition_hash: String,
}

impl AttricatRepository {
    pub async fn list_record_blueprints(
        &self,
        include_drafts: bool,
    ) -> Result<Vec<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(
            r#"SELECT DISTINCT ON (id)
                     id, code, name, kind, version, views, includes, record_schema, status, published_at, created_at, updated_at,
                    deleted_at, definition, definition_hash, movements, duplicate
               FROM blueprints
               WHERE kind = 'record' AND deleted_at IS NULL
                 AND ($1 OR status = 'published')
                 AND workspace_id = $2
               ORDER BY id, version DESC"#,
        )
        .bind(include_drafts)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn list_blueprints(&self) -> Result<Vec<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(
            r#"SELECT DISTINCT ON (id)
                     id, code, name, kind, version, views, includes, record_schema, status, published_at, created_at, updated_at,
                    deleted_at, definition, definition_hash, movements, duplicate
               FROM blueprints
               WHERE deleted_at IS NULL AND workspace_id = $1
               ORDER BY id, version DESC"#,
        )
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn list_blueprint_revisions(
        &self,
        blueprint_id: Uuid,
    ) -> Result<Vec<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC"#
        )))
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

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
    pub(super) async fn create_blueprint_in_transaction(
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
        super::lock_workspace_resource_code(transaction, workspace_id, &compiled.code).await?;
        if !super::workspace_resource_code_matches(transaction, workspace_id, &compiled.code)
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

    async fn create_blueprint_revision_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        input: CreateBlueprint,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        // Serialize revisions of one blueprint on its first revision, which
        // never changes. Locking the latest instead would let a waiter resume
        // on a revision that is no longer the latest and reuse its successor's
        // version, so the latest is read afterwards in its own statement.
        sqlx::query(
            "SELECT 1 FROM blueprints WHERE id = $1 AND workspace_id = $2 ORDER BY version LIMIT 1 FOR UPDATE",
        )
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .execute(&mut **transaction)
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

    pub async fn get_current_blueprint(
        &self,
        blueprint_id: Uuid,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        if let Some(latest) = self
            .latest_published_revision(LatestBy::Id(blueprint_id))
            .await?
        {
            return match latest {
                Some((id, version)) => self.get_blueprint_revision(id, version).await,
                None => Ok(None),
            };
        }
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND workspace_id = $2 AND status = 'published' AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();

        self.with_attributes(blueprint).await
    }

    /// The code of a blueprint revision and the `(extension id, contribution
    /// id)` pairs its `view` lists under `extensions`, in order, or `None`
    /// when the revision does not exist.
    pub async fn blueprint_view_extensions(
        &self,
        blueprint_id: Uuid,
        version: i64,
        view: ContributionView,
    ) -> Result<Option<(String, Vec<(String, String)>)>, RepositoryError> {
        Ok(self
            .get_blueprint_revision(blueprint_id, version)
            .await?
            .map(|revision| {
                let entries = view_extensions(&revision.blueprint.views, view)
                    .iter()
                    .filter_map(|entry| {
                        attricat_blueprint::view_extension_key(entry)
                            .map(|(extension, id)| (extension.to_owned(), id.to_owned()))
                    })
                    .collect();
                (revision.blueprint.code, entries)
            }))
    }

    pub async fn get_blueprint_revision(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        if let Some(revision) = self
            .cached_decorated_revision(&self.revision_key(blueprint_id, version))
            .await?
        {
            return Ok(Some(revision));
        }
        let blueprint = self.blueprint_revision_row(blueprint_id, version).await?;
        self.with_attributes(blueprint).await
    }

    pub async fn get_blueprint_by_code(
        &self,
        code: &str,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        if let Some(latest) = self.latest_published_revision(LatestBy::Code(code)).await? {
            return match latest {
                Some((id, version)) => self.get_blueprint_revision(id, version).await,
                None => Ok(None),
            };
        }
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND status = 'published' AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(code)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();

        self.with_attributes(blueprint).await
    }

    pub async fn get_blueprint_by_code_including_drafts(
        &self,
        code: &str,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(code)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();
        self.with_attributes(blueprint).await
    }

    pub async fn get_blueprint_by_code_and_version(
        &self,
        code: &str,
        version: i64,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        if let Some(family) = self.revision_family(code, version).await? {
            if let Some(revision) = self
                .cached_decorated_revision(&self.revision_key(family, version))
                .await?
            {
                return Ok(Some(revision));
            }
            let blueprint = self.blueprint_revision_row(family, version).await?;
            return self.with_attributes(blueprint).await;
        }
        // A family not found may be cached from before it was created.
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL"#
        )))
        .bind(code)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();

        self.with_attributes(blueprint).await
    }

    pub async fn get_published_blueprint_by_code_and_version(
        &self,
        code: &str,
        version: i64,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        if let Some(family) = self.revision_family(code, version).await? {
            // Only published revisions are cached.
            if let Some(revision) = self
                .cached_decorated_revision(&self.revision_key(family, version))
                .await?
            {
                return Ok(Some(revision));
            }
            let blueprint = self
                .blueprint_revision_row(family, version)
                .await?
                .filter(|blueprint| blueprint.status == RevisionStatus::Published);
            return self.with_attributes(blueprint).await;
        }
        // A family not found may be cached from before it was created.
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(
            AssertSqlSafe(format!(r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND version = $2 AND status = 'published' AND workspace_id = $3 AND deleted_at IS NULL"#)),
        )
        .bind(code)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();
        self.with_attributes(blueprint).await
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

    pub(super) async fn publish_blueprint_in_transaction(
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

    pub async fn list_attributes(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<Vec<Attribute>, RepositoryError> {
        if let Some(revision) = self
            .cached_revision(&self.revision_key(blueprint_id, blueprint_version))
            .await
        {
            return Ok(revision.1.clone());
        }
        Ok(sqlx::query_as::<_, Db<Attribute>>(AssertSqlSafe(format!(
            r#"SELECT {ATTRIBUTE_COLUMNS}
               FROM attributes
               WHERE blueprint_id = $1 AND blueprint_version = $2 AND workspace_id = $3 AND deleted_at IS NULL
               ORDER BY position"#
        )))
        .bind(blueprint_id)
        .bind(blueprint_version)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    /// The latest published revision of blueprint `code` with its attributes,
    /// as a relationship path reaching it sees it. It skips the read-time
    /// decoration, whose table paths would follow paths of their own, but
    /// fills the revision cache that decorated reads share.
    pub(super) async fn latest_published_path_blueprint(
        &self,
        code: &str,
    ) -> Result<Option<super::relationship_paths::PathBlueprint>, RepositoryError> {
        let latest = match self.latest_published_revision(LatestBy::Code(code)).await? {
            Some(latest) => latest,
            None => self.query_latest_published(LatestBy::Code(code)).await?,
        };
        let Some((id, version)) = latest else {
            return Ok(None);
        };
        let (name, attributes) = match self.cached_revision(&self.revision_key(id, version)).await {
            Some(revision) => (revision.0.name.clone(), revision.1.clone()),
            None => match self.blueprint_revision_row(id, version).await? {
                Some(blueprint) => (
                    blueprint.name.clone(),
                    self.revision_attributes(&blueprint).await?,
                ),
                None => return Ok(None),
            },
        };
        Ok(Some(super::relationship_paths::PathBlueprint {
            id,
            code: code.to_owned(),
            name: Some(name),
            attributes: attributes.into(),
        }))
    }

    /// Table paths of a revision. A published revision's paths only follow
    /// other published revisions, so they are cached for the request's
    /// catalog generation, which publication advances. Drafts and reads
    /// without generations resolve them every time.
    async fn table_path_attributes(
        &self,
        blueprint: &Blueprint,
        attributes: &[Attribute],
    ) -> Result<Vec<TablePathAttribute>, RepositoryError> {
        let generations = self
            .generations()
            .filter(|_| blueprint.status == RevisionStatus::Published);
        let Some(generations) = generations else {
            return self
                .resolve_table_path_attributes(blueprint, attributes)
                .await;
        };
        let key = CacheKey::new(
            "blueprint_table_paths",
            &[
                &self.workspace_id.0,
                &blueprint.id,
                &blueprint.version,
                &generations.attricat_generation,
            ],
        );
        let paths = self
            .cache
            .fetch(key, &[], Policy::Generation, || {
                self.resolve_table_path_attributes(blueprint, attributes)
            })
            .await?;
        Ok((*paths).clone())
    }

    /// The published blueprint whose `owned_records` attribute owns the
    /// records of `blueprint`. It follows other blueprints' publications,
    /// so a published revision's owner is cached for the request's catalog
    /// generation.
    async fn blueprint_owner(
        &self,
        blueprint: &Blueprint,
    ) -> Result<Option<BlueprintOwner>, RepositoryError> {
        if blueprint.kind != attricat_blueprint::BlueprintKind::Record.as_str() {
            return Ok(None);
        }
        let Some(generations) = self.generations() else {
            return self.resolve_blueprint_owner(&blueprint.code).await;
        };
        let key = CacheKey::new(
            "blueprint_owner",
            &[
                &self.workspace_id.0,
                &blueprint.code,
                &generations.attricat_generation,
            ],
        );
        let owner = self
            .cache
            .fetch(key, &[], Policy::Generation, || {
                self.resolve_blueprint_owner(&blueprint.code)
            })
            .await?;
        Ok((*owner).clone())
    }

    async fn resolve_blueprint_owner(
        &self,
        code: &str,
    ) -> Result<Option<BlueprintOwner>, RepositoryError> {
        // Publication lets one blueprint own another's records at most; the
        // first by code keeps the answer stable should that ever not hold.
        let owner: Option<(String, String, String)> = sqlx::query_as(
            r#"SELECT latest.code, a.code, a.back_link FROM (
                   SELECT DISTINCT ON (id) id, version, code FROM blueprints
                   WHERE workspace_id = $1 AND kind = $3 AND status = $4 AND deleted_at IS NULL
                   ORDER BY id, version DESC) latest
               JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
                AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
               WHERE a.owned_blueprint_code = $2 AND a.back_link IS NOT NULL
                 AND latest.code <> $2
               ORDER BY latest.code, a.code
               LIMIT 1"#,
        )
        .bind(self.workspace_id.0)
        .bind(code)
        .bind(attricat_blueprint::BlueprintKind::Record.as_str())
        .bind(RevisionStatus::Published.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(
            owner.map(|(blueprint, attribute, back_link)| BlueprintOwner {
                blueprint,
                attribute,
                back_link,
            }),
        )
    }

    async fn resolve_table_path_attributes(
        &self,
        blueprint: &Blueprint,
        attributes: &[Attribute],
    ) -> Result<Vec<TablePathAttribute>, RepositoryError> {
        let Some(columns) = blueprint
            .views
            .get("table")
            .and_then(|table| table.get("columns"))
            .and_then(Value::as_array)
        else {
            return Ok(Vec::new());
        };
        let mut resolved = Vec::new();
        // Columns through the same relationships share their targets' loads.
        let mut loaded = LoadedBlueprints::new();
        for path in columns
            .iter()
            .filter_map(|column| column.get("field").and_then(Value::as_str))
        {
            let parts: Vec<_> = path.split('.').collect();
            let Some(first) = attributes
                .iter()
                .find(|attribute| attribute.code == parts[0])
            else {
                continue;
            };
            if parts.len() == 1 {
                // A relationship column shows its linked records' labels and
                // does not sort.
                resolved.push(TablePathAttribute {
                    code: path.to_owned(),
                    value_type: first.value_type,
                    sortable: !matches!(
                        first.value_type,
                        ValueType::File | ValueType::Json | ValueType::Relationship
                    ),
                    declared_on: None,
                    name: None,
                    blueprint_name: None,
                });
                continue;
            }
            // A path that no longer resolves, such as one whose targets now
            // disagree on a segment, is left out rather than failing reads.
            let path_attribute = match walk_relationship_path(
                path,
                &parts,
                (&blueprint.code, attributes),
                OnceLoader {
                    inner: self,
                    loaded: &mut loaded,
                },
            )
            .await
            {
                Ok(path_attribute) => path_attribute,
                Err(PathWalkError::Path { .. }) => continue,
                Err(PathWalkError::Repository(error)) => return Err(error),
            };
            let value_type = path_attribute.leaf.value_type;
            if !matches!(value_type, ValueType::Relationship | ValueType::File) {
                // The blueprint that declares the leaf, when only one does;
                // a path into several would be misnamed by any one of them.
                let targets = path_attribute.hops.targets();
                let declaring = path_attribute
                    .partially_declared_on
                    .as_ref()
                    .map_or(targets.len(), Vec::len);
                let blueprint_name = (declaring == 1)
                    .then(|| {
                        targets
                            .iter()
                            .find(|target| target.id == path_attribute.leaf.blueprint_id)
                            .and_then(|target| target.name.clone())
                    })
                    .flatten();
                resolved.push(TablePathAttribute {
                    code: path.to_owned(),
                    value_type,
                    sortable: path_attribute.hops.single_valued && value_type != ValueType::Json,
                    declared_on: path_attribute.partially_declared_on,
                    name: path_attribute.leaf.name.clone(),
                    blueprint_name,
                });
            }
        }
        Ok(resolved)
    }

    /// The cache key of a published revision's row and attributes, by ID.
    fn revision_key(&self, blueprint_id: Uuid, version: i64) -> CacheKey {
        CacheKey::new(
            "blueprint_revision",
            &[&self.workspace_id.0, &blueprint_id, &version],
        )
    }

    /// The family of revision `version` of blueprint `code`, to find its
    /// cached revision by ID. A code names one family until a catalog reset
    /// deletes it and a new family takes the code; the reset advances the
    /// catalog generation, so the lookup is cached at this request's
    /// generation, and read from the table without one.
    async fn revision_family(
        &self,
        code: &str,
        version: i64,
    ) -> Result<Option<Uuid>, RepositoryError> {
        let query = || async {
            Ok::<_, RepositoryError>(
                sqlx::query_scalar(
                    "SELECT id FROM blueprints WHERE workspace_id = $1 AND code = $2 AND version = $3 AND deleted_at IS NULL",
                )
                .bind(self.workspace_id.0)
                .bind(code)
                .bind(version)
                .fetch_optional(&self.pool)
                .await?,
            )
        };
        let Some(generations) = self.generations() else {
            return query().await;
        };
        let key = CacheKey::new(
            "blueprint_revision_family",
            &[
                &self.workspace_id.0,
                &code,
                &version,
                &generations.attricat_generation,
            ],
        );
        Ok(*self
            .cache
            .fetch(key, &[], Policy::Generation, query)
            .await?)
    }

    /// A published revision previously cached by a committed read. A
    /// transaction may consult this, but never fills it: it could see a
    /// publication of its own that is later rolled back.
    pub(super) async fn cached_published_revision(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Option<Arc<CachedRevision>> {
        self.cached_revision(&self.revision_key(blueprint_id, version))
            .await
    }

    /// The latest published revision of a family at this request's catalog
    /// generation (publication advances it), or `None` without generations.
    async fn latest_published_revision(
        &self,
        by: LatestBy<'_>,
    ) -> Result<Option<Option<(Uuid, i64)>>, RepositoryError> {
        let Some(generations) = self.generations() else {
            return Ok(None);
        };
        let workspace_id = self.workspace_id.0;
        let key = match by {
            LatestBy::Id(id) => CacheKey::new(
                "blueprint_latest_id",
                &[&workspace_id, &id, &generations.attricat_generation],
            ),
            LatestBy::Code(code) => CacheKey::new(
                "blueprint_latest_code",
                &[&workspace_id, &code, &generations.attricat_generation],
            ),
        };
        let latest = self
            .cache
            .fetch(key, &[], Policy::Generation, || async {
                self.query_latest_published(by).await
            })
            .await?;
        Ok(Some(*latest))
    }

    /// The latest published revision of a family, read from the database.
    async fn query_latest_published(
        &self,
        by: LatestBy<'_>,
    ) -> Result<Option<(Uuid, i64)>, RepositoryError> {
        Ok(match by {
            LatestBy::Id(id) => sqlx::query_as(LATEST_PUBLISHED_BY_ID).bind(id),
            LatestBy::Code(code) => sqlx::query_as(LATEST_PUBLISHED_BY_CODE).bind(code),
        }
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// A revision's `blueprints` row, without its attributes.
    async fn blueprint_revision_row(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<Option<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL"#
        )))
        .bind(blueprint_id)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain())
    }

    /// A cached published revision, by ID or by code.
    async fn cached_revision(&self, key: &CacheKey) -> Option<Arc<CachedRevision>> {
        self.cache.get::<CachedRevision>(key).await
    }

    /// A cached published revision, decorated for the reader; `None` on a
    /// cache miss.
    async fn cached_decorated_revision(
        &self,
        key: &CacheKey,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        let Some(revision) = self.cached_revision(key).await else {
            return Ok(None);
        };
        let (blueprint, attributes) = revision.as_ref().clone();
        self.decorate_revision(blueprint, attributes)
            .await
            .map(Some)
    }

    /// The revision's attributes with their descriptions. Published revisions
    /// and the mixin revisions they pin never change, so their row and
    /// described attributes are cached; drafts are always read from the table.
    async fn revision_attributes(
        &self,
        blueprint: &Blueprint,
    ) -> Result<Vec<Attribute>, RepositoryError> {
        if blueprint.status != RevisionStatus::Published {
            let attributes = self
                .list_attributes(blueprint.id, blueprint.version)
                .await?;
            return self.describe(&blueprint.definition, attributes).await;
        }
        let key = self.revision_key(blueprint.id, blueprint.version);
        if let Some(revision) = self.cached_revision(&key).await {
            return Ok(revision.1.clone());
        }
        let attributes = self
            .describe(
                &blueprint.definition,
                self.list_attributes(blueprint.id, blueprint.version)
                    .await?,
            )
            .await?;
        let revision = Arc::new((blueprint.clone(), attributes.clone()));
        self.cache
            .insert(key, revision, &[], Policy::Immutable)
            .await;

        Ok(attributes)
    }

    async fn with_attributes(
        &self,
        blueprint: Option<Blueprint>,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        match blueprint {
            Some(blueprint) => {
                let attributes = self.revision_attributes(&blueprint).await?;
                self.decorate_revision(blueprint, attributes)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    }

    /// Fills attribute descriptions from the definition, including those an
    /// attribute selected from a mixin takes from the mixin.
    async fn describe(
        &self,
        definition: &str,
        mut attributes: Vec<Attribute>,
    ) -> Result<Vec<Attribute>, RepositoryError> {
        let selected = selected_descriptions(&self.pool, self.workspace_id.0, definition).await?;
        describe_attributes(definition, &mut attributes, &selected);
        Ok(attributes)
    }

    /// Adds read-time state to a revision of described attributes: extension
    /// type availability and table paths, which follow other blueprints and
    /// enabled extensions.
    async fn decorate_revision(
        &self,
        blueprint: Blueprint,
        mut attributes: Vec<Attribute>,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        // Availability is presentation-only metadata. The pinned
        // declaration remains in the revision even when its provider
        // is disabled, so ordinary blueprint/record reads cannot fail
        // and clients can choose the host-owned read-only fallback.
        if attributes
            .iter()
            .any(|attribute| attribute.extension_type.is_some())
        {
            let available_types = self.enabled_extension_attribute_types().await?;
            for attribute in &mut attributes {
                if let Some(metadata) = attribute.extension_type.as_mut()
                    && let Some(object) = metadata.as_object_mut()
                {
                    let field =
                        |name: &str| object.get(name).and_then(Value::as_str).map(str::to_owned);
                    let available = field("provider")
                        .zip(field("type"))
                        .zip(field("version"))
                        .zip(field("primitive"))
                        .is_some_and(|(((provider, type_id), version), primitive)| {
                            available_types.contains(&(provider, type_id, version, primitive))
                        });
                    object.insert("available".to_owned(), Value::Bool(available));
                }
            }
        }
        let table_path_attributes = self.table_path_attributes(&blueprint, &attributes).await?;
        let owner = self.blueprint_owner(&blueprint).await?;
        Ok(BlueprintWithAttributes {
            blueprint,
            attributes,
            table_path_attributes,
            owner,
        })
    }
}

#[derive(Clone, Copy)]
enum LatestBy<'a> {
    Id(Uuid),
    Code(&'a str),
}

/// A published revision's row and attributes.
pub(super) type CachedRevision = (Blueprint, Vec<Attribute>);

impl AttricatRepository {
    /// `(provider, type, version, primitive)` of every attribute type declared
    /// by an enabled extension, each manifest decoded once.
    pub(super) async fn enabled_extension_attribute_types(
        &self,
    ) -> Result<HashSet<(String, String, String, String)>, RepositoryError> {
        let enabled = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT i.extension_id, i.installed_release_id FROM extension_installations i JOIN workspaces w ON w.id = i.workspace_id WHERE i.workspace_id = $1 AND i.state = 'enabled' AND w.extensions_enabled",
        )
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        let mut types = HashSet::new();
        for (extension_id, release_id) in enabled {
            // An undecodable manifest declares no available type.
            let Ok(manifest) = self.cached_release_manifest(release_id).await else {
                continue;
            };
            types.extend(manifest.attribute_types.iter().map(|declaration| {
                (
                    extension_id.clone(),
                    declaration.id.clone(),
                    declaration.version.clone(),
                    declaration.primitive.clone(),
                )
            }));
        }
        Ok(types)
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

pub(super) fn blueprint_event(
    repository: &AttricatRepository,
    event_type: &str,
    blueprint: &Blueprint,
) -> NewDomainEvent {
    NewDomainEvent {
        event_type: event_type.to_owned(),
        aggregate_kind: "blueprint".to_owned(),
        aggregate_id: blueprint.id,
        correlation_id: repository
            .audit_context
            .as_ref()
            .map(|audit| audit.correlation_id)
            .unwrap_or_else(Uuid::new_v4),
        causation_id: None,
        source: EventSource {
            kind: EventSourceKind::Api,
            name: "attricat_api".to_owned(),
        },
        metadata: json!({}),
        payload: serde_json::to_value(BlueprintRevisionV1 {
            blueprint_id: blueprint.id,
            code: blueprint.code.clone(),
            kind: blueprint.kind.clone(),
            version: blueprint.version,
        })
        .expect("blueprint event payload is serializable"),
    }
}

/// The descriptions of the attributes a definition selects from its mixins,
/// by selected code, read from the exact included mixin revisions.
async fn selected_descriptions<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    workspace_id: Uuid,
    definition: &str,
) -> Result<HashMap<String, String>, RepositoryError> {
    let Ok(definition) = parse(definition) else {
        return Ok(HashMap::new());
    };
    let selections: Vec<(&str, &str, &str)> = definition
        .attributes
        .iter()
        .filter_map(|attribute| match attribute {
            AttributeDeclaration::Selection {
                code,
                include_alias,
                attribute_code,
                ..
            } => Some((
                code.as_str(),
                include_alias.as_str(),
                attribute_code.as_str(),
            )),
            _ => None,
        })
        .collect();
    if selections.is_empty() {
        return Ok(HashMap::new());
    }
    let (codes, versions): (Vec<&str>, Vec<i64>) = definition
        .includes
        .iter()
        .map(|include| (include.code.as_str(), include.version))
        .unzip();
    let mixins: Vec<(String, i64, String)> = sqlx::query_as(
        r#"SELECT b.code, b.version, b.definition FROM blueprints b
           JOIN UNNEST($2::text[], $3::bigint[]) AS include(code, version)
             ON include.code = b.code AND include.version = b.version
           WHERE b.workspace_id = $1 AND b.deleted_at IS NULL"#,
    )
    .bind(workspace_id)
    .bind(codes)
    .bind(versions)
    .fetch_all(executor)
    .await?;
    let mixin_descriptions: HashMap<(String, i64), HashMap<String, String>> = mixins
        .into_iter()
        .filter_map(|(code, version, source)| {
            let mixin = parse(&source).ok()?;
            let descriptions = mixin
                .attributes
                .into_iter()
                .filter_map(|attribute| match attribute {
                    AttributeDeclaration::Local(attribute) => {
                        let code = attribute.code;
                        attribute.description.map(|description| (code, description))
                    }
                    _ => None,
                })
                .collect();
            Some(((code, version), descriptions))
        })
        .collect();
    Ok(selections
        .into_iter()
        .filter_map(|(code, alias, attribute_code)| {
            let include = definition
                .includes
                .iter()
                .find(|include| include.alias == alias)?;
            let description = mixin_descriptions
                .get(&(include.code.clone(), include.version))?
                .get(attribute_code)?;
            Some((code.to_owned(), description.clone()))
        })
        .collect())
}

/// Fills in attribute descriptions from the revision's definition, where they
/// live, and for attributes selected from a mixin from that mixin's revision
/// (`selected`); a stored definition always parses.
fn describe_attributes(
    definition: &str,
    attributes: &mut [Attribute],
    selected: &HashMap<String, String>,
) {
    let Ok(definition) = parse(definition) else {
        return;
    };
    let descriptions: HashMap<&str, &str> = definition
        .attributes
        .iter()
        .filter_map(|attribute| match attribute {
            AttributeDeclaration::Local(attribute) => attribute
                .description
                .as_deref()
                .map(|description| (attribute.code.as_str(), description)),
            _ => None,
        })
        .collect();
    for attribute in attributes {
        attribute.description = descriptions
            .get(attribute.code.as_str())
            .map(|description| (*description).to_owned())
            .or_else(|| selected.get(&attribute.code).cloned());
    }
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

/// The entries a stored revision's `view` lists under `extensions`. Stored
/// views were validated when the revision was saved; anything else lists none.
pub(crate) fn view_extensions(views: &serde_json::Value, view: ContributionView) -> Vec<String> {
    views
        .get(view.as_str())
        .and_then(|definition| definition.get("extensions"))
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
