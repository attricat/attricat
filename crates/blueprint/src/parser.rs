use std::collections::{HashMap, HashSet};

use attricat_domain::attribute_options::{
    Cardinality, ContextEditable, ContextFallback, SequenceReset,
};
use attricat_domain::value_type::ValueType;
use attricat_validation::saved_search::MAX_RELATIONSHIP_HOPS;
use attricat_validation::{CODE_PATTERN, is_valid_code, validate_json_schema_definition};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::Deserialize;

use crate::ast::{MAX_CONNECTOR_INTERVAL_SECONDS, MIN_CONNECTOR_INTERVAL_SECONDS};
use crate::{
    AttributeDeclaration, BlueprintDefinition, BlueprintError, BlueprintKind,
    CONNECTOR_JOB_DIRECTIONS, CONNECTOR_TRIGGER_EVENTS, ConnectorJobDefinition, FilePolicy,
    IncludeRef, KNOWN_VIEW_NAMES, LocalAttributeDeclaration, MAX_UNIQUE_KEY_ATTRIBUTES,
    OwnedRecords, PublicationPolicy, UNIQUE_KEY_SCOPES, UniqueKeyDefinition, ViewDefinition,
};
use crate::{GeneratedValue, MAX_GENERATED_FORMAT_CHARS, MAX_GENERATED_NUMBER};

/// `one_to_one` is relationship shorthand for both directions set to `one`.
/// Relationship shorthand for both directions set to `one`. Parsing expands
/// it, so it is never stored.
pub const ONE_TO_ONE_CARDINALITY: &str = "one_to_one";

/// The cardinalities a relationship or file attribute may declare.
fn attribute_cardinality_codes() -> Vec<&'static str> {
    let mut codes = Cardinality::codes();
    codes.push(ONE_TO_ONE_CARDINALITY);
    codes
}
/// Longest blueprint or attribute description, in characters.
pub(crate) const MAX_DESCRIPTION_CHARS: usize = 500;

/// An Attricat blueprint: a versioned record type or an includable mixin.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Attricat blueprint definition v1")]
struct RawBlueprintDefinition {
    /// Definition format version. Only `1` is supported.
    #[schemars(extend("const" = 1))]
    format_version: u32,
    /// Stable blueprint identifier, using ASCII letters, numbers, hyphens, and underscores.
    #[schemars(regex(pattern = CODE_PATTERN))]
    code: String,
    /// Human-readable blueprint name. `{{…}}` references resolve from the
    /// workspace lexicon.
    #[schemars(length(min = 1))]
    name: String,
    /// What the blueprint's records are, for people and agents, such as
    /// "Product groupings, such as Basic tools". `{{…}}` references resolve
    /// from the workspace lexicon.
    #[schemars(length(min = 1, max = MAX_DESCRIPTION_CHARS))]
    description: Option<String>,
    kind: BlueprintKind,
    /// Exact, version-pinned mixins whose attributes can be selected with `from`.
    #[serde(default)]
    includes: Vec<IncludeRef>,
    /// Named views: `dropdown_option`, `page_title`, `table`, `detail`, `explorer`,
    /// `quick_create`, and `linked_create`.
    /// The `detail` layout also drives editing.
    #[serde(default)]
    #[schemars(extend("x-attricat-key-suggestions" = KNOWN_VIEW_NAMES))]
    views: HashMap<String, ViewDefinition>,
    /// JSON Schema (Draft 2020-12) source for cross-field record validation.
    /// Record blueprints only.
    record_schema: Option<String>,
    /// Channel publication behavior when records are edited.
    #[serde(default)]
    publication: PublicationPolicy,
    /// Scheduled extension imports and exports. Record blueprints only.
    #[serde(default)]
    connector_jobs: Vec<ConnectorJobDefinition>,
    /// Namespaced extension metadata is preserved in the immutable source
    /// definition and intentionally ignored by the core blueprint compiler.
    #[serde(default)]
    #[schemars(with = "HashMap<String, serde_json::Value>")]
    extensions: HashMap<String, serde_json::Value>,
    /// Removed: rules are standalone resources created through `/rules`.
    /// Stored revisions that still contain `rules` keep parsing, and
    /// saving a definition that declares them is refused.
    #[serde(default)]
    #[schemars(skip)]
    rules: Option<serde_json::Value>,
    /// Business keys whose normalized values must be unique across the
    /// blueprint family. Record blueprints only.
    #[serde(default)]
    unique_keys: Vec<UniqueKeyDefinition>,
    /// How creating a record changes a `balance` attribute of another
    /// record, such as a goods issue lowering a stock level. Applied in the
    /// create transaction. Record blueprints only.
    #[serde(default)]
    #[schemars(length(max = crate::MAX_MOVEMENTS))]
    movements: Vec<crate::MovementDefinition>,
    /// Lets people duplicate the blueprint's records, and how copies are
    /// made. Without it records cannot be duplicated; `duplicate: {}` makes
    /// plain copies. Record blueprints only.
    duplicate: Option<crate::DuplicatePolicy>,
    /// Attributes in display order. Each declares exactly one of `value_type`,
    /// `extension_type`, or `from`.
    #[schemars(length(min = 1))]
    attributes: Vec<RawAttributeDeclaration>,
}

