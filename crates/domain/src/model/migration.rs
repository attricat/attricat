//! Record migrations and generated sequences.

use super::*;

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintMigrationRemovalPolicy {
    pub disposition: String,
    pub attribute_codes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartBlueprintMigrationBatchRequest {
    #[serde(default)]
    pub removal_disposition: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, schemars::JsonSchema)]
pub struct BlueprintMigrationBlocker {
    pub kind: BlueprintMigrationBlockerKind,
    /// The changed attribute; absent for a record schema change.
    pub attribute_code: Option<String>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct BlueprintMigrationImpact {
    pub eligible_records: i64,
    pub removed_attribute_codes: Vec<String>,
    pub records_with_removed_values: i64,
    pub removed_values: i64,
    pub requires_removal_disposition: bool,
    /// Why records cannot migrate automatically; empty when they can.
    pub blockers: Vec<BlueprintMigrationBlocker>,
}

crate::code_enum! {
    /// Why a record cannot migrate to a revision as it stands.
    pub enum MigrationIssueKind (UnknownMigrationIssueKind: "migration issue kind") {
        /// The target revision no longer has the attribute.
        Removed => "removed",
        ValueTypeChanged => "value_type_changed",
        RelationshipTargetChanged => "relationship_target_changed",
        RelationshipCardinalityChanged => "relationship_cardinality_changed",
        RelationshipCardinalityConflict => "relationship_cardinality_conflict",
        FileContractChanged => "file_contract_changed",
        ContextNotEditable => "context_not_editable",
        AttributeSchemaMismatch => "attribute_schema_mismatch",
        MissingRequired => "missing_required",
    }
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct MigrationIssue {
    pub attribute_code: Option<String>,
    /// The context of the stored value at issue, for an incompatible value.
    pub context_id: Option<Uuid>,
    pub kind: MigrationIssueKind,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct GeneratedSequence {
    pub attribute_code: String,
    pub period: String,
    /// The number the next record created in this period receives.
    pub next_value: i64,
    /// When the counter last changed; absent until the first record or
    /// advance creates it.
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdvanceGeneratedSequence {
    /// The number the next record receives. It must not be lower than the
    /// counter's current next value.
    pub next_value: i64,
    /// The counter period to raise; defaults to the current one.
    #[serde(default)]
    pub period: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct GeneratedSequenceAdvance {
    pub attribute_code: String,
    pub period: String,
    pub previous: i64,
    pub next_value: i64,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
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
