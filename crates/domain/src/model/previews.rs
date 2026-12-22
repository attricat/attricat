//! Record previews, incoming relationships and hierarchies.

use super::*;

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct TableLink {
    pub id: Uuid,
    pub value: Value,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordPreviewPage {
    pub items: Vec<RecordPreview>,
    pub next_cursor: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IncomingRelationshipSelector {
    pub source_blueprint: String,
    pub field: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct IncomingRelationshipItem {
    pub id: Uuid,
    pub blueprint_code: String,
    pub blueprint_version: i64,
    pub is_sample: bool,
    pub display: Value,
}

/// Display labels of one record, per context, for naming it in other views.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordLabel {
    pub id: Uuid,
    pub blueprint_code: String,
    pub display: Value,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct IncomingRelationshipsPage {
    pub items: Vec<IncomingRelationshipItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordPreviewResponse {
    pub record: RecordIdentity,
    pub context: Value,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordHierarchyItem {
    pub id: Uuid,
    pub display: String,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordHierarchyResponse {
    pub items: Vec<RecordHierarchyItem>,
    pub paths: Vec<Vec<RecordHierarchyItem>>,
    pub truncated: bool,
    pub multiple_parents: bool,
    pub cycle_detected: bool,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordIdentity {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub is_sample: bool,
}