/// An attribute declared by the blueprint or selected from an include.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawAttributeDeclaration {
    /// Attribute identifier, unique within the blueprint.
    #[schemars(regex(pattern = CODE_PATTERN))]
    code: String,
    /// Human-readable label shown in forms, filters, and table headers.
    /// Defaults to the humanized `code`. Attributes selected with `from` use
    /// the mixin's name and cannot set their own. `{{…}}` references resolve
    /// from the workspace lexicon.
    #[schemars(length(min = 1))]
    name: Option<String>,
    /// What the attribute holds, for people and agents. Attributes selected
    /// with `from` use the mixin's description and cannot set their own.
    /// `{{…}}` references resolve from the workspace lexicon.
    #[schemars(length(min = 1, max = MAX_DESCRIPTION_CHARS))]
    description: Option<String>,
    /// Stored value type.
    #[schemars(extend("enum" = ValueType::codes()))]
    value_type: Option<String>,
    /// A `provider:type@semver-range` reference resolved by the host using an
    /// enabled workspace installation.
    extension_type: Option<String>,
    /// JSON Schema (Draft 2020-12) source for scalar values.
    value_schema: Option<String>,
    /// JSON configuration passed to the extension type.
    extension_configuration: Option<String>,
    /// Value stored in the default context when a record is created.
    /// Not supported for relationships and files.
    default_value: Option<serde_json::Value>,
    /// A relationship path such as `item.sale_price_net`. When the path's
    /// first relationship gains a target and this attribute is empty and not
    /// written in the same request, the leaf's value is copied here, in the
    /// relationship's context. A snapshot: later source changes are not
    /// copied, and a supplied value always wins. Every hop needs
    /// `cardinality: one`; the leaf must be a scalar of the same value type
    /// (an `integer` leaf may fill a `number`). Record blueprints only; not
    /// with `default_value`, `generated` or `balance`.
    #[schemars(
        length(min = 3),
        extend(
            "x-attricat-reference" = "attribute_path",
            "x-attricat-value-types" = ["string", "number", "integer", "boolean", "date", "datetime", "time", "json"]
        )
    )]
    default_from: Option<String>,
    /// Relationships: `one`, `many` (default), or `one_to_one`.
    /// Files: `one` (default) or `many`.
    #[schemars(extend(
        "enum" = attribute_cardinality_codes(),
        "x-attricat-value-types" = ["relationship", "file"]
    ))]
    cardinality: Option<String>,
    /// How many sources may link to one target. Defaults to `many`.
    #[schemars(extend(
        "enum" = Cardinality::codes(),
        "x-attricat-value-types" = ["relationship"]
    ))]
    target_cardinality: Option<String>,
    /// Whether multiple files keep their order. Defaults to `true` for `many`.
    #[schemars(extend("x-attricat-value-types" = ["file"]))]
    ordered: Option<bool>,
    /// Accepted MIME groups, such as `image`.
    #[serde(default)]
    #[schemars(extend("x-attricat-value-types" = ["file"]))]
    allowed_mime_groups: Vec<String>,
    /// Accepted file extensions without the leading dot.
    #[serde(default)]
    #[schemars(extend("x-attricat-value-types" = ["file"]))]
    allowed_extensions: Vec<String>,
    /// Maximum upload size in bytes.
    #[schemars(range(min = 1), extend("x-attricat-value-types" = ["file"]))]
    max_bytes: Option<u64>,
    /// File purpose codes, such as `product_image`.
    #[serde(default)]
    #[schemars(extend("x-attricat-value-types" = ["file"]))]
    purposes: Vec<String>,
    /// Accept only images and generate thumbnails.
    #[schemars(extend("x-attricat-value-types" = ["file"]))]
    image_only: Option<bool>,
    /// Blueprint that relationship targets must use.
    #[schemars(
        regex(pattern = CODE_PATTERN),
        extend(
            "x-attricat-reference" = "blueprint",
            "x-attricat-value-types" = ["relationship"]
        )
    )]
    target_blueprint: Option<String>,
    /// Several blueprints that relationship targets may use. Cannot be
    /// combined with `target_blueprint`.
    #[serde(default)]
    #[schemars(
        length(min = 1),
        extend(
            "x-attricat-reference" = "blueprint",
            "x-attricat-value-types" = ["relationship"]
        )
    )]
    target_blueprints: Vec<String>,
    /// Reject relationship writes that would form a cycle through this
    /// self-referencing attribute. Requires `context_editable: default`.
    #[schemars(extend("x-attricat-value-types" = ["relationship"]))]
    acyclic: Option<bool>,
    /// An acyclic hierarchy in which every record has at most one target
    /// (parent). Implies `acyclic` and `cardinality: one`.
    #[schemars(extend("x-attricat-value-types" = ["relationship"]))]
    tree: Option<bool>,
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
    /// Core refuses changes to the value once another record links to the
    /// record that holds it, on every surface. Values stay editable until
    /// then.
    #[serde(default)]
    lock_when_referenced: bool,
    /// The blueprint whose records are part of this record, such as order
    /// lines of an order. Required on `owned_records` attributes, which
    /// record blueprints alone declare.
    #[schemars(
        regex(pattern = CODE_PATTERN),
        extend(
            "x-attricat-reference" = "blueprint",
            "x-attricat-value-types" = ["owned_records"]
        )
    )]
    blueprint: Option<String>,
    /// The relationship of `blueprint` that links each owned record to this
    /// one: `cardinality: one`, `context_editable: default` and required by
    /// its record schema. Required on `owned_records` attributes.
    #[schemars(
        regex(pattern = CODE_PATTERN),
        extend("x-attricat-value-types" = ["owned_records"])
    )]
    back_link: Option<String>,
    /// Core assigns the value when a record is created, from a gapless
    /// counter per blueprint family and attribute. Clients cannot write it.
    /// Record blueprints only.
    #[schemars(extend("x-attricat-value-types" = ["string", "integer"]))]
    generated: Option<RawGeneratedValue>,
    /// A number only movements change, such as a stock level. It starts at
    /// zero and is editable in the default context only. Clients cannot write
    /// it. Record blueprints only.
    #[schemars(extend("x-attricat-value-types" = ["number", "integer"]))]
    balance: Option<RawBalance>,
    /// Offer only targets whose `attribute` links to the same record as this
    /// record's `equals`, such as the unit conversions of the selected
    /// product. A picker filter; record checks guard saved values.
    #[schemars(extend("x-attricat-value-types" = ["relationship"]))]
    target_scope: Option<crate::TargetScope>,
    /// Conditions on the target records, ANDed, written like record search
    /// filters: the record picker offers only targets that meet them, such
    /// as stock above zero. Saved links are not checked against them; use
    /// balances, record checks or `target_scope` for rules.
    #[serde(default)]
    #[schemars(
        length(max = attricat_validation::saved_search::MAX_FILTERS),
        extend("x-attricat-value-types" = ["relationship"])
    )]
    picker_filter: Vec<crate::PickerFilter>,
    /// Selects `<include alias>.<attribute code>` from an include. The
    /// attribute code must match `code`.
    #[schemars(extend("x-attricat-reference" = "include_attribute"))]
    from: Option<String>,
}

