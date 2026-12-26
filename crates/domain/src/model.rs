use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

mod automation;
mod health;
mod migration;
mod previews;
mod record_batches;
mod record_imports;
mod search;

pub use automation::{
    CreateManualRuleRun, CreateManualWorkflowRun, CreateRule, CreateWorkflow, EnableRule,
    RevisionNotApplicable, Rule, RuleDetails, RuleDryRunFailure, RuleFinding, RuleRevision,
    RuleRun, RuleRunDetails, UpdateRule, Workflow,
};
pub use health::{
    BlueprintHealth, CompletenessHealth, ContextHealth, DataHealthSummary, FreshnessBand,
    RelationshipHealth, StorageHealth,
};
pub use migration::{
    AdvanceGeneratedSequence, BlueprintMigrationBatch, BlueprintMigrationBatchStatus,
    BlueprintMigrationBlocker, BlueprintMigrationImpact, BlueprintMigrationRemovalPolicy,
    GeneratedSequence, GeneratedSequenceAdvance, MigrateRecordRequest, MigrationIssue,
    MigrationIssueKind, RecordMigrationPreview, StartBlueprintMigrationBatchRequest,
};
pub use previews::{
    IncomingRelationshipField, IncomingRelationshipItem, IncomingRelationshipSelector,
    IncomingRelationshipsPage, IncomingRelationshipsRequest, RecordHierarchyItem,
    RecordHierarchyResponse, RecordIdentity, RecordLabel, RecordPreview, RecordPreviewPage,
    RecordPreviewResponse, RelatedRecordPreview, ResolvedRecordPreviewResponse, TableLink,
};
pub use record_batches::{
    MAX_RECORD_BATCH_OPERATIONS, MAX_RECORD_BATCH_VALUES, RecordBatchOperation,
    RecordBatchOperationResult, RecordBatchRequest, RecordBatchResponse,
};
pub use record_imports::{
    CSV_CONTEXT_SEPARATOR, CSV_MULTI_VALUE_SEPARATOR, CsvSeparator, MAX_CSV_EXPORT_ROWS,
    MAX_CSV_IMPORT_BYTES, MAX_CSV_IMPORT_COLUMNS, MAX_CSV_IMPORT_ROWS,
    MAX_RECORD_IMPORT_FILE_NAME_CHARS, MAX_RECORD_IMPORT_ISSUES, PreviewRecordImportRequest,
    RECORD_IMPORT_LIST_LIMIT, RECORD_IMPORT_SAMPLE_ROWS, RecordImport, RecordImportAttributeOption,
    RecordImportColumn, RecordImportFailure, RecordImportFileColumn, RecordImportIssue,
    RecordImportKeyOption, RecordImportMapping, RecordImportOptions, RecordImportPhase,
    RecordImportPreview, RecordImportStatus, RelationshipMatch,
};
pub use search::{
    ExportStatusFilter, RecordSearchResponse, RelationshipFilter, RelationshipTreeFacetChildItem,
    RelationshipTreeFacetChildrenRequest, RelationshipTreeFacetChildrenResponse,
    RelationshipTreeFacetRequest, SearchBlueprint, SearchFilter, SearchPage, SearchRecordsRequest,
    SearchResultVersionScope, SearchSort, SystemTagCount, SystemTagFacetRequest,
    SystemTagFacetResponse,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Workspace {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub bootstrap_owner_email: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Blueprint {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub code: String,
    pub name: String,
    pub kind: String,
    pub version: i64,
    pub includes: Value,
    pub views: Value,
    pub record_schema: Option<Value>,
    pub status: crate::states::RevisionStatus,
    pub published_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub definition: String,
    pub definition_hash: String,
    /// The revision's compiled `movements`; see
    /// `attricat_blueprint::MovementDefinition`. Empty for most blueprints.
    #[serde(default = "empty_json_array")]
    pub movements: Value,
    /// The revision's `duplicate` policy; see
    /// `attricat_blueprint::DuplicatePolicy`. `None`: its records cannot be
    /// duplicated.
    #[serde(default)]
    pub duplicate: Option<Value>,
}

/// A blueprint's current revision as blueprint lists show it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct BlueprintListing {
    #[serde(flatten)]
    pub blueprint: Blueprint,
    /// When the blueprint was archived. An archived blueprint is offered
    /// neither for new records nor as a choice; its records keep working.
    pub archived_at: Option<DateTime<Utc>>,
}

fn empty_json_array() -> Value {
    Value::Array(Vec::new())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Attribute {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub code: String,
    /// Human-readable label; clients fall back to the humanized code.
    pub name: Option<String>,
    /// What the attribute holds, from its revision's definition. Filled in
    /// when the revision is read; it is not stored with the attribute.
    #[serde(default)]
    pub description: Option<String>,
    pub value_type: crate::value_type::ValueType,
    pub value_schema: Option<Value>,
    /// Immutable provider/type/release metadata for extension-defined types.
    pub extension_type: Option<Value>,
    pub default_value: Option<Value>,
    /// A relationship path (`item.sale_price_net`) whose leaf value core
    /// copies into this attribute while it is empty, when the path's first
    /// relationship gains a target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_from: Option<String>,
    pub file_policy: Option<Value>,
    /// The single allowed target blueprint, if exactly one is allowed.
    pub target_blueprint_code: Option<String>,
    /// Every allowed target blueprint; empty means any record blueprint.
    pub target_blueprint_codes: Vec<String>,
    pub cardinality: Option<crate::attribute_options::Cardinality>,
    pub target_cardinality: Option<crate::attribute_options::Cardinality>,
    /// `acyclic` or `tree` for self-referencing relationships.
    pub hierarchy: Option<String>,
    pub tags: Value,
    pub context_fallback: crate::attribute_options::ContextFallback,
    pub context_editable: crate::attribute_options::ContextEditable,
    pub readonly: bool,
    /// Core refuses changes to the value once another record links to the
    /// record that holds it.
    #[serde(default)]
    pub lock_when_referenced: bool,
    /// For an `owned_records` attribute, the blueprint whose records are
    /// part of this one, such as the order line blueprint of an order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_blueprint_code: Option<String>,
    /// For an `owned_records` attribute, the relationship of
    /// `owned_blueprint_code` that links each owned record to this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_link: Option<String>,
    /// How core numbers the attribute on record creation; see
    /// `attricat_blueprint::GeneratedValue`. Clients cannot write it.
    pub generated: Option<Value>,
    /// The lowest value movements may leave on a balance; see
    /// `attricat_blueprint::BalancePolicy`. Only movements write a balance.
    #[serde(default)]
    pub balance: Option<Value>,
    /// The record picker offers only targets whose `attribute` links to the
    /// record this record's `equals` links to; see
    /// `attricat_blueprint::TargetScope`.
    #[serde(default)]
    pub target_scope: Option<Value>,
    /// Conditions on the targets the record picker offers, written like
    /// record search filters; see `attricat_blueprint::PickerFilter`. Saved
    /// links are not checked against them.
    #[serde(default)]
    pub picker_filter: Option<Value>,
    pub position: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

impl Attribute {
    /// The blueprints a relationship links to: its single target, or else
    /// every allowed target (empty for any record blueprint).
    pub fn declared_target_codes(&self) -> Vec<String> {
        declared_target_codes(
            self.target_blueprint_code.as_ref(),
            &self.target_blueprint_codes,
        )
    }
}

/// The blueprints a relationship links to, from its single target and its
/// list of allowed targets: the single target when it has one, else the list
/// (empty for any record blueprint).
pub fn declared_target_codes(single: Option<&String>, allowed: &[String]) -> Vec<String> {
    match single {
        Some(code) => vec![code.clone()],
        None => allowed.to_vec(),
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ReusableAttribute {
    pub id: Uuid,
    pub definition_id: Uuid,
    pub namespace: String,
    pub code: String,
    pub name: String,
    pub version: i64,
    pub value_type: crate::value_type::ValueType,
    pub value_schema: Option<Value>,
    pub default_value: Option<Value>,
    pub file_policy: Option<Value>,
    pub target_blueprint_code: Option<String>,
    pub cardinality: Option<crate::attribute_options::Cardinality>,
    pub target_cardinality: Option<crate::attribute_options::Cardinality>,
    pub tags: Value,
    pub context_fallback: crate::attribute_options::ContextFallback,
    pub context_editable: crate::attribute_options::ContextEditable,
    pub readonly: bool,
    pub searchable: bool,
    pub facetable: bool,
    pub status: crate::states::RevisionStatus,
    pub published_at: Option<DateTime<Utc>>,
    pub definition: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateReusableAttribute {
    pub definition: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateReusableAttributeGroup {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub position: i64,
    /// Members as `namespace:code`.
    pub reusable_attribute_codes: Vec<String>,
}

/// Fields left out keep their value. A group's code cannot change.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateReusableAttributeGroup {
    pub name: Option<String>,
    pub position: Option<i64>,
    /// Replaces the members, as `namespace:code`.
    pub reusable_attribute_codes: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AttachReusableAttribute {
    pub reusable_attribute_revision_id: Uuid,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct ReusableAttributeGroup {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub position: i64,
    #[serde(default)]
    pub reusable_attribute_codes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordReusableAttribute {
    pub attachment_id: Uuid,
    pub attribute_id: Uuid,
    pub definition_id: Uuid,
    pub revision_id: Uuid,
    pub namespace: String,
    pub code: String,
    pub name: String,
    pub version: i64,
    pub value_type: crate::value_type::ValueType,
    pub value_schema: Option<Value>,
    pub default_value: Option<Value>,
    pub file_policy: Option<Value>,
    pub target_blueprint_code: Option<String>,
    pub cardinality: Option<crate::attribute_options::Cardinality>,
    pub target_cardinality: Option<crate::attribute_options::Cardinality>,
    pub tags: Value,
    pub context_fallback: crate::attribute_options::ContextFallback,
    pub context_editable: crate::attribute_options::ContextEditable,
    pub readonly: bool,
    pub searchable: bool,
    pub facetable: bool,
    pub position: i64,
}

/// The records of one blueprint that a duplicate copies along with the
/// record they are part of (its `owned_records`), at any depth.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct OwnedRecordCount {
    pub blueprint_code: String,
    /// The blueprint's name; may contain lexicon references.
    pub blueprint_name: String,
    pub count: usize,
}

/// A duplicate's copy of a record, and what it copied with it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct DuplicatedRecord {
    #[serde(flatten)]
    pub record: Record,
    /// Copied owned records per blueprint, in the order first copied.
    pub owned_records: Vec<OwnedRecordCount>,
}

/// What duplicating a record would copy along with it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct DuplicatePreview {
    pub owned_records: Vec<OwnedRecordCount>,
    /// Codes of the unique key attributes the record schema requires that
    /// the copy leaves out, in code order: a duplicate must supply them in
    /// its `values`.
    pub required_values: Vec<String>,
}

/// Values a duplicate gives its copy in place of the unique key values it
/// leaves out, such as a new SKU.
#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DuplicateRecordRequest {
    /// Default-context values of the record's unique key attributes, shaped
    /// as in a create.
    #[serde(default)]
    pub values: Vec<NewAttributeValue>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Record {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub projections: Value,
    pub system_tags: Vec<String>,
    pub system_metadata: Value,
    pub is_sample: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    /// The sequence of the latest event that changed what the record exports.
    /// Present only where a read selects it (extension reads and pages).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_revision: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct AttributeContext {
    pub id: Uuid,
    pub code: String,
    pub data: Value,
    pub parent_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct AttributeValue {
    pub id: Uuid,
    pub record_id: Uuid,
    pub attribute_id: Uuid,
    pub value: Value,
    pub relationship_target_record_id: Option<Uuid>,
    pub active: bool,
    pub context_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct AttributeValueHistory {
    pub id: Uuid,
    pub record_id: Uuid,
    pub attribute_id: Uuid,
    pub value: Value,
    pub relationship_target_record_id: Option<Uuid>,
    pub active: bool,
    pub context_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub archived_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct PublicationChannel {
    pub context_id: Uuid,
    pub context_code: String,
    pub enabled: bool,
    /// Codes of enabled rules that must pass before publication.
    pub required_rule_codes: Vec<String>,
    /// Whether the record schema and blueprint checks must pass in this context.
    pub require_valid_record: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct RecordPublicationStatus {
    pub context_id: Uuid,
    pub context_code: String,
    pub status: String,
    pub published_at: Option<DateTime<Utc>>,
    pub published_by_user_id: Option<Uuid>,
    /// The publisher's name or, without one, email, for people to read.
    pub published_by_name: Option<String>,
    /// Why the approval ended, when the record was published here before:
    /// `manual`, `record_changed`, `checks_failed` or `context_changed`.
    /// After `record_changed` and `context_changed` it can still be
    /// unpublished, since a destination may show the last approved version.
    pub withdrawn_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicationContextRequest {
    pub context_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct BlueprintRecordPublicationSummary {
    pub record_count: i64,
    pub channel_count: i64,
    pub publication_count: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePublicationChannel {
    pub enabled: bool,
    /// Replaces the required rule codes. Omit to keep them.
    #[serde(default)]
    pub required_rule_codes: Option<Vec<String>>,
    /// Omit to keep the current setting.
    #[serde(default)]
    pub require_valid_record: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct RecordAuditChange {
    pub audit_event_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub actor_user_id: Option<Uuid>,
    pub actor_display_name: Option<String>,
    pub actor_email: Option<String>,
    /// The actor's ready avatar in this workspace.
    #[serde(default)]
    pub actor_avatar_file_id: Option<Uuid>,
    pub executor_type: String,
    pub agent_run_id: Option<Uuid>,
    pub approval_decision: Option<String>,
    pub approved_by_user_id: Option<Uuid>,
    pub approved_by_display_name: Option<String>,
    #[serde(default)]
    pub approved_by_avatar_file_id: Option<Uuid>,
    pub attribute_id: Uuid,
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
    pub context_code: Option<String>,
    pub change_kind: String,
    pub before_value: Option<Value>,
    pub after_value: Option<Value>,
    /// `default_from` when core copied the value from a related record;
    /// absent when the writer supplied it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Files this change names that are no longer stored. History doesn't keep
    /// a file alive, so these IDs lead nowhere.
    pub deleted_file_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBlueprint {
    pub definition: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAttributeContext {
    pub code: String,
    pub data: Value,
    pub parent_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateAttributeContext {
    pub parent_id: Uuid,
    pub data: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewAttributeValue {
    Scalar {
        attribute_id: Option<Uuid>,
        attribute_code: Option<String>,
        context_id: Option<Uuid>,
        value: Value,
    },
    Relationship {
        attribute_id: Option<Uuid>,
        attribute_code: Option<String>,
        context_id: Option<Uuid>,
        target_record_id: Uuid,
    },
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppendAttributeValues {
    pub expected_updated_at: Option<DateTime<Utc>>,
    pub values: Vec<NewAttributeValue>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelationshipMutation {
    pub relationships: Vec<RelationshipTargets>,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelationshipTargets {
    pub attribute_id: Option<Uuid>,
    pub attribute_code: Option<String>,
    pub context_id: Option<Uuid>,
    pub target_record_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AttributeValueSelector {
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct BlueprintWithAttributes {
    pub blueprint: Blueprint,
    pub attributes: Vec<Attribute>,
    #[serde(default)]
    pub table_path_attributes: Vec<TablePathAttribute>,
    /// The published blueprint whose records this blueprint's records are
    /// part of, such as the document of a document line. Such records are
    /// created with their owner, not on their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<BlueprintOwner>,
}

/// An `owned_records` attribute of another published blueprint that owns a
/// blueprint's records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BlueprintOwner {
    /// The owner blueprint's code.
    pub blueprint: String,
    /// Its `owned_records` attribute.
    pub attribute: String,
    /// The owned blueprint's relationship back to the owner.
    pub back_link: String,
}

/// A newly published blueprint revision with the enabled rules it no longer
/// fits, and the other blueprints' record pickers it no longer fits.
/// Publishing is never refused for them; the rules skip the revision's
/// records, and those pickers fail until their blueprints are fixed.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct PublishedBlueprint {
    #[serde(flatten)]
    pub blueprint: BlueprintWithAttributes,
    pub rule_warnings: Vec<RuleWarning>,
    pub reference_warnings: Vec<ReferenceWarning>,
}

/// The setting of a relationship that names attributes of its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetReferenceSetting {
    PickerFilter,
    TargetScope,
}

/// A relationship of a published blueprint whose `picker_filter` or
/// `target_scope` names what the newly published target revision no longer
/// has, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ReferenceWarning {
    pub blueprint_id: Uuid,
    pub blueprint_code: String,
    pub blueprint_name: String,
    pub attribute_code: String,
    pub setting: TargetReferenceSetting,
    pub message: String,
}

/// An enabled rule that does not apply to a blueprint revision, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct RuleWarning {
    pub rule_id: Uuid,
    pub code: String,
    pub name: String,
    pub reason: crate::states::RuleInapplicability,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TablePathAttribute {
    pub code: String,
    pub value_type: crate::value_type::ValueType,
    pub sortable: bool,
    /// For a path through a relationship to several blueprints, the ones that
    /// declare the leaf when not all of them do; others show no value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_on: Option<Vec<String>>,
    /// For a path through relationships, the leaf attribute's name and, when
    /// a single blueprint declares it, that blueprint's name, so its column
    /// reads like "Category: Name" rather than the path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRecordFormRequest {
    pub blueprint: SearchBlueprint,
    #[serde(default)]
    pub values: Vec<NewAttributeValue>,
    /// Files staged for the blueprint's file attributes by the caller, which
    /// the create claims and links before validating the new record.
    #[serde(default)]
    pub files: Vec<NewFileAttributeValue>,
    #[serde(default)]
    pub system_tags: Vec<String>,
    #[serde(default = "empty_json_object")]
    pub system_metadata: Value,
}

/// The ordered files of one file attribute in one context (the default
/// context when omitted), written as a single value.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewFileAttributeValue {
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
    pub file_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateRecordFormRequest {
    pub expected_updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub values: Vec<NewAttributeValue>,
    #[serde(default)]
    pub relationships: Vec<RelationshipTargets>,
    #[serde(default)]
    pub remove_values: Vec<AttributeValueSelector>,
    /// Omitted fields retain their existing values; use [] or {} to clear.
    pub system_tags: Option<Vec<String>>,
    pub system_metadata: Option<Value>,
}

/// An incremental change to a record's system tags and metadata, applied to
/// its current state: tag removals, then additions, then metadata sets and key
/// removals. Agent tools, workflow actions and extension annotations all
/// describe annotation edits with it. Setting a key replaces that key's whole
/// JSON value; JSON `null` is a valid value, so removals are listed separately.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SystemAnnotationPatch {
    #[serde(default)]
    pub add_tags: Vec<String>,
    #[serde(default)]
    pub remove_tags: Vec<String>,
    #[serde(default)]
    pub set_metadata: BTreeMap<String, Value>,
    #[serde(default)]
    pub remove_metadata: Vec<String>,
}

impl SystemAnnotationPatch {
    pub fn changes_tags(&self) -> bool {
        !self.add_tags.is_empty() || !self.remove_tags.is_empty()
    }

    pub fn changes_metadata(&self) -> bool {
        !self.set_metadata.is_empty() || !self.remove_metadata.is_empty()
    }

    /// Add, remove, set and delete operations in the patch.
    pub fn operations(&self) -> usize {
        self.add_tags.len()
            + self.remove_tags.len()
            + self.set_metadata.len()
            + self.remove_metadata.len()
    }
}

fn empty_json_object() -> Value {
    Value::Object(Default::default())
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FormAttributeValue {
    Scalar {
        attribute_code: String,
        context_id: Option<Uuid>,
        value: Value,
    },
    Relationship {
        attribute_code: String,
        context_id: Option<Uuid>,
        target_record_id: Uuid,
    },
    File {
        attribute_code: String,
        context_id: Option<Uuid>,
        files: Vec<FileMetadata>,
    },
}

/// A value an attribute's `default_from` would copy from a chosen
/// relationship target.
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct DefaultValuePreview {
    pub attribute_code: String,
    pub value: Value,
}

/// Public metadata for a file attached to a record attribute.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct FileMetadata {
    pub id: Uuid,
    pub filename: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub sha256: String,
    pub status: crate::states::FileStatus,
    pub variants: Vec<FileVariantMetadata>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct FileVariantMetadata {
    pub kind: String,
    pub mime_type: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub byte_size: i64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordFormResponse {
    pub can_write: bool,
    pub record: Record,
    pub blueprint: BlueprintWithAttributes,
    pub values: Vec<FormAttributeValue>,
    /// Record-owned, namespace-qualified definitions and their values are kept
    /// separate from blueprint fields so callers cannot accidentally merge the
    /// two namespaces.
    pub reusable_attributes: Vec<RecordReusableAttribute>,
    pub reusable_values: Vec<FormAttributeValue>,
    pub context: Value,
    /// Codes of the blueprint's movements that applied to the record; their
    /// inputs no longer change.
    pub applied_movements: Vec<String>,
    /// Records linking to this one, such as an order's lines, whose
    /// movements this record's status applied: they can no longer be added,
    /// moved or deleted.
    pub settled_lines: Vec<SettledLines>,
    /// Another record links to this one, so its `lock_when_referenced`
    /// attributes no longer change. Read only when the blueprint declares
    /// such an attribute.
    pub referenced: bool,
    /// The records that are part of this one, by `owned_records` attribute
    /// code, nested as deep as they go. Read only when asked for with
    /// `include=owned_records`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_records: Option<BTreeMap<String, Vec<OwnedRecord>>>,
}

/// A record that is part of another, with the records that are part of it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct OwnedRecord {
    pub record: Record,
    /// By `owned_records` attribute code; empty when it owns none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub owned_records: BTreeMap<String, Vec<OwnedRecord>>,
}

/// What a record read may include: `owned_records`, the records that are
/// part of it.
pub const OWNED_RECORDS_INCLUDE: &str = "owned_records";

/// Lines of one blueprint, linking through `relationship`, that are settled.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
pub struct SettledLines {
    pub blueprint: String,
    pub relationship: String,
}

/// One movement that changed a balance of a target record, in the order the
/// target's balances changed.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct MovementLedgerEntry {
    /// Position in the target's history, from 1, gapless and assigned under
    /// the target's row lock.
    pub sequence: i64,
    /// The record whose movement applied, such as a goods receipt line.
    /// Absent, with `record_blueprint` and `movement_code`, when the reader
    /// may not read that record; the amount still counts toward the balance.
    pub record_id: Option<Uuid>,
    /// The code of that record's blueprint.
    pub record_blueprint: Option<String>,
    pub movement_code: Option<String>,
    pub balance: String,
    /// The amount moved, always positive, as an exact decimal string.
    pub amount: String,
    pub direction: crate::attribute_options::MovementDirection,
    pub applied_at: DateTime<Utc>,
}

/// A page of a target's movement history after a sequence.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct MovementLedgerPage {
    pub items: Vec<MovementLedgerEntry>,
    /// The `after` to pass for the next page; absent on the last one.
    pub next_after: Option<i64>,
}

crate::code_enum! {
    /// A revision change that keeps records from following a blueprint to
    /// that revision automatically. Widening changes and changes that do not
    /// affect stored data never block.
    pub enum BlueprintMigrationBlockerKind (UnknownBlueprintMigrationBlockerKind: "blueprint migration blocker") {
        /// The record schema adds a requirement existing records may not meet.
        RecordSchemaNarrowed => "record_schema_narrowed",
        /// Stored values would need rewriting in another type.
        ValueTypeChanged => "value_type_changed",
        /// The value schema may reject stored values.
        ValueSchemaNarrowed => "value_schema_narrowed",
        /// The file policy may reject stored files.
        FilePolicyNarrowed => "file_policy_narrowed",
        /// A relationship no longer allows a target blueprint it allowed.
        RelationshipTargetsNarrowed => "relationship_targets_narrowed",
        /// Fewer targets or files are allowed per record.
        CardinalityNarrowed => "cardinality_narrowed",
        /// Fewer sources are allowed per relationship target.
        TargetCardinalityNarrowed => "target_cardinality_narrowed",
        /// Values stored in other contexts are no longer editable there.
        ContextEditableNarrowed => "context_editable_narrowed",
        /// The attribute gains or changes a generator.
        GeneratedChanged => "generated_changed",
        /// The attribute gains or changes a hierarchy stored links may not
        /// satisfy.
        HierarchyChanged => "hierarchy_changed",
        /// The attribute gains or changes the balance it derives.
        BalanceChanged => "balance_changed",
        /// The attribute gains or changes the extension type that formats
        /// its values.
        ExtensionTypeChanged => "extension_type_changed",
    }
}
