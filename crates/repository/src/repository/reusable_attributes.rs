use super::*;
use crate::persistence_rows::{Db, IntoDomain};
use attricat_blueprint::FilePolicySettings;
use attricat_domain::attribute_options::{Cardinality, ContextEditable, ContextFallback};
use attricat_domain::states::RevisionStatus;
use attricat_validation::{CODE_PATTERN, is_valid_code};
use schemars::JsonSchema;
use serde::Deserialize;
use sqlx::{Postgres, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

fn default_context_fallback() -> String {
    ContextFallback::Default.as_str().to_owned()
}

fn default_context_editable() -> String {
    ContextEditable::All.as_str().to_owned()
}

/// Every value type except `json`.
const REUSABLE_ATTRIBUTE_VALUE_TYPES: &[ValueType] = &[
    ValueType::String,
    ValueType::Number,
    ValueType::Integer,
    ValueType::Boolean,
    ValueType::Date,
    ValueType::Datetime,
    ValueType::Time,
    ValueType::Relationship,
    ValueType::File,
];

fn reusable_attribute_value_type_codes() -> Vec<&'static str> {
    REUSABLE_ATTRIBUTE_VALUE_TYPES
        .iter()
        .map(|value_type| value_type.as_str())
        .collect()
}

/// A workspace attribute that record blueprints can attach by reference.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Attricat reusable attribute definition")]
struct ReusableAttributeDefinition {
    /// Attribute identifier, using ASCII letters, numbers, hyphens, and underscores.
    #[schemars(regex(pattern = CODE_PATTERN))]
    code: String,
    /// Human-readable attribute name. `{{…}}` references resolve from the
    /// workspace lexicon.
    #[schemars(length(min = 1))]
    name: String,
    /// Stored value type.
    #[schemars(extend("enum" = reusable_attribute_value_type_codes()))]
    value_type: String,
    /// JSON Schema (Draft 2020-12) for scalar values, written as a YAML mapping.
    #[serde(default)]
    value_schema: Option<serde_json::Value>,
    /// Value stored in the default context when a record is created.
    /// Not supported for relationships and files.
    #[serde(default)]
    default_value: Option<serde_json::Value>,
    /// File upload settings, with the file keys of a blueprint attribute.
    #[serde(default)]
    #[schemars(extend("x-attricat-value-types" = ["file"]))]
    file_policy: Option<FilePolicySettings>,
    /// `file_policy` with its defaults, as stored and read by uploads;
    /// set by [`parse_definition`] for files.
    #[serde(skip)]
    #[schemars(skip)]
    stored_file_policy: Option<serde_json::Value>,
    /// Blueprint that relationship targets must use.
    #[serde(default)]
    #[schemars(extend(
        "x-attricat-reference" = "blueprint",
        "x-attricat-value-types" = ["relationship"]
    ))]
    target_blueprint_code: Option<String>,
    /// How many targets one source may link to.
    #[serde(default)]
    #[schemars(extend(
        "x-attricat-suggestions" = Cardinality::codes(),
        "x-attricat-value-types" = ["relationship", "file"]
    ))]
    cardinality: Option<String>,
    /// How many sources may link to one target.
    #[serde(default)]
    #[schemars(extend(
        "x-attricat-suggestions" = Cardinality::codes(),
        "x-attricat-value-types" = ["relationship"]
    ))]
    target_cardinality: Option<String>,
    /// Free-form metadata. `hidden`, `hidden:form`, `hidden:detail`,
    /// `hidden:explorer`, and `hidden:metadata` hide the attribute from default UI;
    /// `search:fuzzy` makes search also match text values similar to a term.
    #[serde(default)]
    #[schemars(extend("x-attricat-suggestions" = [
        "hidden",
        "hidden:form",
        "hidden:detail",
        "hidden:explorer",
        "hidden:metadata",
        "search:fuzzy"
    ]))]
    tags: Vec<String>,
    /// Missing values in a non-default context: `default` inherits from the
    /// nearest ancestor context; `none` leaves the attribute absent.
    #[serde(default = "default_context_fallback")]
    #[schemars(extend("enum" = ContextFallback::codes()))]
    context_fallback: String,
    /// Contexts that accept writes: `all`, or only the `default` context.
    #[serde(default = "default_context_editable")]
    #[schemars(extend("enum" = ContextEditable::codes()))]
    context_editable: String,
    /// Preview-only in the Attricat web app. API writes remain allowed.
    #[serde(default)]
    readonly: bool,
    /// Include values in search.
    #[serde(default)]
    searchable: bool,
    /// Offer the attribute as an Explorer filter. Takes effect together with
    /// `searchable`, which lets search filters name the attribute.
    #[serde(default)]
    facetable: bool,
}