/// `generated: { … }` on an attribute.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawGeneratedValue {
    /// Required on string attributes: literal text with exactly one `{n}` or
    /// `{n:0W}` counter token (W from 1 to 18 zero-pads), plus optional
    /// `{yyyy}`, `{yy}`, `{mm}` and `{dd}` date tokens. `{{` and `}}` are
    /// literal braces. Integer attributes take no format.
    #[schemars(length(min = 1, max = MAX_GENERATED_FORMAT_CHARS))]
    format: Option<String>,
    /// The first number of a new counter. Defaults to 1.
    #[schemars(range(min = 0, max = MAX_GENERATED_NUMBER))]
    start: Option<i64>,
    /// When numbering restarts at `start`. Defaults to `never`; other values
    /// need date tokens that identify the period.
    #[schemars(extend("enum" = SequenceReset::codes()))]
    reset: Option<String>,
    /// IANA time zone for date tokens and periods. Defaults to `UTC`.
    time_zone: Option<String>,
}

/// `balance: { … }` on an attribute.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawBalance {
    /// The lowest value a movement may leave, such as 0 for stock that
    /// cannot go negative. No limit when absent.
    #[schemars(with = "Option<f64>")]
    min: Option<serde_json::Number>,
    /// Another balance of this record that holds part of this one, such as
    /// reserved stock: `min` then applies to this balance minus that one.
    #[schemars(regex(pattern = CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
    reserved: Option<String>,
}

/// The JSON Schema for blueprint definition YAML, published as
/// `contracts/blueprint-definition-v1.schema.json`. It describes structure
/// and allowed values; cross-field rules remain enforced by [`parse`].
pub fn definition_json_schema() -> serde_json::Value {
    SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<RawBlueprintDefinition>()
        .to_value()
}

fn default_context_fallback() -> String {
    ContextFallback::Default.as_str().to_owned()
}

fn default_context_editable() -> String {
    ContextEditable::All.as_str().to_owned()
}

