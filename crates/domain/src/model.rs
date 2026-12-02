use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Blueprint {
    pub id: Uuid,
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

fn empty_json_array() -> Value {
    Value::Array(Vec::new())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateReusableAttribute {
    pub definition: String,
}

#[derive(Clone, Debug, Deserialize)]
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
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateReusableAttributeGroup {
    pub name: Option<String>,
    pub position: Option<i64>,
    /// Replaces the members, as `namespace:code`.
    pub reusable_attribute_codes: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachReusableAttribute {
    pub reusable_attribute_revision_id: Uuid,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReusableAttributeGroup {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub position: i64,
    #[serde(default)]
    pub reusable_attribute_codes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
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
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct OwnedRecordCount {
    pub blueprint_code: String,
    /// The blueprint's name; may contain lexicon references.
    pub blueprint_name: String,
    pub count: usize,
}

/// A duplicate's copy of a record, and what it copied with it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DuplicatedRecord {
    #[serde(flatten)]
    pub record: Record,
    /// Copied owned records per blueprint, in the order first copied.
    pub owned_records: Vec<OwnedRecordCount>,
}

/// What duplicating a record would copy along with it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DuplicatePreview {
    pub owned_records: Vec<OwnedRecordCount>,
    /// Codes of the unique key attributes the record schema requires that
    /// the copy leaves out, in code order: a duplicate must supply them in
    /// its `values`.
    pub required_values: Vec<String>,
}

/// Values a duplicate gives its copy in place of the unique key values it
/// leaves out, such as a new SKU.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateRecordRequest {
    /// Default-context values of the record's unique key attributes, shaped
    /// as in a create.
    #[serde(default)]
    pub values: Vec<NewAttributeValue>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AttributeContext {
    pub id: Uuid,
    pub code: String,
    pub data: Value,
    pub parent_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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

#[derive(Clone, Debug, Deserialize, Serialize)]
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

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PublicationChannel {
    pub context_id: Uuid,
    pub context_code: String,
    pub enabled: bool,
    /// Codes of enabled rules that must pass before publication.
    pub required_rule_codes: Vec<String>,
    /// Whether the record schema and blueprint checks must pass in this context.
    pub require_valid_record: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecordPublicationStatus {
    pub context_id: Uuid,
    pub context_code: String,
    pub status: String,
    pub published_at: Option<DateTime<Utc>>,
    pub published_by_user_id: Option<Uuid>,
    /// The publisher's name or, without one, email, for people to read.
    pub published_by_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationContextRequest {
    pub context_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BlueprintRecordPublicationSummary {
    pub record_count: i64,
    pub channel_count: i64,
    pub publication_count: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBlueprint {
    pub definition: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAttributeContext {
    pub code: String,
    pub data: Value,
    pub parent_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateAttributeContext {
    pub parent_id: Uuid,
    pub data: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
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

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppendAttributeValues {
    pub expected_updated_at: Option<DateTime<Utc>>,
    pub values: Vec<NewAttributeValue>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipMutation {
    pub relationships: Vec<RelationshipTargets>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipTargets {
    pub attribute_id: Option<Uuid>,
    pub attribute_code: Option<String>,
    pub context_id: Option<Uuid>,
    pub target_record_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AttributeValueSelector {
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, Serialize)]
pub struct PublishedBlueprint {
    #[serde(flatten)]
    pub blueprint: BlueprintWithAttributes,
    pub rule_warnings: Vec<RuleWarning>,
    pub reference_warnings: Vec<ReferenceWarning>,
}

/// The setting of a relationship that names attributes of its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetReferenceSetting {
    PickerFilter,
    TargetScope,
}

/// A relationship of a published blueprint whose `picker_filter` or
/// `target_scope` names what the newly published target revision no longer
/// has, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReferenceWarning {
    pub blueprint_id: Uuid,
    pub blueprint_code: String,
    pub blueprint_name: String,
    pub attribute_code: String,
    pub setting: TargetReferenceSetting,
    pub message: String,
}

/// An enabled rule that does not apply to a blueprint revision, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuleWarning {
    pub rule_id: Uuid,
    pub code: String,
    pub name: String,
    pub reason: crate::states::RuleInapplicability,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize)]
pub struct RecordPreview {
    pub id: Uuid,
    pub blueprint_version: i64,
    pub schema_outdated: bool,
    pub is_sample: bool,
    /// Agent- and operator-owned tags; they are outside the blueprint data.
    #[serde(default)]
    pub system_tags: Vec<String>,
    #[serde(skip_serializing)]
    pub created_at: DateTime<Utc>,
    /// Omitted when a search excludes previews.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub preview: Value,
    pub display: Value,
    /// Table values keyed by their configured local or relationship path. Direct file
    /// columns contain client-safe file metadata rather than projection values.
    #[serde(default)]
    pub table_values: HashMap<String, Vec<Value>>,
    /// For relationship-path columns with `link: true`, keyed like `table_values`:
    /// each value with the record it was read from. Empty when no column links.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub table_links: HashMap<String, Vec<TableLink>>,
    /// The value of each table column `suffix` path that has one for the
    /// reader, keyed by path. A column shows its first listed path's value.
    /// Empty when no column has a suffix.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub suffix_values: serde_json::Map<String, Value>,
    /// Direct relationship targets required by the current table columns, keyed by relationship
    /// attribute code. Each target is loaded once for the page and carries scalar cache only.
    #[serde(default)]
    pub related: HashMap<String, Vec<RelatedRecordPreview>>,
}

/// A relationship-path table value and the record that holds it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TableLink {
    pub id: Uuid,
    pub value: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelatedRecordPreview {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub is_sample: bool,
    pub relationship_context_id: Uuid,
    pub relationship_context_code: String,
    pub display: Value,
    pub preview: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordPreviewPage {
    pub items: Vec<RecordPreview>,
    pub next_cursor: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IncomingRelationshipSelector {
    pub source_blueprint: String,
    pub field: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IncomingRelationshipsRequest {
    pub relationships: Vec<IncomingRelationshipSelector>,
    pub page: SearchPage,
}

/// A relationship field that currently links some live records to a target,
/// with how many distinct source records it links.
#[derive(Clone, Debug, Serialize)]
pub struct IncomingRelationshipField {
    pub source_blueprint: String,
    pub field: String,
    pub source_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct IncomingRelationshipItem {
    pub id: Uuid,
    pub blueprint_code: String,
    pub blueprint_version: i64,
    pub is_sample: bool,
    pub display: Value,
}

/// Display labels of one record, per context, for naming it in other views.
#[derive(Clone, Debug, Serialize)]
pub struct RecordLabel {
    pub id: Uuid,
    pub blueprint_code: String,
    pub display: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct IncomingRelationshipsPage {
    pub items: Vec<IncomingRelationshipItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordPreviewResponse {
    pub record: RecordIdentity,
    pub context: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolvedRecordPreviewResponse {
    pub record: RecordIdentity,
    pub requested_context: AttributeContext,
    pub values: Value,
    /// Attached definitions are deliberately a second namespace rather than
    /// fields injected into blueprint-controlled layouts.
    pub reusable_attributes: Vec<RecordReusableAttribute>,
    pub reusable_values: Value,
    /// The value of each `suffix` path of the record's layout that has one
    /// for the reader in the requested context, keyed by path. A field shows
    /// its first listed path's value. Empty when the layout has no suffix.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub suffix_values: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordHierarchyItem {
    pub id: Uuid,
    pub display: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordHierarchyResponse {
    pub items: Vec<RecordHierarchyItem>,
    pub paths: Vec<Vec<RecordHierarchyItem>>,
    pub truncated: bool,
    pub multiple_parents: bool,
    pub cycle_detected: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordIdentity {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub is_sample: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRecordsRequest {
    pub blueprint: SearchBlueprint,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub filters: Vec<SearchFilter>,
    /// Filters source records by targets reached through one to three relationship hops.
    #[serde(default)]
    pub relationship_filters: Vec<RelationshipFilter>,
    /// All requested tags must be present. System tags are outside blueprint data.
    #[serde(default)]
    pub system_tags: Vec<String>,
    /// Restrict results to records with this export status at one export
    /// extension's destination.
    #[serde(default)]
    pub export_status: Option<ExportStatusFilter>,
    /// Restrict results by their unresolved rule findings. Requires
    /// `rules.read`.
    #[serde(default)]
    pub data_quality: Option<crate::states::DataQualityFilter>,
    /// Restrict results to records pinned to an older published blueprint revision.
    #[serde(default)]
    pub outdated: bool,
    #[serde(default)]
    pub relationship_tree_facets: Vec<RelationshipTreeFacetRequest>,
    #[serde(default)]
    pub sort: Option<SearchSort>,
    /// Context whose values filters, sorting and table values resolve, with each
    /// attribute's context fallback. Defaults to `default`.
    #[serde(default)]
    pub context_code: Option<String>,
    /// Include a bounded result count. Clients should request this only for the first page.
    #[serde(default)]
    pub include_total: bool,
    /// `false` omits `blueprint` from the response, for later pages of a
    /// client that kept the first page's.
    #[serde(default = "default_true")]
    pub include_blueprint: bool,
    /// `false` omits each item's `preview` and `related` records unless a
    /// table column uses an extension renderer, whose cell context carries
    /// them. Table values and display labels are always returned.
    #[serde(default = "default_true")]
    pub include_previews: bool,
    #[serde(default)]
    pub page: SearchPage,
}

fn default_true() -> bool {
    true
}

/// Records whose export to `extension_id` (and `connection`, or its default
/// destination) has `status`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportStatusFilter {
    pub extension_id: String,
    #[serde(default)]
    pub connection: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipTreeFacetRequest {
    /// Relationship whose targets form the tree, or a dotted path of up to
    /// three relationships, such as `model.brand`, whose last targets do;
    /// each hop of a path needs a single target blueprint and
    /// `cardinality: one`. Omit it to facet the searched blueprint by its
    /// own `hierarchy_field`: a record then matches when it is a selected
    /// node or one of its descendants.
    #[serde(default)]
    pub source_relationship_field: Option<String>,
    #[serde(default)]
    pub hierarchy_field: Option<String>,
    pub context_id: Uuid,
    #[serde(default)]
    pub selected_target_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipTreeFacetChildrenRequest {
    pub blueprint: SearchBlueprint,
    #[serde(default)]
    pub query: Option<String>,
    /// A relationship or relationship path. Omit it to list the blueprint's
    /// own tree; see [`RelationshipTreeFacetRequest`].
    #[serde(default)]
    pub source_relationship_field: Option<String>,
    #[serde(default)]
    pub hierarchy_field: Option<String>,
    pub context_id: Uuid,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub cursor: Option<Uuid>,
    #[serde(default)]
    pub selected_target_ids: Vec<Uuid>,
    /// Nodes of this level to return even when they fall outside the page,
    /// such as the branch leading to a selection. Others are ignored.
    #[serde(default)]
    pub include_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelationshipTreeFacetChildItem {
    pub id: Uuid,
    pub display: String,
    pub count: i64,
    pub has_children: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelationshipTreeFacetChildrenResponse {
    pub items: Vec<RelationshipTreeFacetChildItem>,
    pub selected_items: Vec<RecordHierarchyItem>,
    /// For each selected node, the IDs from a root down to the node itself,
    /// so a client can open and page to the branches that lead to it.
    pub selected_paths: Vec<Vec<Uuid>>,
    pub next_cursor: Option<Uuid>,
}

/// Lists the system tags carried by a blueprint's records, most used first.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemTagFacetRequest {
    pub blueprint: SearchBlueprint,
    /// Only tags starting with this text, ignoring case.
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemTagCount {
    pub tag: String,
    pub count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemTagFacetResponse {
    pub items: Vec<SystemTagCount>,
    /// More tags match than `items` lists.
    pub truncated: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchBlueprint {
    pub code: String,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchFilter {
    pub field: String,
    pub operator: String,
    pub value: Value,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipFilter {
    pub field: String,
    #[serde(default)]
    pub selected_target_ids: Vec<Uuid>,
    /// A [`crate::states::RelationshipMatch`] code; `any` when omitted. Kept
    /// as text so an unknown mode is reported with its own error code.
    #[serde(default, rename = "match")]
    pub match_mode: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSort {
    pub field: String,
    pub direction: String,
    /// Required when sorting publication status; identifies the selected channel.
    #[serde(default)]
    pub context_code: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchPage {
    pub size: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchResultVersionScope {
    Empty,
    Single { version: i64 },
    Multiple,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordSearchResponse {
    /// Omitted when the request excludes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<BlueprintWithAttributes>,
    pub items: Vec<RecordPreview>,
    pub next_cursor: Option<String>,
    pub total_count: Option<i64>,
    pub total_count_capped: bool,
    pub result_version_scope: SearchResultVersionScope,
    pub hidden_outdated_count: Option<i64>,
    pub hidden_outdated_count_capped: bool,
}

#[derive(Clone, Debug, Deserialize)]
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
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NewFileAttributeValue {
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
    pub file_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize)]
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

/// Operations a record batch may hold.
pub const MAX_RECORD_BATCH_OPERATIONS: usize = 50;
/// Scalar values, relationship targets and removals across one record batch.
pub const MAX_RECORD_BATCH_VALUES: usize = 1000;

/// Writes, status transitions and deletions applied to several records in
/// one transaction: every operation commits, or none does.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordBatchRequest {
    pub operations: Vec<RecordBatchOperation>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordBatchOperation {
    /// Creates a record. A caller-chosen `record_id` lets later operations
    /// in the same batch link to it.
    Create {
        record_id: Option<Uuid>,
        blueprint: SearchBlueprint,
        #[serde(default)]
        values: Vec<NewAttributeValue>,
        /// Files the caller staged for the blueprint's file attributes, as on
        /// `POST /v1/records`.
        #[serde(default)]
        files: Vec<NewFileAttributeValue>,
        #[serde(default)]
        system_tags: Vec<String>,
        #[serde(default = "empty_json_object")]
        system_metadata: Value,
    },
    /// Updates a record like `PUT /v1/records/{id}`.
    Update {
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
        #[serde(default)]
        values: Vec<NewAttributeValue>,
        #[serde(default)]
        relationships: Vec<RelationshipTargets>,
        #[serde(default)]
        remove_values: Vec<AttributeValueSelector>,
        system_tags: Option<Vec<String>>,
        system_metadata: Option<Value>,
    },
    /// Deletes a record.
    Delete {
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
    },
}

impl RecordBatchOperation {
    /// The record the operation writes, when known before it runs.
    pub fn record_id(&self) -> Option<Uuid> {
        match self {
            Self::Create { record_id, .. } => *record_id,
            Self::Update { record_id, .. } | Self::Delete { record_id, .. } => Some(*record_id),
        }
    }

    /// The permission the operation needs and the record it is checked on.
    pub fn permission(&self) -> (crate::permissions::Permission, Option<Uuid>) {
        match self {
            Self::Create { .. } => (crate::permissions::Permission::RecordsWrite, None),
            Self::Update { record_id, .. } => (
                crate::permissions::Permission::RecordsWrite,
                Some(*record_id),
            ),
            Self::Delete { record_id, .. } => (
                crate::permissions::Permission::RecordsDelete,
                Some(*record_id),
            ),
        }
    }

    pub fn value_count(&self) -> usize {
        match self {
            Self::Create { values, files, .. } => {
                values.len()
                    + files
                        .iter()
                        .map(|file| file.file_ids.len().max(1))
                        .sum::<usize>()
            }
            Self::Update {
                values,
                relationships,
                remove_values,
                ..
            } => {
                values.len()
                    + remove_values.len()
                    + relationships
                        .iter()
                        .map(|relationship| relationship.target_record_ids.len().max(1))
                        .sum::<usize>()
            }
            Self::Delete { .. } => 0,
        }
    }

    pub fn writes_relationships(&self) -> bool {
        match self {
            Self::Create { values, .. } => values
                .iter()
                .any(|value| matches!(value, NewAttributeValue::Relationship { .. })),
            Self::Update {
                values,
                relationships,
                ..
            } => {
                !relationships.is_empty()
                    || values
                        .iter()
                        .any(|value| matches!(value, NewAttributeValue::Relationship { .. }))
            }
            // Deleting a record deletes the records that are part of it,
            // which takes the relationship lock before the record rows.
            Self::Delete { .. } => true,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordBatchResponse {
    pub operations: Vec<RecordBatchOperationResult>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RecordBatchOperationResult {
    Create { record: Record },
    Update { record: Record },
    Delete { record_id: Uuid },
}

fn empty_json_object() -> Value {
    Value::Object(Default::default())
}

#[derive(Clone, Debug, Serialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DefaultValuePreview {
    pub attribute_code: String,
    pub value: Value,
}

/// Public metadata for a file attached to a record attribute.
#[derive(Clone, Debug, Serialize)]
pub struct FileMetadata {
    pub id: Uuid,
    pub filename: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub sha256: String,
    pub status: crate::states::FileStatus,
    pub variants: Vec<FileVariantMetadata>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileVariantMetadata {
    pub kind: String,
    pub mime_type: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub byte_size: i64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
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
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct SettledLines {
    pub blueprint: String,
    pub relationship: String,
}

/// One movement that changed a balance of a target record, in the order the
/// target's balances changed.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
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
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct MovementLedgerPage {
    pub items: Vec<MovementLedgerEntry>,
    /// The `after` to pass for the next page; absent on the last one.
    pub next_after: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MigrateRecordRequest {
    pub migration_id: Uuid,
    pub expected_target_version: i64,
    #[serde(default)]
    pub values: Vec<NewAttributeValue>,
    #[serde(default)]
    pub relationships: Vec<RelationshipTargets>,
    #[serde(default)]
    pub discard_attributes: Vec<String>,
    /// Stored values to archive in one context, which also answers an
    /// incompatible value there. `discard_attributes` covers every context.
    #[serde(default)]
    pub remove_values: Vec<AttributeValueSelector>,
    /// Files the caller staged for the target revision, linked before the
    /// record is validated, so they satisfy a newly required attribute.
    #[serde(default)]
    pub files: Vec<NewFileAttributeValue>,
    /// Set only by the bulk worker after the batch policy has been approved.
    /// Never accepted from API clients; audit metadata is therefore trusted.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub removal_policy: Option<BlueprintMigrationRemovalPolicy>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintMigrationRemovalPolicy {
    pub disposition: String,
    pub attribute_codes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartBlueprintMigrationBatchRequest {
    #[serde(default)]
    pub removal_disposition: Option<String>,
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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct BlueprintMigrationBlocker {
    pub kind: BlueprintMigrationBlockerKind,
    /// The changed attribute; absent for a record schema change.
    pub attribute_code: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintMigrationImpact {
    pub eligible_records: i64,
    pub removed_attribute_codes: Vec<String>,
    pub records_with_removed_values: i64,
    pub removed_values: i64,
    pub requires_removal_disposition: bool,
    /// Why records cannot migrate automatically; empty when they can.
    pub blockers: Vec<BlueprintMigrationBlocker>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MigrationIssue {
    pub attribute_code: Option<String>,
    /// The context of the stored value at issue, for an incompatible value.
    pub context_id: Option<Uuid>,
    pub kind: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordMigrationPreview {
    pub source_updated_at: DateTime<Utc>,
    pub migration_id: Uuid,
    pub source_version: i64,
    pub target: BlueprintWithAttributes,
    pub values: Vec<FormAttributeValue>,
    pub status: crate::states::RecordMigrationStatus,
    pub issues: Vec<MigrationIssue>,
}

/// The counter behind one generated attribute of a blueprint family, in one
/// period. `period` is empty unless numbering restarts each year, month or
/// day.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct GeneratedSequence {
    pub attribute_code: String,
    pub period: String,
    /// The number the next record created in this period receives.
    pub next_value: i64,
    /// When the counter last changed; absent until the first record or
    /// advance creates it.
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdvanceGeneratedSequence {
    /// The number the next record receives. It must not be lower than the
    /// counter's current next value.
    pub next_value: i64,
    /// The counter period to raise; defaults to the current one.
    #[serde(default)]
    pub period: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct GeneratedSequenceAdvance {
    pub attribute_code: String,
    pub period: String,
    pub previous: i64,
    pub next_value: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintMigrationBatch {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub target_version: i64,
    pub status: String,
    pub removal_policy: Value,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintMigrationBatchStatus {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub target_version: i64,
    pub status: String,
    pub removal_policy: Value,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub total_records: i64,
    pub processed_records: i64,
    pub migrated_records: i64,
    pub needs_input_records: i64,
    pub failed_records: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DataHealthSummary {
    pub active_records: i64,
    pub record_blueprints: i64,
    pub contexts: i64,
    pub outdated_records: i64,
    pub stale_records: i64,
    pub deleted_relationship_targets: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintHealth {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub current_version: i64,
    pub active_records: i64,
    pub outdated_records: i64,
    pub stale_records: i64,
    pub oldest_updated_at: Option<DateTime<Utc>>,
    pub newest_updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FreshnessBand {
    pub label: String,
    pub records: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContextHealth {
    pub code: String,
    pub direct_records: i64,
    pub direct_values: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelationshipHealth {
    pub attribute_code: String,
    pub source_blueprint: String,
    pub active_edges: i64,
    pub deleted_targets: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct StorageHealth {
    pub table: String,
    pub bytes: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompletenessHealth {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub current_version: i64,
    pub active_records: i64,
    pub outdated_records: i64,
    pub default_complete_records: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Workflow {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub version: i64,
    pub status: crate::states::RevisionStatus,
    pub definition: String,
    pub definition_hash: String,
    pub compiled_plan: Value,
    pub published_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub enabled_version: Option<i64>,
    pub manual_enabled: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateWorkflow {
    pub definition: String,
}

/// Bounded manual workflow input: the target is an existing record and no caller payload is persisted.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateManualWorkflowRun {
    pub record_id: Uuid,
    /// Client-generated opaque key. Reusing it retries the same durable run.
    pub idempotency_key: String,
}

/// A data quality rule of a blueprint: its current definition and whether it
/// runs. It applies to the records of every blueprint revision it fits.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Rule {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub context_id: Option<Uuid>,
    pub code: String,
    pub name: String,
    /// The current revision.
    pub version: i64,
    pub definition: String,
    pub definition_hash: String,
    pub compiled_plan: Value,
    pub enabled: bool,
    /// When the rule was created.
    pub created_at: DateTime<Utc>,
    /// When the current revision was saved.
    pub updated_at: DateTime<Utc>,
}

/// A rule with the blueprint revisions it does not apply to: the latest
/// published revision and those with live records.
#[derive(Clone, Debug, Serialize)]
pub struct RuleDetails {
    #[serde(flatten)]
    pub rule: Rule,
    pub not_applicable: Vec<RevisionNotApplicable>,
    /// Its findings that are open, and those someone acknowledged, across
    /// the workspace. Left out where the reader may only read one record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_findings: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acknowledged_findings: Option<i64>,
}

/// A blueprint revision whose records a rule skips, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RevisionNotApplicable {
    pub blueprint_version: i64,
    pub reason: crate::states::RuleInapplicability,
    pub message: String,
}

/// One saved definition of a rule, kept for its changelog.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RuleRevision {
    pub rule_id: Uuid,
    pub version: i64,
    pub name: String,
    pub definition: String,
    pub definition_hash: String,
    /// Who saved it; `None` for revisions saved by automation or before
    /// authors were recorded.
    pub created_by_user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRule {
    pub blueprint_id: Uuid,
    pub context_id: Option<Uuid>,
    pub definition: String,
}

/// A changed definition for a rule, saved as its new current revision.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRule {
    pub definition: String,
    /// The revision this definition was edited from. A save from any other
    /// current revision is refused, so it can't silently replace a newer one.
    #[serde(default)]
    pub expected_version: Option<i64>,
    /// Save an enforcing definition of an enabled rule although its completed
    /// dry run found existing violations, or stopped at the candidate cap.
    #[serde(default)]
    pub accept_existing_violations: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateManualRuleRun {
    pub record_id: Option<Uuid>,
    pub dry_run: bool,
    pub idempotency_key: String,
    /// An unsaved definition to dry-run instead of the current one, so an
    /// enforcing change can be checked before it is saved.
    #[serde(default)]
    pub definition: Option<String>,
}

/// Options for enabling a rule.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnableRule {
    /// Enable an enforcing rule although its completed dry run found
    /// existing violations. Those records cannot be saved until fixed.
    #[serde(default)]
    pub accept_existing_violations: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RuleRun {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub rule_version: i64,
    /// The definition the run evaluated: the rule revision's, or for a dry
    /// run of an unsaved change, that change's.
    pub definition_hash: String,
    pub source: String,
    pub dry_run: bool,
    pub scope_record_id: Option<Uuid>,
    pub status: String,
    pub candidate_cursor: Option<Uuid>,
    pub candidates_evaluated: i64,
    /// Candidates on a blueprint revision the rule does not apply to.
    pub candidates_skipped: i64,
    pub findings_created: i64,
    pub findings_resolved: i64,
    pub attempts: i32,
    pub last_error: Option<String>,
    /// The run stopped at its candidate cap with candidates left unchecked.
    /// A truncated full dry run does not satisfy the dry-run gate on its own.
    pub truncated: bool,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// A record a dry run would flag, with what it would report.
#[derive(Clone, Debug, Serialize)]
pub struct RuleDryRunFailure {
    pub record_id: Uuid,
    pub message: String,
    pub evidence: Value,
}

/// A run with, for a dry run, the first records it would flag.
#[derive(Clone, Debug, Serialize)]
pub struct RuleRunDetails {
    #[serde(flatten)]
    pub run: RuleRun,
    /// Up to the sample limit, in the order the run checked them. A dry run
    /// that flags more reports them in `findings_created` only.
    pub dry_run_failures: Vec<RuleDryRunFailure>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RuleFinding {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub rule_version: i64,
    pub record_id: Uuid,
    pub context_id: Option<Uuid>,
    pub severity: String,
    pub message: String,
    pub evidence: Value,
    pub state: String,
    pub acknowledged_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
