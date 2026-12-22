//! Data-health summaries.

use super::*;

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct DataHealthSummary {
    pub active_records: i64,
    pub record_blueprints: i64,
    pub contexts: i64,
    pub outdated_records: i64,
    pub stale_records: i64,
    pub deleted_relationship_targets: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct FreshnessBand {
    pub label: String,
    pub records: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct ContextHealth {
    pub code: String,
    pub direct_records: i64,
    pub direct_values: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RelationshipHealth {
    pub attribute_code: String,
    pub source_blueprint: String,
    pub active_edges: i64,
    pub deleted_targets: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct StorageHealth {
    pub table: String,
    pub bytes: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct CompletenessHealth {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub current_version: i64,
    pub active_records: i64,
    pub outdated_records: i64,
    pub default_complete_records: i64,
}