fn parse_definition(
    input: &CreateReusableAttribute,
) -> Result<ReusableAttributeDefinition, RepositoryError> {
    let mut definition = attricat_yaml::from_str::<ReusableAttributeDefinition>(&input.definition)
        .map_err(|error| RepositoryError::InvalidReusableAttributeDefinition(error.to_string()))?;
    if !is_valid_code(&definition.code) {
        return Err(RepositoryError::InvalidReusableAttributeCode);
    }
    let invalid =
        |message: String| Err(RepositoryError::InvalidReusableAttributeDefinition(message));
    let code = &definition.code;
    if definition.name.trim().is_empty() {
        return invalid("name must not be empty".to_owned());
    }
    let Some(value_type) = ValueType::parse(&definition.value_type)
        .filter(|value_type| REUSABLE_ATTRIBUTE_VALUE_TYPES.contains(value_type))
    else {
        return invalid(format!(
            "attribute '{code}' has unsupported value type '{}'",
            definition.value_type
        ));
    };
    if value_type == ValueType::File {
        // Uploads read the stored policy, so it is complete and valid.
        let policy = definition
            .file_policy
            .clone()
            .unwrap_or_default()
            .into_policy();
        let Some(policy) = policy else {
            return invalid(format!("attribute '{code}' has an invalid file_policy"));
        };
        definition.stored_file_policy =
            Some(serde_json::to_value(policy).expect("file policy serializes"));
    } else if definition.file_policy.is_some() {
        return invalid(format!(
            "attribute '{code}' can only define a file_policy for files"
        ));
    }
    if definition.default_value.is_some()
        && matches!(value_type, ValueType::Relationship | ValueType::File)
    {
        return invalid(format!(
            "attribute '{code}' can only define a default value for scalar values"
        ));
    }
    if ContextFallback::parse(&definition.context_fallback).is_none() {
        return invalid(format!(
            "attribute '{code}' has invalid context_fallback '{}'",
            definition.context_fallback
        ));
    }
    if ContextEditable::parse(&definition.context_editable).is_none() {
        return invalid(format!(
            "attribute '{code}' has invalid context_editable '{}'",
            definition.context_editable
        ));
    }
    attricat_lexicon::parse(&definition.name).map_err(|error| {
        RepositoryError::InvalidReusableAttributeDefinition(format!(
            "name has an invalid lexicon reference: {error}"
        ))
    })?;
    if let Some(schema) = definition.value_schema.clone() {
        attricat_validation::validate_json_schema_definition(&schema)
            .map_err(RepositoryError::InvalidReusableAttributeDefinition)?;
        for text in attricat_blueprint::option_label_texts("attribute", &schema) {
            attricat_lexicon::parse(text.text).map_err(|error| {
                RepositoryError::InvalidReusableAttributeDefinition(format!(
                    "{} has an invalid lexicon reference: {error}",
                    text.location
                ))
            })?;
        }
        if let Some(default) = definition.default_value.clone() {
            attricat_validation::status::validate_status_transition(
                &schema,
                &Value::Null,
                &default,
            )
            .map_err(RepositoryError::InvalidReusableAttributeDefinition)?;
        }
        if schema
            .get(attricat_validation::principal::PRINCIPAL_KEY)
            .is_some()
            && (value_type != ValueType::String || definition.default_value.is_some())
        {
            return Err(RepositoryError::InvalidReusableAttributeDefinition(
                "user or team assignment requires a string attribute without a default_value"
                    .into(),
            ));
        }
        if schema
            .get(attricat_validation::status::STATUS_KEY)
            .is_some()
            && value_type != ValueType::String
        {
            return Err(RepositoryError::InvalidReusableAttributeDefinition(
                "status is only supported on string attributes".into(),
            ));
        }
    }
    Ok(definition)
}

fn validate_group_name(name: &str) -> Result<(), RepositoryError> {
    if name.trim().is_empty() {
        return Err(RepositoryError::InvalidReusableAttributeDefinition(
            "reusable attribute group name is required".to_owned(),
        ));
    }
    Ok(())
}

/// Splits a group member's `namespace:code`.
fn split_member_code(qualified_code: &str) -> Result<(&str, &str), RepositoryError> {
    qualified_code
        .split_once(':')
        .filter(|(namespace, code)| is_valid_code(namespace) && is_valid_code(code))
        .ok_or(RepositoryError::InvalidReusableAttributeCode)
}

impl AttricatRepository {
    pub async fn create_reusable_attribute(
        &self,
        input: CreateReusableAttribute,
    ) -> Result<ReusableAttribute, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let revision_id = self
            .create_reusable_attribute_in_transaction(&mut transaction, &input)
            .await?;
        transaction.commit().await?;
        self.reusable_attribute_revision(revision_id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute revision"))
    }

    pub async fn create_reusable_attribute_revision(
        &self,
        definition_id: Uuid,
        input: CreateReusableAttribute,
    ) -> Result<ReusableAttribute, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let revision_id = self
            .create_reusable_attribute_revision_in_transaction(
                &mut transaction,
                definition_id,
                &input,
            )
            .await?;
        transaction.commit().await?;
        self.reusable_attribute_revision(revision_id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute revision"))
    }