pub fn parse(source: &str) -> Result<BlueprintDefinition, BlueprintError> {
    let raw: RawBlueprintDefinition = attricat_yaml::from_str(source)?;
    // Parsing this field here makes `extensions.<extension-id>` a supported,
    // namespaced escape hatch while retaining strict validation for every core
    // blueprint field. Extension runtimes read their own data from the saved
    // immutable `definition` text.
    let _extension_metadata = &raw.extensions;
    if raw.format_version != 1 {
        return Err(BlueprintError::UnsupportedFormatVersion(raw.format_version));
    }
    validate_code(&raw.code, "blueprint code")?;
    validate_non_empty(&raw.name, "blueprint name")?;
    if let Some(description) = &raw.description {
        validate_description(description, "blueprint description")?;
    }
    if raw.attributes.is_empty() {
        return Err(BlueprintError::EmptyAttributes);
    }
    let record_schema = parse_json_schema(raw.record_schema, "record_schema")?;
    if record_schema.is_some() && raw.kind != BlueprintKind::Record {
        return Err(BlueprintError::RecordSchemaOnMixin);
    }

    let mut aliases = HashSet::new();
    for include in &raw.includes {
        validate_code(&include.alias, "include alias")?;
        validate_code(&include.code, "include code")?;
        if include.version <= 0 {
            return Err(BlueprintError::EmptyField("include version"));
        }
        if !aliases.insert(include.alias.clone()) {
            return Err(BlueprintError::DuplicateIncludeAlias(include.alias.clone()));
        }
    }

    let mut publication_roles = HashSet::new();
    for role in &raw.publication.retain_on_edit_roles {
        validate_code(role, "publication retain_on_edit_roles")?;
        if !publication_roles.insert(role) {
            return Err(BlueprintError::DuplicatePublicationRole(role.clone()));
        }
    }

    let mut job_codes = HashSet::new();
    if !raw.connector_jobs.is_empty() && raw.kind != BlueprintKind::Record {
        return Err(BlueprintError::InvalidConnectorJob(
            "only record blueprints can define connector jobs".into(),
        ));
    }
    for job in &raw.connector_jobs {
        validate_code(&job.code, "connector job code")?;
        if !job_codes.insert(&job.code) {
            return Err(BlueprintError::InvalidConnectorJob(format!(
                "duplicate connector job code '{}'",
                job.code
            )));
        }
        if !CONNECTOR_JOB_DIRECTIONS.contains(&job.direction.as_str())
            || (job.direction == "import" && job.context.is_none())
            || (job.direction == "export" && job.input_file_id.is_some())
            || job.interval_seconds.is_some_and(|seconds| {
                !(MIN_CONNECTOR_INTERVAL_SECONDS..=MAX_CONNECTOR_INTERVAL_SECONDS)
                    .contains(&seconds)
            })
            || !job.input.is_object()
        {
            return Err(BlueprintError::InvalidConnectorJob(format!(
                "invalid connector job '{}'",
                job.code
            )));
        }
        if let Some(context) = &job.context {
            validate_code(context, "connector job context")?;
        }
        if job.connection.as_deref().is_some_and(|connection| {
            job.direction != "export" || !attricat_validation::is_valid_connection_key(connection)
        }) || job.trigger.as_ref().is_some_and(|trigger| {
            job.direction != "export"
                || trigger.events.is_empty()
                || !(1..=3600).contains(&trigger.debounce_seconds)
                || trigger
                    .events
                    .iter()
                    .any(|event| !CONNECTOR_TRIGGER_EVENTS.contains(&event.as_str()))
        }) {
            return Err(BlueprintError::InvalidConnectorJob(format!(
                "invalid connection or trigger of connector job '{}'",
                job.code
            )));
        }
    }

    let mut codes = HashSet::new();
    let mut attributes = Vec::with_capacity(raw.attributes.len());
    for attribute in raw.attributes {
        validate_code(&attribute.code, "attribute code")?;
        if !codes.insert(attribute.code.clone()) {
            return Err(BlueprintError::DuplicateAttributeCode(attribute.code));
        }
        if let Some(name) = &attribute.name {
            validate_non_empty(name, "attribute name")?;
        }
        if let Some(description) = &attribute.description {
            validate_description(description, "attribute description")?;
        }

        attributes.push(
            match (
                attribute.value_type.clone(),
                attribute.extension_type.clone(),
                attribute.from.clone(),
            ) {
                (Some(value_type), None, None) => {
                    validate_non_empty(&value_type, "attribute value_type")?;
                    let Some(value_type) = ValueType::parse(&value_type) else {
                        return Err(BlueprintError::UnsupportedValueType {
                            code: attribute.code,
                            value_type,
                        });
                    };
                    if attribute.declares_relationship_targets()
                        && value_type != ValueType::Relationship
                    {
                        return Err(BlueprintError::InvalidAttributeDeclaration(attribute.code));
                    }
                    let owned_records = parse_owned_records(&attribute, value_type, &raw.kind)?;
                    let (target_blueprint, target_blueprints) =
                        parse_relationship_targets(&attribute)?;
                    let hierarchy = parse_relationship_hierarchy(
                        &attribute,
                        &raw.code,
                        &raw.kind,
                        &target_blueprints,
                    )?;
                    if value_type == ValueType::Relationship && attribute.value_schema.is_some() {
                        return Err(BlueprintError::RelationshipValueSchema {
                            code: attribute.code,
                        });
                    }
                    if attribute.default_value.is_some()
                        && matches!(value_type, ValueType::Relationship | ValueType::File)
                    {
                        return Err(BlueprintError::DefaultValueOnNonScalarAttribute {
                            code: attribute.code,
                        });
                    }
                    let has_file_policy = (attribute.cardinality.is_some()
                        && value_type != ValueType::Relationship)
                        || attribute.ordered.is_some()
                        || !attribute.allowed_mime_groups.is_empty()
                        || !attribute.allowed_extensions.is_empty()
                        || attribute.max_bytes.is_some()
                        || !attribute.purposes.is_empty()
                        || attribute.image_only.is_some();
                    if value_type != ValueType::File && has_file_policy {
                        return Err(BlueprintError::InvalidAttributeDeclaration(attribute.code));
                    }
                    let (cardinality, target_cardinality) = if value_type == ValueType::Relationship {
                        let (cardinality, target_cardinality) = if attribute.cardinality.as_deref()
                            == Some(ONE_TO_ONE_CARDINALITY)
                        {
                            if attribute.target_cardinality.is_some() {
                                return Err(BlueprintError::InvalidRelationshipCardinality(
                                    attribute.code,
                                ));
                            }
                            (Cardinality::One, Cardinality::One)
                        } else {
                            let declared = |code: Option<&str>, default| {
                                code.map_or(Some(default), Cardinality::parse)
                            };
                            // A tree gives every record at most one parent.
                            let default = if hierarchy.as_deref() == Some("tree") {
                                Cardinality::One
                            } else {
                                Cardinality::Many
                            };
                            match (
                                declared(attribute.cardinality.as_deref(), default),
                                declared(attribute.target_cardinality.as_deref(), Cardinality::Many),
                            ) {
                                (Some(cardinality), Some(target_cardinality)) => {
                                    (cardinality, target_cardinality)
                                }
                                _ => {
                                    return Err(BlueprintError::InvalidRelationshipCardinality(
                                        attribute.code,
                                    ));
                                }
                            }
                        };
                        if hierarchy.as_deref() == Some("tree") && cardinality != Cardinality::One {
                            return Err(BlueprintError::InvalidRelationshipHierarchy {
                                code: attribute.code,
                                message: "a tree allows at most one target per record; use cardinality: one".into(),
                            });
                        }
                        (Some(cardinality), Some(target_cardinality))
                    } else {
                        if attribute.target_cardinality.is_some() {
                            return Err(BlueprintError::InvalidAttributeDeclaration(
                                attribute.code,
                            ));
                        }
                        (None, None)
                    };
                    if value_type == ValueType::File
                        && (attribute.value_schema.is_some()
                            || attribute.target_blueprint.is_some())
                    {
                        return Err(BlueprintError::InvalidAttributeDeclaration(attribute.code));
                    }
                    let file_policy = if value_type == ValueType::File {
                        Some(parse_file_policy(&attribute, &attribute.code)?)
                    } else {
                        None
                    };
                    let value_schema = parse_json_schema(
                        attribute.value_schema,
                        &format!("attribute '{}'.value_schema", attribute.code),
                    )?;
                    if value_schema.as_ref().is_some_and(|schema| {
                        schema.get(attricat_validation::status::STATUS_KEY).is_some()
                    }) && value_type != ValueType::String
                    {
                        return Err(BlueprintError::InvalidJsonSchema {
                            field: format!("attribute '{}'.value_schema", attribute.code),
                            message: "status is only supported on string attributes".into(),
                        });
                    }
                    if value_schema.as_ref().is_some_and(|schema| {
                        schema
                            .get(attricat_validation::principal::PRINCIPAL_KEY)
                            .is_some()
                    }) && (value_type != ValueType::String || attribute.default_value.is_some())
                    {
                        return Err(BlueprintError::InvalidJsonSchema {
                            field: format!("attribute '{}'.value_schema", attribute.code),
                            message: "user or team assignment requires a string attribute without a default_value".into(),
                        });
                    }
                    if let (Some(schema), Some(default)) = (&value_schema, &attribute.default_value)
                    {
                        attricat_validation::status::validate_status_transition(
                            schema,
                            &serde_json::Value::Null,
                            default,
                        )
                        .map_err(|message| {
                            BlueprintError::InvalidJsonSchema {
                                field: format!("attribute '{}'.default_value", attribute.code),
                                message,
                            }
                        })?;
                    }
                    let default_from = parse_default_from(
                        &attribute.code,
                        attribute.default_from.clone(),
                        DefaultFromConflicts {
                            value_type,
                            kind: &raw.kind,
                            default_value: attribute.default_value.is_some(),
                            generated: attribute.generated.is_some(),
                            balance: attribute.balance.is_some(),
                            status_or_assignment: value_schema
                                .as_ref()
                                .is_some_and(is_status_or_assignment),
                        },
                    )?;
                    let Some(context_fallback) = ContextFallback::parse(&attribute.context_fallback)
                    else {
                        return Err(BlueprintError::InvalidContextFallback {
                            code: attribute.code,
                            context_fallback: attribute.context_fallback,
                        });
                    };
                    let Some(context_editable) = ContextEditable::parse(&attribute.context_editable)
                    else {
                        return Err(BlueprintError::InvalidContextEditable {
                            code: attribute.code,
                            context_editable: attribute.context_editable,
                        });
                    };
                    let mut tags = HashSet::new();
                    for tag in &attribute.tags {
                        if tag.trim().is_empty() || !tags.insert(tag.as_str()) {
                            return Err(BlueprintError::InvalidAttributeTag(attribute.code));
                        }
                    }
                    if !attribute.picker_filter.is_empty() && value_type != ValueType::Relationship {
                        return Err(BlueprintError::InvalidPickerFilter {
                            code: attribute.code,
                            message: "only relationship attributes can filter their picker".into(),
                        });
                    }
                    if attribute.target_scope.is_some() && value_type != ValueType::Relationship {
                        return Err(BlueprintError::InvalidTargetScope {
                            code: attribute.code,
                            message: "only relationship attributes can be scoped".into(),
                        });
                    }
                    if attribute.generated.is_some() && attribute.balance.is_some() {
                        return Err(BlueprintError::InvalidBalanceAttribute {
                            code: attribute.code,
                            message: "a balance cannot also be generated".into(),
                        });
                    }
                    let balance = parse_balance(
                        &attribute.code,
                        attribute.balance,
                        value_type,
                        &raw.kind,
                        attribute.default_value.is_some(),
                        value_schema.as_ref(),
                    )?;
                    let generated = parse_generated(
                        &attribute.code,
                        attribute.generated,
                        value_type,
                        &raw.kind,
                        attribute.default_value.is_some(),
                        value_schema.as_ref(),
                    )?;
                    // Generated values and balances exist only in the default
                    // context and only core writes them, so the UI shows them
                    // read-only.
                    let (context_editable, readonly) = if generated.is_some()
                        || balance.is_some()
                        || owned_records.is_some()
                    {
                        (ContextEditable::Default, true)
                    } else {
                        (context_editable, attribute.readonly)
                    };
                    AttributeDeclaration::Local(Box::new(LocalAttributeDeclaration {
                        code: attribute.code,
                        name: attribute.name,
                        description: attribute.description,
                        value_type,
                        value_schema,
                        extension_type: None,
                        extension_configuration: None,
                        default_value: attribute.default_value,
                        default_from,
                        file_policy,
                        target_blueprint,
                        target_blueprints,
                        cardinality,
                        target_cardinality,
                        hierarchy,
                        tags: attribute.tags,
                        context_fallback,
                        context_editable,
                        readonly,
                        lock_when_referenced: attribute.lock_when_referenced,
                        owned_records,
                        generated,
                        balance,
                        target_scope: attribute.target_scope,
                        picker_filter: attribute.picker_filter,
                    }))
                }
                (None, None, Some(source))
                    if !attribute.declares_relationship_targets()
                        && !attribute.declares_local_only_options()
                        && attribute.name.is_none()
                        && attribute.description.is_none() =>
                {
                    let (include_alias, attribute_code) =
                        parse_selection(&attribute.code, &source)?;
                    AttributeDeclaration::Selection {
                        code: attribute.code,
                        include_alias,
                        attribute_code,
                        lock_when_referenced: attribute.lock_when_referenced,
                    }
                }
                (None, Some(extension_type), None) => {
                    if extension_type.trim().is_empty()
                        || attribute.declares_local_only_options()
                        || attribute.value_schema.is_some()
                        || attribute.declares_relationship_targets()
                        || attribute.cardinality.is_some()
                        || attribute.target_cardinality.is_some()
                        || attribute.ordered.is_some()
                        || !attribute.allowed_mime_groups.is_empty()
                        || !attribute.allowed_extensions.is_empty()
                        || attribute.max_bytes.is_some()
                        || !attribute.purposes.is_empty()
                        || attribute.image_only.is_some()
                    {
                        return Err(BlueprintError::InvalidAttributeDeclaration(attribute.code));
                    }
                    let Some(context_fallback) = ContextFallback::parse(&attribute.context_fallback)
                    else {
                        return Err(BlueprintError::InvalidContextFallback {
                            code: attribute.code,
                            context_fallback: attribute.context_fallback,
                        });
                    };
                    let Some(context_editable) = ContextEditable::parse(&attribute.context_editable)
                    else {
                        return Err(BlueprintError::InvalidContextEditable {
                            code: attribute.code,
                            context_editable: attribute.context_editable,
                        });
                    };
                    let extension_configuration = parse_json_value(
                        attribute.extension_configuration,
                        &format!("attribute '{}'.extension_configuration", attribute.code),
                    )?;
                    AttributeDeclaration::Local(Box::new(LocalAttributeDeclaration {
                        code: attribute.code,
                        name: attribute.name,
                        description: attribute.description,
                        // Resolved before persistence; this keeps the pure compiler
                        // useful without giving extensions storage control.
                        value_type: ValueType::String,
                        value_schema: None,
                        extension_type: Some(extension_type),
                        extension_configuration,
                        default_value: attribute.default_value,
                        default_from: None,
                        file_policy: None,
                        target_blueprint: None,
                        target_blueprints: Vec::new(),
                        cardinality: None,
                        target_cardinality: None,
                        hierarchy: None,
                        tags: attribute.tags,
                        context_fallback,
                        context_editable,
                        readonly: attribute.readonly,
                        lock_when_referenced: attribute.lock_when_referenced,
                        owned_records: None,
                        generated: None,
                        balance: None,
                        target_scope: None,
                        picker_filter: Vec::new(),
                    }))
                }
                _ => return Err(BlueprintError::InvalidAttributeDeclaration(attribute.code)),
            },
        );
    }

    validate_unique_keys(&raw.unique_keys, &raw.kind, &codes)?;
    crate::movements::validate_movement_declarations(&raw.movements, &raw.kind, &codes)?;

    let definition = BlueprintDefinition {
        format_version: raw.format_version,
        code: raw.code,
        name: raw.name,
        description: raw.description,
        kind: raw.kind,
        includes: raw.includes,
        views: raw.views,
        record_schema,
        publication: raw.publication,
        connector_jobs: raw.connector_jobs,
        embedded_rules: raw.rules.is_some(),
        unique_keys: raw.unique_keys,
        movements: raw.movements,
        duplicate: raw.duplicate,
        attributes,
    };
    crate::lexicon_text::validate_lexicon_references(&definition)?;
    Ok(definition)
}

