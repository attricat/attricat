//! Record search requests and facets.

use super::*;

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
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
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportStatusFilter {
    pub extension_id: String,
    #[serde(default)]
    pub connection: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RelationshipTreeFacetChildItem {
    pub id: Uuid,
    pub display: String,
    pub count: i64,
    pub has_children: bool,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RelationshipTreeFacetChildrenResponse {
    pub items: Vec<RelationshipTreeFacetChildItem>,
    pub selected_items: Vec<RecordHierarchyItem>,
    /// For each selected node, the IDs from a root down to the node itself,
    /// so a client can open and page to the branches that lead to it.
    pub selected_paths: Vec<Vec<Uuid>>,
    pub next_cursor: Option<Uuid>,
}

/// Lists the system tags carried by a blueprint's records, most used first.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SystemTagFacetRequest {
    pub blueprint: SearchBlueprint,
    /// Only tags starting with this text, ignoring case.
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SystemTagCount {
    pub tag: String,
    pub count: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SystemTagFacetResponse {
    pub items: Vec<SystemTagCount>,
    /// More tags match than `items` lists.
    pub truncated: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchBlueprint {
    pub code: String,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchFilter {
    pub field: String,
    pub operator: String,
    pub value: Value,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchSort {
    pub field: String,
    pub direction: String,
    /// Required when sorting publication status; identifies the selected channel.
    #[serde(default)]
    pub context_code: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchPage {
    pub size: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchResultVersionScope {
    Empty,
    Single { version: i64 },
    Multiple,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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