    /// Runs every check that creating the reusable attribute, or its next
    /// revision when `definition_id` is given, would run, then rolls back so
    /// nothing is stored.
    pub async fn validate_reusable_attribute(
        &self,
        definition_id: Option<Uuid>,
        input: CreateReusableAttribute,
    ) -> Result<ReusableAttribute, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let revision_id = match definition_id {
            Some(definition_id) => {
                self.create_reusable_attribute_revision_in_transaction(
                    &mut transaction,
                    definition_id,
                    &input,
                )
                .await
            }
            None => {
                self.create_reusable_attribute_in_transaction(&mut transaction, &input)
                    .await
            }
        };
        let result = match revision_id {
            Ok(revision_id) => self
                .reusable_attribute_revision_in_transaction(&mut transaction, revision_id)
                .await?
                .ok_or(RepositoryError::NotFound("reusable attribute revision")),
            Err(error) => Err(error),
        };
        transaction.rollback().await?;
        result
    }

    async fn create_reusable_attribute_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        input: &CreateReusableAttribute,
    ) -> Result<Uuid, RepositoryError> {
        let definition = parse_definition(input)?;
        let definition_id = Uuid::new_v4();
        let revision_id = Uuid::new_v4();
        let ws = self.workspace_id();
        let namespace: String =
            sqlx::query_scalar("SELECT slug FROM workspaces WHERE id = $1 AND deleted_at IS NULL")
                .bind(ws)
                .fetch_one(&mut **transaction)
                .await?;
        sqlx::query("INSERT INTO reusable_attribute_definitions (id, workspace_id, namespace, code, name) VALUES ($1, $2, $3, $4, $5)")
            .bind(definition_id).bind(ws).bind(&namespace).bind(&definition.code).bind(&definition.name)
            .execute(&mut **transaction).await
            .map_err(|error| match error {
                sqlx::Error::Database(database) if database.is_unique_violation() => {
                    RepositoryError::CodeTaken(super::CodedResource::ReusableAttribute)
                }
                error => error.into(),
            })?;
        self.insert_reusable_revision(
            transaction,
            revision_id,
            definition_id,
            1,
            input,
            definition,
        )
        .await?;
        Ok(revision_id)
    }

    async fn create_reusable_attribute_revision_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        definition_id: Uuid,
        input: &CreateReusableAttribute,
    ) -> Result<Uuid, RepositoryError> {
        let definition = parse_definition(input)?;
        let ws = self.workspace_id();
        let existing: Option<(String, String)> = sqlx::query_as("SELECT namespace, code FROM reusable_attribute_definitions WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL FOR UPDATE")
            .bind(definition_id).bind(ws).fetch_optional(&mut **transaction).await?;
        let Some((_namespace, code)) = existing else {
            return Err(RepositoryError::NotFound("reusable attribute"));
        };
        if code != definition.code {
            return Err(RepositoryError::InvalidReusableAttributeDefinition(
                "code is immutable".to_owned(),
            ));
        }
        let version: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) + 1 FROM reusable_attribute_revisions WHERE definition_id = $1 AND workspace_id = $2")
            .bind(definition_id).bind(ws).fetch_one(&mut **transaction).await?;
        let revision_id = Uuid::new_v4();
        self.insert_reusable_revision(
            transaction,
            revision_id,
            definition_id,
            version,
            input,
            definition,
        )
        .await?;
        Ok(revision_id)
    }

    async fn insert_reusable_revision(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        revision_id: Uuid,
        definition_id: Uuid,
        version: i64,
        input: &CreateReusableAttribute,
        definition: ReusableAttributeDefinition,
    ) -> Result<(), RepositoryError> {
        sqlx::query(r#"INSERT INTO reusable_attribute_revisions (id, workspace_id, definition_id, version, value_type, value_schema, default_value, file_policy, target_blueprint_code, cardinality, target_cardinality, tags, context_fallback, context_editable, readonly, searchable, facetable, status, definition)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,'draft',$18)"#)
            .bind(revision_id).bind(self.workspace_id()).bind(definition_id).bind(version)
            .bind(definition.value_type).bind(definition.value_schema).bind(definition.default_value).bind(definition.stored_file_policy)
            .bind(definition.target_blueprint_code).bind(definition.cardinality).bind(definition.target_cardinality)
            .bind(serde_json::json!(definition.tags)).bind(definition.context_fallback).bind(definition.context_editable).bind(definition.readonly)
            .bind(definition.searchable).bind(definition.facetable).bind(&input.definition).execute(&mut **transaction).await?;
        Ok(())
    }

    pub async fn publish_reusable_attribute_revision(
        &self,
        revision_id: Uuid,
    ) -> Result<ReusableAttribute, RepositoryError> {
        let result = sqlx::query("UPDATE reusable_attribute_revisions SET status = 'published', published_at = COALESCE(published_at, now()), updated_at = now() WHERE id = $1 AND workspace_id = $2 AND status = 'draft'")
            .bind(revision_id).bind(self.workspace_id()).execute(&self.pool).await?;
        if result.rows_affected() == 0 {
            return Err(RepositoryError::NotFound(
                "draft reusable attribute revision",
            ));
        }
        self.reusable_attribute_revision(revision_id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute revision"))
    }

    pub async fn list_reusable_attributes(
        &self,
        include_drafts: bool,
    ) -> Result<Vec<ReusableAttribute>, RepositoryError> {
        let status = if include_drafts {
            None
        } else {
            Some(RevisionStatus::Published.as_str())
        };
        Ok(sqlx::query_as::<_, Db<ReusableAttribute>>(r#"SELECT r.id, r.definition_id, d.namespace, d.code, d.name, r.version, r.value_type, r.value_schema, r.default_value, r.file_policy, r.target_blueprint_code, r.cardinality, r.target_cardinality, r.tags, r.context_fallback, r.context_editable, r.readonly, r.searchable, r.facetable, r.status, r.published_at, r.definition
            FROM reusable_attribute_revisions r JOIN reusable_attribute_definitions d ON d.id = r.definition_id
            WHERE r.workspace_id = $1 AND d.deleted_at IS NULL AND ($2::text IS NULL OR r.status = $2)
            ORDER BY d.namespace, d.code, r.version DESC"#)
            .bind(self.workspace_id()).bind(status).fetch_all(&self.pool).await?
        .into_domain())
    }

    /// Resolves a reusable field from record attachments, never from a newer
    /// registry revision that an existing record has not pinned.
    pub async fn attached_reusable_attribute_for_blueprint(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
        qualified_code: &str,
    ) -> Result<Option<ReusableAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<ReusableAttribute>>(r#"SELECT r.id, r.definition_id, d.namespace, d.code, d.name, r.version, r.value_type, r.value_schema, r.default_value, r.file_policy, r.target_blueprint_code, r.cardinality, r.target_cardinality, r.tags, r.context_fallback, r.context_editable, r.readonly, r.searchable, r.facetable, r.status, r.published_at, r.definition
            FROM records e
            JOIN attributes a ON a.record_id = e.id AND a.deleted_at IS NULL
            JOIN reusable_attribute_revisions r ON r.id = a.reusable_attribute_revision_id
            JOIN reusable_attribute_definitions d ON d.id = r.definition_id
            WHERE e.workspace_id = $1 AND e.blueprint_id = $2 AND e.blueprint_version = $3
              AND e.deleted_at IS NULL AND a.code = $4 AND r.searchable
            ORDER BY r.version DESC LIMIT 1"#)
            .bind(self.workspace_id()).bind(blueprint_id).bind(blueprint_version).bind(qualified_code)
            .fetch_optional(&self.pool).await?
        .into_domain())
    }

    /// Lists the reusable fields the Explorer offers as filters on a
    /// blueprint: per field, the revision the filter resolver above picks,
    /// kept when it is also `facetable`.
    pub async fn facetable_reusable_attributes_for_blueprint(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<Vec<ReusableAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<ReusableAttribute>>(r#"SELECT * FROM (
            SELECT DISTINCT ON (a.code) r.id, r.definition_id, d.namespace, d.code, d.name, r.version, r.value_type, r.value_schema, r.default_value, r.file_policy, r.target_blueprint_code, r.cardinality, r.target_cardinality, r.tags, r.context_fallback, r.context_editable, r.readonly, r.searchable, r.facetable, r.status, r.published_at, r.definition
            FROM records e
            JOIN attributes a ON a.record_id = e.id AND a.deleted_at IS NULL
            JOIN reusable_attribute_revisions r ON r.id = a.reusable_attribute_revision_id
            JOIN reusable_attribute_definitions d ON d.id = r.definition_id
            WHERE e.workspace_id = $1 AND e.blueprint_id = $2 AND e.blueprint_version = $3
              AND e.deleted_at IS NULL AND r.searchable
            ORDER BY a.code, r.version DESC) attached
            WHERE facetable
            ORDER BY namespace, code"#)
            .bind(self.workspace_id()).bind(blueprint_id).bind(blueprint_version)
            .fetch_all(&self.pool).await?
        .into_domain())
    }

    pub async fn reusable_attribute_revision(
        &self,
        revision_id: Uuid,
    ) -> Result<Option<ReusableAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<ReusableAttribute>>(r#"SELECT r.id, r.definition_id, d.namespace, d.code, d.name, r.version, r.value_type, r.value_schema, r.default_value, r.file_policy, r.target_blueprint_code, r.cardinality, r.target_cardinality, r.tags, r.context_fallback, r.context_editable, r.readonly, r.searchable, r.facetable, r.status, r.published_at, r.definition
            FROM reusable_attribute_revisions r JOIN reusable_attribute_definitions d ON d.id = r.definition_id
            WHERE r.id = $1 AND r.workspace_id = $2 AND d.deleted_at IS NULL"#)
            .bind(revision_id).bind(self.workspace_id()).fetch_optional(&self.pool).await?
        .into_domain())
    }

    pub async fn create_reusable_attribute_group(
        &self,
        input: CreateReusableAttributeGroup,
    ) -> Result<ReusableAttributeGroup, RepositoryError> {
        validate_code(&input.code)?;
        validate_group_name(&input.name)?;
        let mut transaction = self.pool.begin().await?;
        let ws = self.workspace_id();
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO reusable_attribute_groups (id, workspace_id, code, name, position) VALUES ($1,$2,$3,$4,$5)")
            .bind(id).bind(ws).bind(&input.code).bind(&input.name).bind(input.position).execute(&mut *transaction).await
            .map_err(|error| match error {
                sqlx::Error::Database(database) if database.is_unique_violation() => {
                    RepositoryError::CodeTaken(super::CodedResource::ReusableAttributeGroup)
                }
                error => error.into(),
            })?;
        self.insert_group_members(&mut transaction, id, &input.reusable_attribute_codes)
            .await?;
        transaction.commit().await?;
        self.get_reusable_attribute_group(id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute group"))
    }

    /// Records already holding the group's attributes keep them: an attachment
    /// does not refer back to the group it came from.
    pub async fn update_reusable_attribute_group(
        &self,
        id: Uuid,
        input: UpdateReusableAttributeGroup,
    ) -> Result<ReusableAttributeGroup, RepositoryError> {
        if let Some(name) = &input.name {
            validate_group_name(name)?;
        }
        let mut transaction = self.pool.begin().await?;
        let updated = sqlx::query("UPDATE reusable_attribute_groups SET name = COALESCE($3, name), position = COALESCE($4, position), updated_at = now() WHERE id = $1 AND workspace_id = $2")
            .bind(id).bind(self.workspace_id()).bind(&input.name).bind(input.position).execute(&mut *transaction).await?;
        if updated.rows_affected() == 0 {
            return Err(RepositoryError::NotFound("reusable attribute group"));
        }
        if let Some(codes) = &input.reusable_attribute_codes {
            sqlx::query(
                "DELETE FROM reusable_attribute_group_members WHERE group_id = $1 AND workspace_id = $2",
            )
            .bind(id)
            .bind(self.workspace_id())
                .execute(&mut *transaction)
                .await?;
            self.insert_group_members(&mut transaction, id, codes)
                .await?;
        }
        transaction.commit().await?;
        self.get_reusable_attribute_group(id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute group"))
    }

    /// Records already holding the group's attributes keep them: an attachment
    /// does not refer back to the group it came from.
    pub async fn delete_reusable_attribute_group(&self, id: Uuid) -> Result<(), RepositoryError> {
        let deleted = sqlx::query(
            "DELETE FROM reusable_attribute_groups WHERE id = $1 AND workspace_id = $2",
        )
        .bind(id)
        .bind(self.workspace_id())
        .execute(&self.pool)
        .await?;
        if deleted.rows_affected() == 0 {
            return Err(RepositoryError::NotFound("reusable attribute group"));
        }
        Ok(())
    }

    /// Every member must have a published revision for a later apply to use.
    async fn insert_group_members(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        group_id: Uuid,
        codes: &[String],
    ) -> Result<(), RepositoryError> {
        let mut members = HashSet::new();
        for (position, qualified_code) in codes.iter().enumerate() {
            let (namespace, code) = split_member_code(qualified_code)?;
            if !members.insert((namespace, code)) {
                return Err(RepositoryError::ReusableAttributeAlreadyAttached);
            }
            self.latest_published_revision_id(transaction, namespace, code)
                .await?;
            sqlx::query("INSERT INTO reusable_attribute_group_members (group_id, workspace_id, namespace, code, position) VALUES ($1,$2,$3,$4,$5)")
                .bind(group_id).bind(self.workspace_id()).bind(namespace).bind(code).bind(position as i64).execute(&mut **transaction).await?;
        }
        Ok(())
    }

    async fn latest_published_revision_id(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        namespace: &str,
        code: &str,
    ) -> Result<Uuid, RepositoryError> {
        let revision_id: Option<Uuid> = sqlx::query_scalar(
            r#"SELECT r.id FROM reusable_attribute_definitions d
               JOIN reusable_attribute_revisions r ON r.definition_id = d.id
               WHERE d.workspace_id = $1 AND d.namespace = $2 AND d.code = $3
                 AND d.deleted_at IS NULL AND r.status = $4
               ORDER BY r.version DESC LIMIT 1"#,
        )
        .bind(self.workspace_id())
        .bind(namespace)
        .bind(code)
        .bind(RevisionStatus::Published.as_str())
        .fetch_optional(&mut **transaction)
        .await?;
        revision_id.ok_or(RepositoryError::ReusableAttributeNotPublished)
    }

    pub async fn list_reusable_attribute_groups(
        &self,
    ) -> Result<Vec<ReusableAttributeGroup>, RepositoryError> {
        let groups = sqlx::query_as::<_, (Uuid, String, String, i64)>("SELECT id, code, name, position FROM reusable_attribute_groups WHERE workspace_id = $1 ORDER BY position, code")
            .bind(self.workspace_id()).fetch_all(&self.pool).await?;
        let mut result = Vec::with_capacity(groups.len());
        for (id, code, name, position) in groups {
            result.push(self.group_with_members(id, code, name, position).await?);
        }
        Ok(result)
    }

    async fn get_reusable_attribute_group(
        &self,
        id: Uuid,
    ) -> Result<Option<ReusableAttributeGroup>, RepositoryError> {
        let group = sqlx::query_as::<_, (Uuid, String, String, i64)>("SELECT id, code, name, position FROM reusable_attribute_groups WHERE id = $1 AND workspace_id = $2")
            .bind(id).bind(self.workspace_id()).fetch_optional(&self.pool).await?;
        match group {
            Some((id, code, name, position)) => Ok(Some(
                self.group_with_members(id, code, name, position).await?,
            )),
            None => Ok(None),
        }
    }

    async fn group_with_members(
        &self,
        id: Uuid,
        code: String,
        name: String,
        position: i64,
    ) -> Result<ReusableAttributeGroup, RepositoryError> {
        let reusable_attribute_codes = sqlx::query_scalar("SELECT namespace || ':' || code FROM reusable_attribute_group_members WHERE group_id = $1 AND workspace_id = $2 ORDER BY position")
            .bind(id).bind(self.workspace_id()).fetch_all(&self.pool).await?;
        Ok(ReusableAttributeGroup {
            id,
            code,
            name,
            position,
            reusable_attribute_codes,
        })
    }

    pub async fn attach_reusable_attribute(
        &self,
        record_id: Uuid,
        input: AttachReusableAttribute,
    ) -> Result<RecordReusableAttribute, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let record = self.lock_record(&mut transaction, record_id).await?;
        let before = self
            .record_audit_snapshot(&mut transaction, record_id)
            .await?;
        let attachment_id = self
            .attach_reusable_attribute_in_transaction(
                &mut transaction,
                &record,
                input.reusable_attribute_revision_id,
            )
            .await?;
        self.commit_reusable_attachment(transaction, &record, before)
            .await?;
        self.record_reusable_attributes(record_id)
            .await?
            .into_iter()
            .find(|item| item.attachment_id == attachment_id)
            .ok_or(RepositoryError::NotFound("reusable attribute attachment"))
    }

    pub async fn attach_reusable_attribute_group(
        &self,
        record_id: Uuid,
        group_id: Uuid,
    ) -> Result<Vec<RecordReusableAttribute>, RepositoryError> {
        let group = self
            .get_reusable_attribute_group(group_id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute group"))?;
        let mut transaction = self.pool.begin().await?;
        let record = self.lock_record(&mut transaction, record_id).await?;
        let before = self
            .record_audit_snapshot(&mut transaction, record_id)
            .await?;
        let mut attachment_ids = Vec::with_capacity(group.reusable_attribute_codes.len());
        for qualified_code in &group.reusable_attribute_codes {
            let (namespace, code) = split_member_code(qualified_code)?;
            let revision_id = self
                .latest_published_revision_id(&mut transaction, namespace, code)
                .await?;
            attachment_ids.push(
                self.attach_reusable_attribute_in_transaction(
                    &mut transaction,
                    &record,
                    revision_id,
                )
                .await?,
            );
        }
        self.commit_reusable_attachment(transaction, &record, before)
            .await?;
        Ok(self
            .record_reusable_attributes(record_id)
            .await?
            .into_iter()
            .filter(|item| attachment_ids.contains(&item.attachment_id))
            .collect())
    }

    /// Commits attachments as a record update: a default value they set is
    /// audited, the record's publications are reconciled and the task fence is
    /// checked, like any other write to the record's attributes.
    async fn commit_reusable_attachment(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        record: &Record,
        before: Vec<super::record_commands::AuditValueSnapshot>,
    ) -> Result<(), RepositoryError> {
        let after = self
            .record_audit_snapshot(&mut transaction, record.id)
            .await?;
        let changes = Self::audit_changes(record.id, before, after, false);
        let event = self.core_event(
            crate::domain_events::RECORD_UPDATED_V1,
            "record",
            record.id,
            serde_json::to_value(crate::domain_events::RecordMutationV1 {
                record_id: record.id,
                blueprint_id: record.blueprint_id,
                blueprint_version: record.blueprint_version,
                facts: Self::affected_facts(&changes),
                tags_added: Vec::new(),
                tags_removed: Vec::new(),
            })
            .expect("record-updated payload is serializable"),
        );
        self.commit_record_mutation(transaction, changes, event)
            .await
    }

    async fn attach_reusable_attribute_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        revision_id: Uuid,
    ) -> Result<Uuid, RepositoryError> {
        let ws = self.workspace_id();
        let revision = self
            .reusable_attribute_revision_in_transaction(transaction, revision_id)
            .await?
            .ok_or(RepositoryError::NotFound("reusable attribute revision"))?;
        if revision.status != RevisionStatus::Published {
            return Err(RepositoryError::ReusableAttributeNotPublished);
        }
        let position: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) + 1 FROM record_reusable_attribute_attachments WHERE workspace_id = $1 AND record_id = $2")
            .bind(ws).bind(record.id).fetch_one(&mut **transaction).await?;
        let attachment_id = Uuid::new_v4();
        let attached = sqlx::query("INSERT INTO record_reusable_attribute_attachments (id, workspace_id, record_id, reusable_attribute_definition_id, reusable_attribute_revision_id, position) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (workspace_id, record_id, reusable_attribute_definition_id) DO NOTHING")
            .bind(attachment_id).bind(ws).bind(record.id).bind(revision.definition_id).bind(revision.id).bind(position).execute(&mut **transaction).await?;
        if attached.rows_affected() == 0 {
            return Err(RepositoryError::ReusableAttributeAlreadyAttached);
        }
        let attribute_id = Uuid::new_v4();
        sqlx::query(r#"INSERT INTO attributes (id, workspace_id, record_id, reusable_attribute_revision_id, code, value_type, value_schema, default_value, file_policy, target_blueprint_code, cardinality, target_cardinality, tags, context_fallback, context_editable, readonly, position)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)"#)
            .bind(attribute_id).bind(ws).bind(record.id).bind(revision.id).bind(format!("{}:{}", revision.namespace, revision.code))
            .bind(revision.value_type.as_str()).bind(&revision.value_schema).bind(&revision.default_value).bind(&revision.file_policy)
            .bind(&revision.target_blueprint_code).bind(revision.cardinality.map(Cardinality::as_str)).bind(revision.target_cardinality.map(Cardinality::as_str)).bind(&revision.tags)
            .bind(revision.context_fallback.as_str()).bind(revision.context_editable.as_str()).bind(revision.readonly).bind(position).execute(&mut **transaction).await?;
        if let Some(default_value) = revision.default_value {
            let context_id = self.resolve_context_id(transaction, None).await?;
            self.insert_value(
                transaction,
                record,
                NewAttributeValue::Scalar {
                    attribute_id: Some(attribute_id),
                    attribute_code: None,
                    context_id,
                    value: default_value,
                },
            )
            .await?;
        }
        self.revalidate_record(transaction, record).await?;
        Ok(attachment_id)
    }

    /// The qualified codes of each record's attached reusable attributes.
    pub async fn records_reusable_attribute_codes(
        &self,
        record_ids: &[Uuid],
    ) -> Result<std::collections::HashMap<Uuid, Vec<String>>, RepositoryError> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            r#"SELECT aat.record_id, d.namespace || ':' || d.code
          FROM record_reusable_attribute_attachments aat
          JOIN reusable_attribute_revisions r ON r.id = aat.reusable_attribute_revision_id
          JOIN reusable_attribute_definitions d ON d.id = r.definition_id
          JOIN attributes a ON a.record_id = aat.record_id AND a.reusable_attribute_revision_id = r.id AND a.workspace_id = aat.workspace_id
          WHERE aat.workspace_id = $1 AND aat.record_id = ANY($2) AND a.deleted_at IS NULL"#,
        )
        .bind(self.workspace_id())
        .bind(record_ids)
        .fetch_all(&self.pool)
        .await?;
        let mut codes: std::collections::HashMap<Uuid, Vec<String>> = Default::default();
        for (record_id, code) in rows {
            codes.entry(record_id).or_default().push(code);
        }
        Ok(codes)
    }

    pub async fn record_reusable_attributes(
        &self,
        record_id: Uuid,
    ) -> Result<Vec<RecordReusableAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<RecordReusableAttribute>>(r#"SELECT aat.id AS attachment_id, a.id AS attribute_id, d.id AS definition_id, r.id AS revision_id, d.namespace, d.namespace || ':' || d.code AS code, d.name, r.version, r.value_type, r.value_schema, r.default_value, r.file_policy, r.target_blueprint_code, r.cardinality, r.target_cardinality, r.tags, r.context_fallback, r.context_editable, r.readonly, r.searchable, r.facetable, aat.position
          FROM record_reusable_attribute_attachments aat
          JOIN reusable_attribute_revisions r ON r.id = aat.reusable_attribute_revision_id
          JOIN reusable_attribute_definitions d ON d.id = r.definition_id
          JOIN attributes a ON a.record_id = aat.record_id AND a.reusable_attribute_revision_id = r.id AND a.workspace_id = aat.workspace_id
          WHERE aat.workspace_id = $1 AND aat.record_id = $2 AND a.deleted_at IS NULL
          ORDER BY aat.position"#).bind(self.workspace_id()).bind(record_id).fetch_all(&self.pool).await?
        .into_domain())
    }

    async fn reusable_attribute_revision_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        revision_id: Uuid,
    ) -> Result<Option<ReusableAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<ReusableAttribute>>(r#"SELECT r.id, r.definition_id, d.namespace, d.code, d.name, r.version, r.value_type, r.value_schema, r.default_value, r.file_policy, r.target_blueprint_code, r.cardinality, r.target_cardinality, r.tags, r.context_fallback, r.context_editable, r.readonly, r.searchable, r.facetable, r.status, r.published_at, r.definition FROM reusable_attribute_revisions r JOIN reusable_attribute_definitions d ON d.id = r.definition_id WHERE r.id = $1 AND r.workspace_id = $2 FOR UPDATE"#)
            .bind(revision_id).bind(self.workspace_id()).fetch_optional(&mut **transaction).await?
        .into_domain())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use schemars::generate::SchemaSettings;

    use super::{CreateReusableAttribute, ReusableAttributeDefinition, parse_definition};

    /// The JSON Schema for reusable attribute definition YAML, published as
    /// `contracts/reusable-attribute-definition-v1.schema.json`.
    fn definition_json_schema() -> serde_json::Value {
        SchemaSettings::draft2020_12()
            .into_generator()
            .into_root_schema_for::<ReusableAttributeDefinition>()
            .to_value()
    }

    const CONTRACT: &str = "contracts/reusable-attribute-definition-v1.schema.json";
    const UPDATE_CONTRACTS: &str = "UPDATE_CONTRACTS";

    #[test]
    fn definition_schema_contract_is_current() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(CONTRACT);
        let mut rendered = serde_json::to_string_pretty(&definition_json_schema()).unwrap();
        rendered.push('\n');
        if std::env::var_os(UPDATE_CONTRACTS).is_some() {
            fs::write(&path, rendered).unwrap();
            return;
        }
        assert!(
            fs::read_to_string(&path).unwrap_or_default() == rendered,
            "{CONTRACT} is stale; run `just contracts`"
        );
    }

    #[test]
    fn schema_matches_parser_for_representative_definitions() {
        let schema = definition_json_schema();
        for (definition, accepted) in [
            ("code: sku\nname: SKU\nvalue_type: string\n", true),
            (
                "code: brand\nname: Brand\nvalue_type: relationship\ntarget_blueprint_code: brand\ncardinality: one\nsearchable: true\n",
                true,
            ),
            (
                "code: images\nname: Images\nvalue_type: file\nfile_policy:\n  cardinality: many\ntags: ['hidden:form']\n",
                true,
            ),
            (
                "code: price\nname: Price\nvalue_type: number\nvalue_schema:\n  minimum: 0\ndefault_value: 0\ncontext_editable: default\n",
                true,
            ),
            (
                "code: photo\nname: Photo\nvalue_type: file\nfile_policy:\n  image_only: true\n",
                true,
            ),
            (
                "code: photo\nname: Photo\nvalue_type: file\nfile_policy:\n  shape: round\n",
                false,
            ),
            ("code: sku\nname: SKU\nvalue_type: json\n", false),
            (
                "code: sku\nname: SKU\nvalue_type: string\nlabel: SKU\n",
                false,
            ),
            (
                "code: sku\nname: SKU\nvalue_type: string\ncontext_fallback: parent\n",
                false,
            ),
        ] {
            let parsed = parse_definition(&CreateReusableAttribute {
                definition: definition.to_owned(),
            });
            assert_eq!(parsed.is_ok(), accepted, "{definition}");
            let instance = attricat_yaml::from_str::<serde_json::Value>(definition).unwrap();
            let violations = attricat_validation::validate_json_schema(&schema, &instance).unwrap();
            assert_eq!(
                violations.is_empty(),
                accepted,
                "{definition}: {violations:?}"
            );
        }
    }

    #[test]
    fn file_policy_is_stored_with_its_defaults() {
        let parse = |definition: &str| {
            parse_definition(&CreateReusableAttribute {
                definition: definition.to_owned(),
            })
        };
        let gallery = parse(
            "code: gallery\nname: Gallery\nvalue_type: file\nfile_policy:\n  cardinality: many\n  image_only: true\n",
        )
        .unwrap();
        assert_eq!(
            gallery.stored_file_policy,
            Some(serde_json::json!({
                "cardinality": "many",
                "ordered": true,
                "allowed_mime_groups": [],
                "allowed_extensions": [],
                "max_bytes": null,
                "purposes": [],
                "image_only": true,
            }))
        );
        // A file without settings takes any one file.
        let file = parse("code: manual\nname: Manual\nvalue_type: file\n").unwrap();
        assert_eq!(file.stored_file_policy.unwrap()["cardinality"], "one");
        // Contradictory settings and settings on another type are refused.
        assert!(
            parse("code: photo\nname: Photo\nvalue_type: file\nfile_policy:\n  ordered: true\n")
                .is_err()
        );
        assert!(
            parse("code: sku\nname: SKU\nvalue_type: string\nfile_policy:\n  image_only: true\n")
                .is_err()
        );
    }
}