impl RawAttributeDeclaration {
    /// Whether the declaration sets target blueprints or a hierarchy, which
    /// only local relationship attributes may declare.
    fn declares_relationship_targets(&self) -> bool {
        self.target_blueprint.is_some()
            || !self.target_blueprints.is_empty()
            || self.acyclic.is_some()
            || self.tree.is_some()
    }

    /// Whether the declaration sets options only a local attribute may have:
    /// a generated value, a balance, a target scope or owned records.
    fn declares_local_only_options(&self) -> bool {
        self.blueprint.is_some()
            || self.back_link.is_some()
            || self.generated.is_some()
            || self.balance.is_some()
            || self.target_scope.is_some()
            || !self.picker_filter.is_empty()
            || self.default_from.is_some()
    }
}

/// Reads `blueprint` and `back_link`, which only an `owned_records`
/// attribute of a record blueprint declares and which it must. Such an
/// attribute holds no value, so it takes none of the options that shape or
/// guard one; the compiler checks the rest once the blueprint is known.
fn parse_owned_records(
    attribute: &RawAttributeDeclaration,
    value_type: ValueType,
    kind: &BlueprintKind,
) -> Result<Option<OwnedRecords>, BlueprintError> {
    let invalid = |message: &str| BlueprintError::InvalidOwnedRecords {
        code: attribute.code.clone(),
        message: message.to_owned(),
    };
    if value_type != ValueType::OwnedRecords {
        if attribute.blueprint.is_some() || attribute.back_link.is_some() {
            return Err(invalid(
                "only owned_records attributes declare blueprint and back_link",
            ));
        }
        return Ok(None);
    }
    if *kind != BlueprintKind::Record {
        return Err(invalid("only record blueprints declare owned_records"));
    }
    let (Some(blueprint), Some(back_link)) = (&attribute.blueprint, &attribute.back_link) else {
        return Err(invalid("owned_records requires blueprint and back_link"));
    };
    validate_code(blueprint, "attribute blueprint")?;
    validate_code(back_link, "attribute back_link")?;
    if attribute.value_schema.is_some()
        || attribute.default_value.is_some()
        || attribute.default_from.is_some()
        || attribute.cardinality.is_some()
        || attribute.readonly
        || attribute.lock_when_referenced
        || attribute.generated.is_some()
        || attribute.balance.is_some()
        || attribute.target_scope.is_some()
        || !attribute.picker_filter.is_empty()
    {
        return Err(invalid(
            "owned_records holds no value, so it takes no value_schema, default, cardinality, readonly, lock, generated value, balance or picker options",
        ));
    }
    Ok(Some(OwnedRecords {
        blueprint: blueprint.clone(),
        back_link: back_link.clone(),
    }))
}

/// What a `default_from` cannot be combined with.
struct DefaultFromConflicts<'a> {
    value_type: ValueType,
    kind: &'a BlueprintKind,
    default_value: bool,
    generated: bool,
    balance: bool,
    status_or_assignment: bool,
}

/// Validates the local shape of `default_from`: a scalar attribute of a
/// record blueprint, and a path of one to [`MAX_RELATIONSHIP_HOPS`]
/// relationships and a leaf, each a code. The compiler checks the first hop
/// against the blueprint's attributes and saving resolves the rest.
fn parse_default_from(
    code: &str,
    default_from: Option<String>,
    conflicts: DefaultFromConflicts<'_>,
) -> Result<Option<String>, BlueprintError> {
    let Some(path) = default_from else {
        return Ok(None);
    };
    let invalid = |message: &str| BlueprintError::InvalidDefaultFrom {
        code: code.to_owned(),
        message: message.to_owned(),
    };
    if *conflicts.kind != BlueprintKind::Record {
        return Err(invalid(
            "only record blueprints can default values from related records",
        ));
    }
    if matches!(
        conflicts.value_type,
        ValueType::Relationship | ValueType::File
    ) {
        return Err(invalid(
            "only scalar attributes can default from a related record",
        ));
    }
    if conflicts.default_value {
        return Err(invalid("it cannot be combined with default_value"));
    }
    if conflicts.generated || conflicts.balance {
        return Err(invalid(
            "a generated value or balance cannot have a default",
        ));
    }
    if conflicts.status_or_assignment {
        return Err(invalid(
            "a status or an assignment cannot default from a related record",
        ));
    }
    let parts: Vec<&str> = path.split('.').collect();
    if parts.len() < 2
        || parts.len() > MAX_RELATIONSHIP_HOPS + 1
        || parts.iter().any(|part| !is_valid_code(part))
    {
        return Err(invalid(&format!(
            "'{path}' must be one to {MAX_RELATIONSHIP_HOPS} relationships and an attribute, such as item.sale_price_net"
        )));
    }
    Ok(Some(path))
}

/// Whether a value schema makes the attribute a status or a user or team
/// assignment.
fn is_status_or_assignment(schema: &serde_json::Value) -> bool {
    schema
        .get(attricat_validation::status::STATUS_KEY)
        .is_some()
        || schema
            .get(attricat_validation::principal::PRINCIPAL_KEY)
            .is_some()
}

/// Normalizes `target_blueprint`/`target_blueprints` into the single-target
/// field (kept for single-target consumers) and the complete allowed set.
fn parse_relationship_targets(
    attribute: &RawAttributeDeclaration,
) -> Result<(Option<String>, Vec<String>), BlueprintError> {
    let invalid = |message: &str| BlueprintError::InvalidTargetBlueprints {
        code: attribute.code.clone(),
        message: message.to_owned(),
    };
    if attribute.target_blueprint.is_some() && !attribute.target_blueprints.is_empty() {
        return Err(invalid(
            "declare either target_blueprint or target_blueprints, not both",
        ));
    }
    if let Some(target) = &attribute.target_blueprint {
        validate_code(target, "attribute target_blueprint")?;
        return Ok((Some(target.clone()), vec![target.clone()]));
    }
    let mut seen = HashSet::new();
    for target in &attribute.target_blueprints {
        validate_code(target, "attribute target_blueprints")?;
        if !seen.insert(target.as_str()) {
            return Err(invalid(&format!("'{target}' is listed more than once")));
        }
    }
    Ok(match attribute.target_blueprints.as_slice() {
        [] => (None, Vec::new()),
        [single] => (Some(single.clone()), vec![single.clone()]),
        targets => (None, targets.to_vec()),
    })
}

fn parse_relationship_hierarchy(
    attribute: &RawAttributeDeclaration,
    blueprint_code: &str,
    kind: &BlueprintKind,
    targets: &[String],
) -> Result<Option<String>, BlueprintError> {
    let invalid = |message: &str| BlueprintError::InvalidRelationshipHierarchy {
        code: attribute.code.clone(),
        message: message.to_owned(),
    };
    let hierarchy = match (attribute.acyclic, attribute.tree) {
        (_, Some(true)) if attribute.acyclic == Some(false) => {
            return Err(invalid("a tree is always acyclic; remove acyclic = false"));
        }
        (_, Some(true)) => "tree",
        (Some(true), _) => "acyclic",
        _ => return Ok(None),
    };
    // Cycle checks follow direct default-context edges. Contextual overrides
    // would let inherited values combine into a cycle no single write closes.
    if attribute.context_editable != ContextEditable::Default.as_str() {
        return Err(invalid(
            "hierarchies are shared by every context; set context_editable = \"default\"",
        ));
    }
    if *kind == BlueprintKind::Record
        && !targets.is_empty()
        && !targets.iter().any(|target| target == blueprint_code)
    {
        return Err(invalid(&format!(
            "a hierarchy must be able to target its own blueprint '{blueprint_code}'"
        )));
    }
    Ok(Some(hierarchy.to_owned()))
}

fn validate_unique_keys(
    keys: &[UniqueKeyDefinition],
    kind: &BlueprintKind,
    attribute_codes: &HashSet<String>,
) -> Result<(), BlueprintError> {
    let mut key_codes = HashSet::new();
    for key in keys {
        let invalid = |message: String| BlueprintError::InvalidUniqueKey {
            key: key.code.clone(),
            message,
        };
        validate_code(&key.code, "unique key code")?;
        if *kind != BlueprintKind::Record {
            return Err(invalid(
                "only record blueprints can define unique keys".into(),
            ));
        }
        if !key_codes.insert(key.code.as_str()) {
            return Err(invalid("the key code is duplicated".into()));
        }
        if key.attributes.is_empty() || key.attributes.len() > MAX_UNIQUE_KEY_ATTRIBUTES {
            return Err(invalid(format!(
                "a key combines 1 to {MAX_UNIQUE_KEY_ATTRIBUTES} attributes"
            )));
        }
        let mut seen = HashSet::new();
        for attribute in &key.attributes {
            if !attribute_codes.contains(attribute) {
                return Err(invalid(format!("unknown attribute '{attribute}'")));
            }
            if !seen.insert(attribute.as_str()) {
                return Err(invalid(format!("attribute '{attribute}' is listed twice")));
            }
        }
        if !UNIQUE_KEY_SCOPES.contains(&key.scope.as_str()) {
            return Err(invalid(format!("unsupported scope '{}'", key.scope)));
        }
    }
    Ok(())
}

/// Validates `generated` on a local attribute. Counters belong to a record
/// family, and a generated value is the only value the attribute ever has,
/// so mixins, defaults, statuses and assignments cannot be combined with it.
fn parse_generated(
    code: &str,
    generated: Option<RawGeneratedValue>,
    value_type: ValueType,
    kind: &BlueprintKind,
    has_default_value: bool,
    value_schema: Option<&serde_json::Value>,
) -> Result<Option<GeneratedValue>, BlueprintError> {
    let Some(generated) = generated else {
        return Ok(None);
    };
    let invalid = |message: String| BlueprintError::InvalidGeneratedAttribute {
        code: code.to_owned(),
        message,
    };
    if *kind != BlueprintKind::Record {
        return Err(invalid("only record blueprints can generate values".into()));
    }
    if has_default_value {
        return Err(invalid(
            "a generated attribute cannot have a default_value".into(),
        ));
    }
    if value_schema.is_some_and(is_status_or_assignment) {
        return Err(invalid(
            "a generated attribute cannot be a status or an assignment".into(),
        ));
    }
    GeneratedValue::new(
        value_type,
        generated.format,
        generated.start,
        generated.reset.as_deref(),
        generated.time_zone,
    )
    .map(Some)
    .map_err(invalid)
}

/// Validates `balance` on a local attribute. Only movements write a balance,
/// starting from zero, so mixins, defaults, statuses and assignments cannot
/// be combined with it.
fn parse_balance(
    code: &str,
    balance: Option<RawBalance>,
    value_type: ValueType,
    kind: &BlueprintKind,
    has_default_value: bool,
    value_schema: Option<&serde_json::Value>,
) -> Result<Option<crate::BalancePolicy>, BlueprintError> {
    let Some(balance) = balance else {
        return Ok(None);
    };
    let invalid = |message: String| BlueprintError::InvalidBalanceAttribute {
        code: code.to_owned(),
        message,
    };
    if *kind != BlueprintKind::Record {
        return Err(invalid(
            "only record blueprints can declare balances".into(),
        ));
    }
    if has_default_value {
        return Err(invalid(
            "a balance starts at zero and cannot have a default_value".into(),
        ));
    }
    if value_schema.is_some_and(is_status_or_assignment) {
        return Err(invalid(
            "a balance cannot be a status or an assignment".into(),
        ));
    }
    crate::BalancePolicy::new(value_type, balance.min.as_ref(), balance.reserved)
        .map(Some)
        .map_err(invalid)
}

fn parse_file_policy(
    attribute: &RawAttributeDeclaration,
    code: &str,
) -> Result<FilePolicy, BlueprintError> {
    let cardinality = attribute
        .cardinality
        .as_deref()
        .map_or(Some(Cardinality::One), Cardinality::parse)
        .ok_or_else(|| BlueprintError::InvalidFilePolicy(code.to_owned()))?;
    let ordered = attribute
        .ordered
        .unwrap_or(cardinality == Cardinality::Many);
    if cardinality == Cardinality::One && ordered {
        return Err(BlueprintError::InvalidFilePolicy(code.to_owned()));
    }
    let validate_unique_non_empty = |values: &[String]| {
        let mut seen = HashSet::new();
        values
            .iter()
            .all(|value| !value.trim().is_empty() && seen.insert(value))
    };
    if !validate_unique_non_empty(&attribute.allowed_mime_groups)
        || !validate_unique_non_empty(&attribute.allowed_extensions)
        || !validate_unique_non_empty(&attribute.purposes)
        || attribute.max_bytes == Some(0)
        || attribute.allowed_extensions.iter().any(|extension| {
            let normalized = extension.trim_start_matches('.');
            normalized.is_empty()
                || !normalized
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
        || attribute
            .purposes
            .iter()
            .any(|purpose| !is_valid_code(purpose))
    {
        return Err(BlueprintError::InvalidFilePolicy(code.to_owned()));
    }
    Ok(FilePolicy {
        cardinality,
        ordered,
        allowed_mime_groups: attribute.allowed_mime_groups.clone(),
        allowed_extensions: attribute.allowed_extensions.clone(),
        max_bytes: attribute.max_bytes,
        purposes: attribute.purposes.clone(),
        image_only: attribute.image_only.unwrap_or(false),
    })
}

fn parse_json_value(
    source: Option<String>,
    field: &str,
) -> Result<Option<serde_json::Value>, BlueprintError> {
    source
        .map(|source| {
            serde_json::from_str(&source).map_err(|error| BlueprintError::InvalidJsonSchema {
                field: field.to_owned(),
                message: error.to_string(),
            })
        })
        .transpose()
}

fn parse_json_schema(
    source: Option<String>,
    field: &str,
) -> Result<Option<serde_json::Value>, BlueprintError> {
    let Some(source) = source else {
        return Ok(None);
    };
    let schema =
        serde_json::from_str(&source).map_err(|error| BlueprintError::InvalidJsonSchema {
            field: field.to_owned(),
            message: error.to_string(),
        })?;
    validate_json_schema_definition(&schema).map_err(|message| {
        BlueprintError::InvalidJsonSchema {
            field: field.to_owned(),
            message,
        }
    })?;
    Ok(Some(schema))
}

pub(crate) fn validate_code(value: &str, field: &'static str) -> Result<(), BlueprintError> {
    if !is_valid_code(value) {
        return Err(BlueprintError::InvalidCode { field });
    }
    Ok(())
}

fn validate_non_empty(value: &str, field: &'static str) -> Result<(), BlueprintError> {
    if value.trim().is_empty() {
        return Err(BlueprintError::EmptyField(field));
    }
    Ok(())
}

fn validate_description(value: &str, field: &'static str) -> Result<(), BlueprintError> {
    validate_non_empty(value, field)?;
    if value.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(BlueprintError::FieldTooLong {
            field,
            max: MAX_DESCRIPTION_CHARS,
        });
    }
    Ok(())
}

fn parse_selection(code: &str, source: &str) -> Result<(String, String), BlueprintError> {
    let Some((include_alias, attribute_code)) = source.split_once('.') else {
        return Err(BlueprintError::InvalidSelection {
            code: code.to_owned(),
            selection: source.to_owned(),
        });
    };
    if include_alias.is_empty() || attribute_code.is_empty() || attribute_code.contains('.') {
        return Err(BlueprintError::InvalidSelection {
            code: code.to_owned(),
            selection: source.to_owned(),
        });
    }
    if code != attribute_code {
        return Err(BlueprintError::InvalidSelection {
            code: code.to_owned(),
            selection: source.to_owned(),
        });
    }

    Ok((include_alias.to_owned(), attribute_code.to_owned()))
}
