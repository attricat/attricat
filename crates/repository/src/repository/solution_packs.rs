use attricat_domain::canonical_json::canonical_json_sha256;
use attricat_domain::navigation::is_valid_section_label;
use attricat_domain::states::{
    RevisionStatus, SolutionPackApplicationState, SolutionPackSourceKind, SolutionPackStepState,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    domain_events::{BLUEPRINT_CREATED_V1, BLUEPRINT_PUBLISHED_V1},
    extension_policy,
    extensions::{
        ExtensionLayoutPlacement, Manifest, classify_extension_layout_placement,
        valid_contribution_key,
    },
    model::{
        CreateAttributeContext, CreateBlueprint, CreateRule, CreateWorkflow, NewAttributeValue,
    },
    solution_pack_extensions::ResolvedExtensionRelease,
    solution_pack_sample_data::{SampleRecord, explicit_fact_attribute_codes},
    solution_pack_seeds::{
        ContextMappingRequest, ExistingContextSnapshot, ExistingPublicationChannel,
        PrerequisiteResolution, SeedWorkspaceSnapshot, prerequisite_version_req, reused_blueprints,
        validate_context_mapping_requests,
    },
    solution_packs::{
        BlueprintMappingRequest, BlueprintPublication, ExistingBlueprintSnapshot,
        ExistingPresentationAssetSnapshot, InstalledExtensionSnapshot,
        MAX_SOLUTION_PACK_CHECK_RUN_RESPONSE_BYTES, MAX_SOLUTION_PACK_PLAN_RESPONSE_BYTES,
        MAX_SOLUTION_PACK_PRESENTATION_ASSET_BYTES, MappingKind, PlanActionKind, PlanResourceKind,
        PlannedAction, PlannedMapping, PlanningExploreNavigationEntry, PlanningWorkspaceSnapshot,
        PresentationAssetMappingRequest, RequirementStatus, SOLUTION_PACK_PLAN_EXPIRY_HOURS,
        SolutionPackCheckDefinition, SolutionPackCheckPredicate, SolutionPackExtensionRequirement,
        SolutionPackPlanDraft, ValidatedSolutionPack, build_solution_pack_plan,
        evaluate_extension_requirement, json_deep_contains, parse_version_req, physical_code,
        validate_blueprint_mapping_requests, validate_presentation_asset_mapping_requests,
    },
    storage::{ObjectStore, ObjectStoreError, StoredObject, get_object_for_integrity},
};

use super::{
    AttricatRepository, EventPublisher, ExploreNavigationEntry, ExtensionState, RepositoryError,
    SAMPLE_SYSTEM_TAG, blueprints::blueprint_event, extensions::empty_workspace_extension_layout,
    record_commands::ChosenIdRecordCreate, stored_code,
};

mod apply;
mod checks;
mod installs;
mod operator_installs;
mod plan;
mod revalidate;
mod staging;
mod undo;
mod workspace_merge;

pub use installs::{
    NewSolutionPackInstallPack, SolutionPackInstall, SolutionPackInstallPack,
    SolutionPackInstallRun,
};

pub use undo::{
    SolutionPackUndoBlocker, SolutionPackUndoBlockerKind, SolutionPackUndoPack,
    SolutionPackUndoPreview, SolutionPackUndoRecords, SolutionPackUndoResource,
};

use apply::*;
use checks::*;
pub use operator_installs::{CurrentSolutionPackApplication, SolutionPackInstallLock};
use plan::*;
use staging::*;
use workspace_merge::*;

/// The workspace settings a pack appends to, as plan target codes.
const EXPLORE_NAVIGATION_TARGET: &str = "explore_navigation";
const EXTENSION_LAYOUT_TARGET: &str = "extension_layout";

/// Length of a hex-encoded SHA-256 digest.
const SHA256_HEX_LEN: usize = 64;
/// Largest presentation asset a persisted plan or step may reference.
const MAX_PRESENTATION_ASSET_BYTES: i64 = MAX_SOLUTION_PACK_PRESENTATION_ASSET_BYTES as i64;
/// How long a sample application stays resumable after it starts.
const SAMPLE_APPLICATION_RESUMABLE_DAYS: i64 = 30;
/// How long sample files being staged stay pending before upload cleanup.
const SAMPLE_FILE_STAGING_HOURS: i64 = 1;
/// Extra time staged sample files are kept after the plan could last be applied.
const SAMPLE_FILE_CLEANUP_MARGIN_HOURS: i64 = 1;
/// Most staged asset objects one reconciliation pass examines.
const MAX_ASSET_CLEANUP_OBJECTS_PER_PASS: usize = 64;
/// Expired plans or applications cleaned up per sample-staging batch.
const SAMPLE_STAGING_CLEANUP_BATCH: usize = 64;
/// Longest step failure diagnostic stored on an application, in characters.
const MAX_STEP_DIAGNOSTIC_CHARS: usize = 1024;

/// Where a planned pack's archive came from, kept with the plan.
#[derive(Clone, Copy, Debug)]
pub enum SolutionPackPlanSource<'a> {
    LocalArchive,
    Registry { repository: &'a str, tag: &'a str },
}

impl SolutionPackPlanSource<'_> {
    fn kind(self) -> SolutionPackSourceKind {
        match self {
            Self::LocalArchive => SolutionPackSourceKind::LocalArchive,
            Self::Registry { .. } => SolutionPackSourceKind::Registry,
        }
    }

    fn metadata(self) -> Value {
        match self {
            Self::LocalArchive => serde_json::json!({"side_loaded": true}),
            Self::Registry { repository, tag } => {
                serde_json::json!({"repository": repository, "tag_name": tag})
            }
        }
    }
}

pub struct CreateSolutionPackPlanRequest<'a> {
    pub prefix: &'a str,
    pub publication: BlueprintPublication,
    pub blueprint_mappings: &'a [BlueprintMappingRequest],
    pub asset_mappings: &'a [PresentationAssetMappingRequest],
    /// Explicit existing contexts selected for pack contexts.
    pub context_mappings: &'a [ContextMappingRequest],
    pub include_sample_data: bool,
    /// Official releases of missing extensions, in dependency order, that the
    /// plan may install. See [`crate::solution_pack_extensions`].
    pub official_extensions: &'a [ResolvedExtensionRelease],
    pub source: SolutionPackPlanSource<'a>,
}

/// A pinned official release a reviewed plan installs before its steps run.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct PlannedExtensionInstall {
    pub logical_key: String,
    pub extension_id: String,
    pub version: String,
    pub installed_release_id: Uuid,
    pub repository: String,
    pub release_id: i64,
    pub tag_name: String,
    pub asset_id: i64,
    pub asset_name: String,
    pub download_url: String,
    pub archive_sha256: String,
    pub manifest_sha256: String,
    pub configuration: Value,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackPlan {
    pub id: Uuid,
    #[serde(skip_serializing)]
    pub workspace_id: Uuid,
    pub source_kind: String,
    pub source_metadata: Value,
    pub archive_sha256: String,
    pub manifest_version: i64,
    pub pack_id: String,
    pub pack_name: String,
    pub pack_version: String,
    pub pack_description: String,
    pub host_api: String,
    pub prefix: String,
    #[sqlx(try_from = "String")]
    pub blueprint_publication: BlueprintPublication,
    pub ready: bool,
    pub sample_data_selected: bool,
    pub sample_declaration_sha256: Option<String>,
    pub sample_record_count: i32,
    pub sample_automation_warning: Option<String>,
    pub readme_markdown: Option<String>,
    pub release_notes_markdown: Option<String>,
    pub setup_checklist: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    #[sqlx(skip)]
    pub mappings: Vec<SolutionPackPlanMapping>,
    #[sqlx(skip)]
    pub actions: Vec<SolutionPackPlanAction>,
    #[sqlx(skip)]
    pub conflicts: Vec<SolutionPackPlanConflict>,
    #[sqlx(skip)]
    pub extension_requirements: Vec<SolutionPackPlanExtensionRequirement>,
    #[sqlx(skip)]
    pub checks: Vec<SolutionPackCheckSummary>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackCheckSummary {
    pub position: i64,
    pub key: String,
    pub title: String,
    pub predicate_type: String,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackPlanMapping {
    pub position: i64,
    #[sqlx(try_from = "String")]
    pub resource_kind: PlanResourceKind,
    pub logical_key: String,
    pub target_id: Uuid,
    pub target_code: String,
    pub target_version: Option<i64>,
    #[sqlx(try_from = "String")]
    pub mapping_kind: MappingKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Value>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackPlanAction {
    pub position: i64,
    #[sqlx(try_from = "String")]
    pub resource_kind: PlanResourceKind,
    pub logical_key: String,
    #[sqlx(try_from = "String")]
    pub action: PlanActionKind,
    pub reason_code: String,
    pub summary: Value,
    pub preconditions: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExistingAssetEvidence {
    kind: Option<String>,
    id: Uuid,
    purpose: String,
    media_type: String,
    byte_size: i64,
    sha256: String,
    source_sha256: String,
}

#[derive(sqlx::FromRow)]
struct PersistedSolutionPackPlanAction {
    #[sqlx(try_from = "String")]
    resource_kind: PlanResourceKind,
    logical_key: String,
    #[sqlx(try_from = "String")]
    action: PlanActionKind,
    reason_code: String,
    normalized_payload: Option<Value>,
    preconditions: Value,
}

#[derive(Serialize, sqlx::FromRow)]
struct PlanEvidenceMapping {
    position: i64,
    #[sqlx(try_from = "String")]
    resource_kind: PlanResourceKind,
    logical_key: String,
    target_id: Uuid,
    target_code: String,
    target_version: Option<i64>,
    #[sqlx(try_from = "String")]
    mapping_kind: MappingKind,
    snapshot: Value,
}

#[derive(Serialize, sqlx::FromRow)]
struct PlanEvidenceAction {
    position: i64,
    #[sqlx(try_from = "String")]
    resource_kind: PlanResourceKind,
    logical_key: String,
    #[sqlx(try_from = "String")]
    action: PlanActionKind,
    reason_code: String,
    summary: Value,
    normalized_payload: Option<Value>,
    preconditions: Value,
}

#[derive(Serialize, sqlx::FromRow)]
struct PlanEvidenceAssetObject {
    logical_key: String,
    target_id: Uuid,
    object_key: String,
    media_type: String,
    byte_size: i64,
    sha256: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct PlanEvidenceExtensionInstall {
    position: i64,
    #[sqlx(flatten)]
    install: PlannedExtensionInstall,
    required_grants: Value,
}

#[derive(Serialize, sqlx::FromRow)]
struct PlanEvidenceExtensionRequirement {
    position: i64,
    logical_key: String,
    extension_id: String,
    version_requirement: String,
    required: bool,
    configuration_template_path: Option<String>,
    configuration_template_sha256: Option<String>,
    #[sqlx(try_from = "String")]
    status: RequirementStatus,
    reason_code: String,
    installed_release_id: Option<Uuid>,
    installed_version: Option<String>,
    installed_state: Option<String>,
    configuration_matches: Option<bool>,
    evaluation_template: Value,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackPlanConflict {
    pub position: i64,
    pub resource_kind: PlanResourceKind,
    pub logical_key: String,
    pub action: PlanActionKind,
    pub reason_code: String,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackPlanExtensionRequirement {
    pub position: i64,
    pub logical_key: String,
    pub extension_id: String,
    pub version_requirement: String,
    pub required: bool,
    pub configuration_template_path: Option<String>,
    pub configuration_template_sha256: Option<String>,
    #[sqlx(try_from = "String")]
    pub status: RequirementStatus,
    pub reason_code: String,
    pub installed_release_id: Option<Uuid>,
    pub installed_version: Option<String>,
    pub installed_state: Option<String>,
    pub configuration_matches: Option<bool>,
    /// For an `install` requirement: the pinned official release and the
    /// permissions apply grants to it.
    pub install: Option<Value>,
}

#[derive(sqlx::FromRow)]
struct PrivatePlanExtensionRequirement {
    logical_key: String,
    extension_id: String,
    version_requirement: String,
    required: bool,
    configuration_template_path: Option<String>,
    configuration_template_sha256: Option<String>,
    #[sqlx(try_from = "String")]
    status: RequirementStatus,
    installed_release_id: Option<Uuid>,
    installed_version: Option<String>,
    evaluation_template: Value,
}

#[derive(sqlx::FromRow)]
struct InstalledExtensionRow {
    extension_id: String,
    installed_release_id: Uuid,
    version: String,
    #[sqlx(try_from = "String")]
    state: ExtensionState,
    configuration: Value,
    manifest: Value,
}

/// The `solution_pack_plans` columns a plan row is read from.
const PLAN_COLUMNS: &str = "id, workspace_id, source_kind, source_metadata, archive_sha256, manifest_version, pack_id, pack_name, pack_version, pack_description, host_api, prefix, blueprint_publication, ready, sample_data_selected, sample_declaration_sha256, sample_record_count, sample_automation_warning, readme_markdown, release_notes_markdown, setup_checklist, created_at, expires_at";
/// A plan mapping's columns before its snapshot, which readers select or mask.
const PLAN_MAPPING_COLUMNS: &str =
    "position,resource_kind,logical_key,target_id,target_code,target_version,mapping_kind";

/// Whether a stored object has exactly `size` bytes with SHA-256 `sha256`.
fn object_matches(stored: &StoredObject, size: usize, sha256: &str) -> bool {
    stored.bytes.len() == size && hex::encode(Sha256::digest(&stored.bytes)) == sha256
}

/// What a plan validates against beyond its mapped resources: the codes in
/// use, Explore navigation, extension layout, roles and published record
/// blueprints. A stored setting that does not parse is reported as invalid
/// rather than failing the plan.
struct WorkspacePlanningState {
    physical_codes: std::collections::BTreeSet<String>,
    explore_navigation: Vec<PlanningExploreNavigationEntry>,
    explore_navigation_valid: bool,
    extension_layout: Value,
    extension_layout_valid: bool,
    role_codes: std::collections::BTreeSet<String>,
    published_record_codes: std::collections::BTreeSet<String>,
    catalog_epoch: i64,
}

/// A workspace context and its publication channel, if any.
#[derive(sqlx::FromRow)]
struct ExistingContextRow {
    id: Uuid,
    code: String,
    channel_enabled: Option<bool>,
    required_rule_codes: Option<Vec<String>>,
    require_valid_record: Option<bool>,
}

impl ExistingContextRow {
    fn into_snapshot(self) -> ExistingContextSnapshot {
        let publication_channel = match (
            self.channel_enabled,
            self.required_rule_codes,
            self.require_valid_record,
        ) {
            (Some(enabled), Some(required_rule_codes), Some(require_valid_record)) => {
                Some(ExistingPublicationChannel {
                    enabled,
                    required_rule_codes,
                    require_valid_record,
                })
            }
            _ => None,
        };
        ExistingContextSnapshot {
            id: self.id,
            code: self.code,
            publication_channel,
        }
    }
}

/// Sample record rows of a plan, inserted with their evidence at once.
#[derive(Default)]
struct SampleRecordRows {
    positions: Vec<i32>,
    logical_keys: Vec<String>,
    target_ids: Vec<Uuid>,
    blueprint_logical_keys: Vec<String>,
    blueprint_ids: Vec<Uuid>,
    blueprint_versions: Vec<i64>,
    digests: Vec<String>,
    scalar_counts: Vec<i32>,
    relationship_target_counts: Vec<i32>,
    canonical_inputs: Vec<Value>,
}

impl SampleRecordRows {
    async fn insert(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        plan_id: Uuid,
    ) -> Result<(), RepositoryError> {
        if self.positions.is_empty() {
            return Ok(());
        }
        sqlx::query(
            r#"WITH rows AS (
                   SELECT * FROM unnest($3::int[],$4::text[],$5::uuid[],$6::text[],$7::uuid[],$8::bigint[],$9::text[],$10::int[],$11::int[],$12::jsonb[])
                       WITH ORDINALITY AS r(position,logical_key,target_id,blueprint_logical_key,blueprint_id,blueprint_version,digest,scalar_count,relationship_target_count,canonical_input,ordinal)
               ), records AS (
                   INSERT INTO solution_pack_plan_sample_records (plan_id,workspace_id,position,logical_key,target_id,blueprint_logical_key,blueprint_id,blueprint_version,canonical_declaration_sha256,scalar_count,relationship_target_count,canonical_input)
                   SELECT $1,$2,position,logical_key,target_id,blueprint_logical_key,blueprint_id,blueprint_version,digest,scalar_count,relationship_target_count,canonical_input FROM rows ORDER BY ordinal
               )
               INSERT INTO solution_pack_plan_sample_evidence (plan_id,workspace_id,position,logical_key,target_id,blueprint_logical_key,blueprint_id,blueprint_version,canonical_declaration_sha256,scalar_count,relationship_target_count)
               SELECT $1,$2,position,logical_key,target_id,blueprint_logical_key,blueprint_id,blueprint_version,digest,scalar_count,relationship_target_count FROM rows ORDER BY ordinal"#,
        )
        .bind(plan_id)
        .bind(workspace_id)
        .bind(&self.positions)
        .bind(&self.logical_keys)
        .bind(&self.target_ids)
        .bind(&self.blueprint_logical_keys)
        .bind(&self.blueprint_ids)
        .bind(&self.blueprint_versions)
        .bind(&self.digests)
        .bind(&self.scalar_counts)
        .bind(&self.relationship_target_counts)
        .bind(&self.canonical_inputs)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

/// A bundled sample file uploaded under an upload intent while planning.
struct StagedSampleFile {
    path: String,
    file_id: Uuid,
    object_key: String,
    filename: String,
    media_type: String,
    byte_size: i64,
    sha256: String,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackApplication {
    pub id: Uuid,
    #[serde(skip_serializing)]
    pub workspace_id: Uuid,
    pub plan_id: Uuid,
    pub request_id: Uuid,
    pub correlation_id: Uuid,
    pub source_kind: String,
    pub source_metadata: Value,
    pub archive_sha256: String,
    pub pack_id: String,
    pub pack_name: String,
    pub pack_version: String,
    /// Whether the plan this application applies selected sample data.
    #[serde(skip_serializing)]
    pub sample_data_selected: bool,
    #[sqlx(try_from = "String")]
    pub blueprint_publication: BlueprintPublication,
    #[sqlx(try_from = "String")]
    pub state: SolutionPackApplicationState,
    pub diagnostic_code: Option<String>,
    pub diagnostic_message: Option<String>,
    pub mapping_snapshot: Value,
    pub readme_markdown: Option<String>,
    pub release_notes_markdown: Option<String>,
    pub setup_checklist: Option<Value>,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub resumable_until: Option<DateTime<Utc>>,
    pub abandoned_at: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    pub steps: Vec<SolutionPackApplicationStep>,
    #[sqlx(skip)]
    pub checks: Vec<SolutionPackCheckSummary>,
    #[sqlx(skip)]
    pub latest_check_run: Option<SolutionPackCheckRunSummary>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackCheckRunSummary {
    pub id: Uuid,
    pub application_id: Uuid,
    pub request_id: Uuid,
    pub correlation_id: Uuid,
    pub trigger: String,
    pub total_count: i64,
    pub passed_count: i64,
    pub failed_count: i64,
    pub started_at: DateTime<Utc>,
    pub completed_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackCheckRun {
    #[serde(flatten)]
    pub summary: SolutionPackCheckRunSummary,
    pub results: Vec<SolutionPackCheckResult>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackCheckResult {
    pub position: i64,
    pub key: String,
    pub title: String,
    #[sqlx(rename = "predicate_type")]
    #[serde(rename = "type")]
    pub predicate_type: String,
    pub passed: bool,
    pub reason_code: String,
    pub summary: String,
    pub evidence: Value,
    pub evaluated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackApplicationSummary {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub request_id: Uuid,
    pub correlation_id: Uuid,
    pub source_kind: String,
    pub source_metadata: Value,
    pub archive_sha256: String,
    pub pack_id: String,
    pub pack_name: String,
    pub pack_version: String,
    #[sqlx(try_from = "String")]
    pub blueprint_publication: BlueprintPublication,
    #[sqlx(try_from = "String")]
    pub state: SolutionPackApplicationState,
    pub diagnostic_code: Option<String>,
    pub diagnostic_message: Option<String>,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub resumable_until: Option<DateTime<Utc>>,
    pub abandoned_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackApplicationStep {
    pub position: i64,
    #[sqlx(try_from = "String")]
    pub resource_kind: PlanResourceKind,
    pub logical_key: String,
    pub target_id: Uuid,
    pub target_code: String,
    pub target_version: Option<i64>,
    #[sqlx(try_from = "String")]
    pub state: SolutionPackStepState,
    pub diagnostic_code: Option<String>,
    pub diagnostic_message: Option<String>,
    pub result_snapshot: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct RevalidationStep {
    #[sqlx(try_from = "String")]
    resource_kind: PlanResourceKind,
    target_id: Uuid,
    target_code: String,
    #[sqlx(try_from = "String")]
    state: SolutionPackStepState,
    #[sqlx(try_from = "String")]
    action: PlanActionKind,
    normalized_payload: Option<Value>,
    preconditions: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetAbsentPrecondition {
    kind: String,
    resource_kind: PlanResourceKind,
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExistingBlueprintPrecondition {
    kind: String,
    id: Uuid,
    code: String,
    version: i64,
    definition_hash: String,
    canonical_definition_hash: String,
    blueprint_kind: String,
    status: String,
    deleted: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExistingBlueprintMappingSnapshot {
    id: Uuid,
    code: String,
    version: i64,
    kind: String,
    canonical_definition_hash: String,
    definition_hash: String,
    status: String,
    deleted: bool,
}

#[derive(sqlx::FromRow)]
struct PendingApplicationStep {
    position: i64,
    #[sqlx(try_from = "String")]
    resource_kind: PlanResourceKind,
    logical_key: String,
    target_id: Uuid,
    target_code: String,
    target_version: Option<i64>,
    #[sqlx(try_from = "String")]
    action: PlanActionKind,
    normalized_payload: Option<Value>,
    preconditions: Value,
}

struct StepApplicationError {
    position: Option<i64>,
    error: RepositoryError,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresentationAssetPayload {
    purpose: String,
    media_type: String,
    byte_size: i64,
    source_byte_size: i64,
    source_sha256: String,
    stored_sha256: String,
    width: Option<i32>,
    height: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlueprintPayload {
    definition: String,
    version: i64,
    publication: BlueprintPublication,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionContributionSnapshotPayload {
    contribution: String,
    outlet: String,
    installed_release_id: Uuid,
    installed_version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionLayoutPayload {
    entries: Vec<ExtensionLayoutPayloadEntry>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionLayoutPayloadEntry {
    contribution: String,
    outlet: String,
    hidden: bool,
    promoted: bool,
    installed_release_id: Uuid,
    installed_version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExploreNavigationPayload {
    entries: Vec<ExploreNavigationPayloadEntry>,
    /// The sections the entries use, in the pack's sidebar order.
    #[serde(default)]
    sections: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExploreNavigationPayloadEntry {
    #[allow(dead_code)]
    blueprint_key: String,
    blueprint_code: String,
    visible_to_role_codes: Vec<String>,
    #[serde(default)]
    section: Option<String>,
}

/// A pack's Explore navigation as its plan persisted it.
struct PackExploreNavigation {
    entries: Vec<ExploreNavigationEntry>,
    sections: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextPayload {
    code: String,
    data: Value,
    parent_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicationChannelPayload {
    context_id: Uuid,
    context_code: String,
    enabled: bool,
    // Plans made before channels carried their checks omit these.
    #[serde(default)]
    required_rule_codes: Vec<String>,
    #[serde(default)]
    require_valid_record: bool,
}

impl PublicationChannelPayload {
    fn settings(&self) -> ExistingPublicationChannel {
        ExistingPublicationChannel {
            enabled: self.enabled,
            required_rule_codes: self.required_rule_codes.clone(),
            require_valid_record: self.require_valid_record,
        }
    }

    fn result(&self) -> Value {
        serde_json::json!({
            "context_id": self.context_id,
            "context_code": self.context_code,
            "enabled": self.enabled,
            "required_rule_codes": self.required_rule_codes,
            "require_valid_record": self.require_valid_record,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulePayload {
    definition: String,
    blueprint_id: Uuid,
    /// Named by plans made while rules were tied to one blueprint revision;
    /// a rule now applies to every revision it fits.
    #[serde(default, rename = "blueprint_version")]
    _blueprint_version: Option<i64>,
    context_id: Option<Uuid>,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkflowPayload {
    definition: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSearchPayload {
    name: String,
    description: Option<String>,
    visibility: String,
    state: Value,
}

fn is_lowercase_sha256_hex(value: &str) -> bool {
    value.len() == SHA256_HEX_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    pub async fn solution_pack_housekeeping_workspaces(
        &self,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(
            sqlx::query_scalar("SELECT id FROM workspaces WHERE deleted_at IS NULL AND suspended_at IS NULL ORDER BY id")
                .fetch_all(&self.pool)
                .await?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;

    #[test]
    fn pack_navigation_matches_shortcuts_in_any_section() {
        let entry = |section: Option<&str>| ExploreNavigationEntry {
            blueprint_code: "item".into(),
            visible_to_role_codes: vec!["editor".into(), "owner".into()],
            section: section.map(Into::into),
        };
        let current = [entry(Some("Sales"))];
        let desired = [ExploreNavigationEntry {
            visible_to_role_codes: vec!["owner".into(), "editor".into()],
            ..entry(None)
        }];
        assert!(placements_all_exact(navigation_placements(
            &current, &desired
        )));
        assert!(placements_appendable(navigation_placements(
            &current, &desired
        )));
    }

    #[test]
    fn extension_enabled_check_fails_closed_for_host_policy() {
        assert_eq!(
            extension_enabled_evaluation(true, "enabled", true, false),
            (false, "policy_incompatible")
        );
        assert_eq!(
            extension_enabled_evaluation(true, "enabled", true, true),
            (true, "enabled")
        );
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn failed_navigation_step_revalidates_and_resumes(pool: sqlx::PgPool) {
        let workspace_id = AttricatRepository::DEFAULT_WORKSPACE_ID;
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let blueprint_id = Uuid::new_v4();
        publish_name_blueprint(
            &repository,
            &pool,
            blueprint_id,
            "retry_product",
            "Retry product",
        )
        .await;

        let plan_id = Uuid::new_v4();
        let application_id = Uuid::new_v4();
        let logical_key = "workspace/explore-navigation";
        sqlx::query("INSERT INTO solution_pack_plans (id,workspace_id,source_kind,source_metadata,archive_sha256,manifest_version,pack_id,pack_name,pack_version,pack_description,host_api,prefix,blueprint_publication,ready,expires_at) VALUES ($1,$2,'local_archive','{\"side_loaded\":true}'::jsonb,$3,1,'attricat.retry-navigation','Retry navigation','1.0.0','Retry navigation','^1.0','retry','publish',true,clock_timestamp() + interval '24 hours')")
            .bind(plan_id).bind(workspace_id).bind("0".repeat(64)).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO solution_pack_plan_mappings (plan_id,workspace_id,position,resource_kind,logical_key,target_id,target_code,mapping_kind,snapshot) VALUES ($1,$2,0,'workspace_setting',$3,$2,'explore_navigation','workspace','{\"setting\":\"explore_navigation\"}'::jsonb)")
            .bind(plan_id).bind(workspace_id).bind(logical_key).execute(&pool).await.unwrap();
        let payload = serde_json::json!({"entries":[{
            "blueprint_key":"blueprints/product",
            "blueprint_code":"retry_product",
            "visible_to_role_codes":[]
        }]});
        sqlx::query("INSERT INTO solution_pack_plan_actions (plan_id,workspace_id,position,resource_kind,logical_key,action,reason_code,summary,normalized_payload,preconditions) VALUES ($1,$2,0,'workspace_setting',$3,'append','target_absent','{\"setting\":\"explore_navigation\"}'::jsonb,$4,'[]'::jsonb)")
            .bind(plan_id).bind(workspace_id).bind(logical_key).bind(&payload).execute(&pool).await.unwrap();
        let mut seal = pool.begin().await.unwrap();
        seal_plan_resource_evidence(&mut seal, workspace_id, plan_id)
            .await
            .unwrap();
        seal.commit().await.unwrap();
        let request_id = Uuid::new_v4();
        sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,diagnostic_code,diagnostic_message,mapping_snapshot) VALUES ($1,$2,$3,$4,$4,'local_archive','{\"side_loaded\":true}'::jsonb,$5,'attricat.retry-navigation','1.0.0','publish','failed','step_failed','synthetic transient failure','[]'::jsonb)")
            .bind(application_id).bind(workspace_id).bind(plan_id).bind(request_id).bind("0".repeat(64)).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO solution_pack_application_steps (application_id,workspace_id,position,plan_id,resource_kind,logical_key,target_id,target_code,state,diagnostic_code,diagnostic_message) VALUES ($1,$2,0,$3,'workspace_setting',$4,$2,'explore_navigation','failed','step_failed','synthetic transient failure')")
            .bind(application_id).bind(workspace_id).bind(plan_id).bind(logical_key).execute(&pool).await.unwrap();

        let object_store = crate::storage::FakeObjectStore::available();
        let application = repository
            .apply_solution_pack_plan(plan_id, &object_store)
            .await
            .unwrap();
        assert_eq!(application.state, SolutionPackApplicationState::Completed);
        assert_eq!(application.steps[0].state, SolutionPackStepState::Completed);
        assert_eq!(
            application.steps[0].result_snapshot.as_ref().unwrap()["outcome"],
            "appended"
        );
        let navigation: Value =
            sqlx::query_scalar("SELECT settings->'explore_navigation' FROM workspaces WHERE id=$1")
                .bind(workspace_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(navigation[0]["blueprint_code"], "retry_product");
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn application_insertion_plan_lock_wins_against_expired_staging_cleanup(
        pool: sqlx::PgPool,
    ) {
        let workspace_id = AttricatRepository::DEFAULT_WORKSPACE_ID;
        let plan_id = Uuid::new_v4();
        let object_key = format!("presentation-assets/{plan_id}");
        sqlx::query("INSERT INTO solution_pack_plans (id,workspace_id,source_kind,source_metadata,archive_sha256,manifest_version,pack_id,pack_name,pack_version,pack_description,host_api,prefix,blueprint_publication,ready,created_at,expires_at) VALUES ($1,$2,'local_archive','{\"side_loaded\":true}'::jsonb,$3,1,$4,'Cleanup race','1.0.0','Cleanup race','^1.0','cleanup_race','draft',true,clock_timestamp()-interval '2 hours',clock_timestamp()-interval '1 hour')")
            .bind(plan_id)
            .bind(workspace_id)
            .bind("0".repeat(64))
            .bind(format!("attricat.cleanup-race.{plan_id}"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO solution_pack_plan_asset_objects (plan_id,workspace_id,logical_key,target_id,object_key,media_type,byte_size,sha256,state) VALUES ($1,$2,'assets/logo',$3,$4,'image/svg+xml',1,$5,'staged')")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(Uuid::new_v4())
            .bind(&object_key)
            .bind(hex::encode(Sha256::digest(b"x")))
            .execute(&pool)
            .await
            .unwrap();
        let object_store = std::sync::Arc::new(crate::storage::FakeObjectStore::available());
        object_store
            .put(
                &object_key,
                StoredObject {
                    bytes: bytes::Bytes::from_static(b"x"),
                    content_type: Some("image/svg+xml".to_owned()),
                },
            )
            .await
            .unwrap();

        // Model application preparation precisely: acquire the plan lock first, then
        // allow cleanup to issue its competing plan/staging lock query.
        let mut application_tx = pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM solution_pack_plans WHERE id=$1 FOR UPDATE")
            .bind(plan_id)
            .fetch_one(&mut *application_tx)
            .await
            .unwrap();
        let cleanup_repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let cleanup_store = object_store.clone();
        let cleanup = tokio::spawn(async move {
            cleanup_repository
                .reconcile_solution_pack_asset_cleanup(cleanup_store.as_ref())
                .await
        });

        // `SKIP LOCKED` makes reconciliation complete while the preparation
        // transaction still owns the plan lock. Awaiting it here is the deterministic
        // barrier: cleanup has inspected candidates before application insertion continues.
        cleanup.await.unwrap().unwrap();
        assert_eq!(object_store.object_count().await, 1);
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM solution_pack_plan_asset_objects WHERE plan_id=$1"
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            "staged"
        );

        let application_id = Uuid::new_v4();
        let request_id = Uuid::new_v4();
        sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,mapping_snapshot) VALUES ($1,$2,$3,$4,$4,'local_archive','{\"side_loaded\":true}'::jsonb,$5,$6,'1.0.0','draft','running','[]'::jsonb)")
            .bind(application_id)
            .bind(workspace_id)
            .bind(plan_id)
            .bind(request_id)
            .bind("0".repeat(64))
            .bind(format!("attricat.cleanup-race.{plan_id}"))
            .execute(&mut *application_tx)
            .await
            .unwrap();
        application_tx.commit().await.unwrap();

        assert_eq!(object_store.object_count().await, 1);
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM solution_pack_plan_asset_objects WHERE plan_id=$1"
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            "staged"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM solution_pack_applications WHERE plan_id=$1"
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            1
        );
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn ambiguous_commit_reconciliation_never_fails_a_later_pending_step(pool: sqlx::PgPool) {
        let workspace_id = AttricatRepository::DEFAULT_WORKSPACE_ID;
        let plan_id = Uuid::new_v4();
        let application_id = Uuid::new_v4();
        sqlx::query("INSERT INTO solution_pack_plans (id,workspace_id,source_kind,source_metadata,archive_sha256,manifest_version,pack_id,pack_name,pack_version,pack_description,host_api,prefix,blueprint_publication,ready,expires_at) VALUES ($1,$2,'local_archive','{\"side_loaded\":true}'::jsonb,$3,1,'attricat.reconcile','Reconcile','1.0.0','Reconcile','^1.0','reconcile','draft',true,clock_timestamp() + interval '24 hours')")
            .bind(plan_id)
            .bind(workspace_id)
            .bind("0".repeat(64))
            .execute(&pool)
            .await
            .unwrap();
        for position in 0_i64..2 {
            let logical_key = format!("blueprints/{position}");
            let target_id = Uuid::new_v4();
            let target_code = format!("reconcile_{position}");
            sqlx::query("INSERT INTO solution_pack_plan_mappings (plan_id,workspace_id,position,resource_kind,logical_key,target_id,target_code,mapping_kind,snapshot) VALUES ($1,$2,$3,'blueprint',$4,$5,$6,'create','{}'::jsonb)")
                .bind(plan_id).bind(workspace_id).bind(position).bind(&logical_key).bind(target_id).bind(&target_code).execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO solution_pack_plan_actions (plan_id,workspace_id,position,resource_kind,logical_key,action,reason_code,summary,normalized_payload,preconditions) VALUES ($1,$2,$3,'blueprint',$4,'create','target_absent','{}'::jsonb,'{}'::jsonb,$5)")
                .bind(plan_id).bind(workspace_id).bind(position).bind(&logical_key).bind(serde_json::json!([{"kind":"target_absent","resource_kind":"blueprint","code":target_code}])).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,mapping_snapshot) VALUES ($1,$2,$3,$4,$4,'local_archive','{\"side_loaded\":true}'::jsonb,$5,'attricat.reconcile','1.0.0','draft','running','[]'::jsonb)")
            .bind(application_id).bind(workspace_id).bind(plan_id).bind(Uuid::new_v4()).bind("0".repeat(64)).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO solution_pack_application_steps (application_id,workspace_id,position,plan_id,resource_kind,logical_key,target_id,target_code,state) SELECT $1,$2,m.position,m.plan_id,m.resource_kind,m.logical_key,m.target_id,m.target_code,'pending' FROM solution_pack_plan_mappings m WHERE m.plan_id=$3 ORDER BY m.position")
            .bind(application_id).bind(workspace_id).bind(plan_id).execute(&pool).await.unwrap();

        // Model a server-side successful commit whose client observed a connection
        // error, followed by another applier completing the next step before the
        // first request can reconcile its synthetic commit error.
        let mut concurrent_apply = pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM solution_pack_applications WHERE id=$1 FOR UPDATE")
            .bind(application_id)
            .fetch_one(&mut *concurrent_apply)
            .await
            .unwrap();
        sqlx::query("UPDATE solution_pack_application_steps SET state='completed',result_snapshot='{}'::jsonb,completed_at=clock_timestamp(),updated_at=clock_timestamp() WHERE application_id=$1")
            .bind(application_id)
            .execute(&mut *concurrent_apply)
            .await
            .unwrap();
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let reconciliation = tokio::spawn(async move {
            repository
                .record_solution_pack_failure(
                    application_id,
                    Some(0),
                    &RepositoryError::Database(sqlx::Error::PoolClosed),
                )
                .await
        });
        tokio::task::yield_now().await;
        concurrent_apply.commit().await.unwrap();
        assert!(reconciliation.await.unwrap().unwrap());
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM solution_pack_applications WHERE id=$1"
            )
            .bind(application_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            "running"
        );
        assert_eq!(
            sqlx::query_scalar::<_, Vec<String>>("SELECT array_agg(state ORDER BY position) FROM solution_pack_application_steps WHERE application_id=$1")
                .bind(application_id).fetch_one(&pool).await.unwrap(),
            vec!["completed".to_owned(), "completed".to_owned()]
        );
    }

    /// Creates and publishes version 1 of a record blueprint with one string
    /// `name` attribute.
    async fn publish_name_blueprint(
        repository: &AttricatRepository,
        pool: &PgPool,
        blueprint_id: Uuid,
        code: &str,
        name: &str,
    ) {
        let mut tx = pool.begin().await.unwrap();
        repository
            .create_blueprint_in_transaction(
                &mut tx,
                blueprint_id,
                CreateBlueprint {
                    definition: format!(
                        r#"
format_version: 1
code: '{code}'
name: '{name}'
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#
                    ),
                },
            )
            .await
            .unwrap();
        repository
            .publish_blueprint_in_transaction(&mut tx, blueprint_id, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn insert_sample_lifecycle_fixture(pool: &PgPool, expired: bool) -> (Uuid, Uuid, Uuid) {
        let workspace_id = AttricatRepository::DEFAULT_WORKSPACE_ID;
        let plan_id = Uuid::new_v4();
        let application_id = Uuid::new_v4();
        let target_id = Uuid::new_v4();
        let blueprint_id = Uuid::new_v4();
        let blueprint_code = format!("lifecycle_{}", plan_id.simple());
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        publish_name_blueprint(
            &repository,
            pool,
            blueprint_id,
            &blueprint_code,
            "Lifecycle fixture",
        )
        .await;
        let started_at = if expired {
            Utc::now() - Duration::days(31)
        } else {
            Utc::now()
        };
        let resumable_until = started_at + Duration::days(30);
        sqlx::query("INSERT INTO solution_pack_plans (id,workspace_id,source_kind,source_metadata,archive_sha256,manifest_version,pack_id,pack_name,pack_version,pack_description,host_api,prefix,blueprint_publication,ready,expires_at,sample_data_selected,sample_declaration_sha256,sample_record_count,sample_automation_warning) VALUES ($1,$2,'local_archive','{}'::jsonb,$3,1,$4,'Lifecycle','1.0.0','Lifecycle fixture','^1.0','lifecycle','publish',true,clock_timestamp()+interval '24 hours',true,$5,1,$6)")
            .bind(plan_id).bind(workspace_id).bind("0".repeat(64)).bind(format!("attricat.lifecycle.{plan_id}")).bind("1".repeat(64)).bind(crate::solution_pack_sample_data::SAMPLE_AUTOMATION_WARNING).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO solution_pack_plan_mappings (plan_id,workspace_id,position,resource_kind,logical_key,target_id,target_code,mapping_kind,snapshot) VALUES ($1,$2,0,'sample_record','sample-records/item',$3,'sample_record','create','{}'::jsonb)")
            .bind(plan_id).bind(workspace_id).bind(target_id).execute(pool).await.unwrap();
        sqlx::query(r#"INSERT INTO solution_pack_plan_actions (plan_id,workspace_id,position,resource_kind,logical_key,action,reason_code,summary,normalized_payload,preconditions) VALUES ($1,$2,0,'sample_record','sample-records/item','create','sample_selected','{}'::jsonb,'{}'::jsonb,'[{"kind":"target_absent","resource_kind":"sample_record","code":"sample_record"}]'::jsonb)"#)
            .bind(plan_id).bind(workspace_id).execute(pool).await.unwrap();
        let canonical_input = serde_json::json!({
            "record": {
                "key": "sample-records/item",
                "blueprint": "blueprints/item",
                "facts": [{"attribute":"blueprints/item/attributes/name","value":"Sample lifecycle value"}],
                "relationships": []
            },
            "effective_defaults": []
        });
        let digest = canonical_json_sha256(&canonical_input).unwrap();
        let mut tx = pool.begin().await.unwrap();
        SampleRecordRows {
            positions: vec![0],
            logical_keys: vec!["sample-records/item".to_owned()],
            target_ids: vec![target_id],
            blueprint_logical_keys: vec!["blueprints/item".to_owned()],
            blueprint_ids: vec![blueprint_id],
            blueprint_versions: vec![1],
            digests: vec![digest],
            scalar_counts: vec![1],
            relationship_target_counts: vec![0],
            canonical_inputs: vec![canonical_input],
        }
        .insert(&mut tx, workspace_id, plan_id)
        .await
        .unwrap();
        seal_plan_resource_evidence(&mut tx, workspace_id, plan_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,mapping_snapshot,started_at,resumable_until) VALUES ($1,$2,$3,$4,$4,'local_archive','{}'::jsonb,$5,$6,'1.0.0','publish','running','[]'::jsonb,$7,$8)")
            .bind(application_id).bind(workspace_id).bind(plan_id).bind(Uuid::new_v4()).bind("0".repeat(64)).bind(format!("attricat.lifecycle.{plan_id}")).bind(started_at).bind(resumable_until).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO solution_pack_application_steps (application_id,workspace_id,position,plan_id,resource_kind,logical_key,target_id,target_code,state) VALUES ($1,$2,0,$3,'sample_record','sample-records/item',$4,'sample_record','pending')")
            .bind(application_id).bind(workspace_id).bind(plan_id).bind(target_id).execute(pool).await.unwrap();
        (plan_id, application_id, target_id)
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn sample_retryable_failure_retains_staging_and_resumes_exactly_once(pool: PgPool) {
        let (plan_id, application_id, target_id) =
            insert_sample_lifecycle_fixture(&pool, false).await;
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        assert!(
            !repository
                .record_solution_pack_failure(
                    application_id,
                    Some(0),
                    &RepositoryError::Database(sqlx::Error::PoolClosed),
                )
                .await
                .unwrap()
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM solution_pack_applications WHERE id=$1",
            )
            .bind(application_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            "failed"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            1
        );

        let object_store = crate::storage::FakeObjectStore::available();
        let application = repository
            .apply_solution_pack_plan(plan_id, &object_store)
            .await
            .unwrap();
        assert_eq!(application.state, SolutionPackApplicationState::Completed);
        let retried = repository
            .apply_solution_pack_plan(plan_id, &object_store)
            .await
            .unwrap();
        assert_eq!(retried.state, SolutionPackApplicationState::Completed);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM records WHERE id=$1")
                .bind(target_id)
                .fetch_one(&pool)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM domain_events WHERE aggregate_id=$1 AND event_type='record.created.v1'",
            )
            .bind(target_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            0
        );
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn sample_ambiguous_commit_reconciles_without_duplicate_side_effects(pool: PgPool) {
        let (plan_id, application_id, target_id) =
            insert_sample_lifecycle_fixture(&pool, false).await;
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let object_store = crate::storage::FakeObjectStore::available();
        let mut attempted_position = None;
        assert!(
            repository
                .apply_next_solution_pack_step_inner(
                    application_id,
                    &mut attempted_position,
                    &object_store,
                )
                .await
                .unwrap()
        );
        assert_eq!(attempted_position, Some(0));
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            1,
            "nonterminal committed step must retain staging for reconciliation"
        );
        assert!(
            repository
                .record_solution_pack_failure(
                    application_id,
                    Some(0),
                    &RepositoryError::Database(sqlx::Error::PoolClosed),
                )
                .await
                .unwrap()
        );
        let application = repository
            .apply_solution_pack_plan(plan_id, &object_store)
            .await
            .unwrap();
        assert_eq!(application.state, SolutionPackApplicationState::Completed);
        assert_eq!(application.steps[0].state, SolutionPackStepState::Completed);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM records WHERE id=$1")
                .bind(target_id)
                .fetch_one(&pool)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM domain_events WHERE aggregate_id=$1 AND event_type='record.created.v1'",
            )
            .bind(target_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
            0
        );
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn manual_abandonment_is_terminal_and_scrubs_staging(pool: PgPool) {
        let (plan_id, application_id, _) = insert_sample_lifecycle_fixture(&pool, false).await;
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let application = repository
            .abandon_solution_pack_application(application_id)
            .await
            .unwrap();
        assert_eq!(application.state, SolutionPackApplicationState::Abandoned);
        assert_eq!(application.steps[0].state, SolutionPackStepState::Pending);
        assert!(application.abandoned_at.is_some());
        let staged: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
        )
        .bind(plan_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(staged, 0);
        assert!(matches!(
            repository.prepare_solution_pack_application(plan_id).await,
            Err(RepositoryError::SolutionPackApplicationInvalid)
        ));
        assert_eq!(
            repository
                .abandon_solution_pack_application(application_id)
                .await
                .unwrap()
                .state,
            SolutionPackApplicationState::Abandoned
        );
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn hourly_cleanup_auto_abandons_and_purges_expired_staging(pool: PgPool) {
        let (plan_id, application_id, _) = insert_sample_lifecycle_fixture(&pool, true).await;
        let (unstarted_plan_id, unstarted_application_id, _) =
            insert_sample_lifecycle_fixture(&pool, false).await;
        sqlx::query("DELETE FROM solution_pack_application_steps WHERE application_id=$1")
            .bind(unstarted_application_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM solution_pack_applications WHERE id=$1")
            .bind(unstarted_application_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE solution_pack_plans SET created_at=clock_timestamp()-interval '2 hours',expires_at=clock_timestamp()-interval '1 hour' WHERE id=$1")
            .bind(unstarted_plan_id).execute(&pool).await.unwrap();
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        repository
            .cleanup_solution_pack_sample_staging()
            .await
            .unwrap();
        let (state, diagnostic, abandoned_at) = sqlx::query_as::<
            _,
            (String, Option<String>, Option<DateTime<Utc>>),
        >(
            "SELECT state,diagnostic_code,abandoned_at FROM solution_pack_applications WHERE id=$1",
        )
        .bind(application_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(state, "abandoned");
        assert_eq!(diagnostic.as_deref(), Some("resumability_expired"));
        assert!(abandoned_at.is_some());
        let staged: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
        )
        .bind(plan_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(staged, 0);
        let unstarted_staged: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
        )
        .bind(unstarted_plan_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(unstarted_staged, 0);
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn retry_staleness_atomically_invalidates_and_scrubs_sample_staging(pool: PgPool) {
        for extension_drift in [false, true] {
            let (plan_id, application_id, _) = insert_sample_lifecycle_fixture(&pool, false).await;
            if extension_drift {
                sqlx::query("INSERT INTO solution_pack_plan_extension_requirements (plan_id,workspace_id,position,logical_key,extension_id,version_requirement,required,status,reason_code,installed_release_id,installed_version,installed_state,configuration_matches,evaluation_template) VALUES ($1,$2,0,'extensions/drift','example.drift','^1.0',true,'satisfied','satisfied',$3,'1.0.0','enabled',true,'{}'::jsonb)")
                    .bind(plan_id)
                    .bind(AttricatRepository::DEFAULT_WORKSPACE_ID)
                    .bind(Uuid::new_v4())
                    .execute(&pool)
                    .await
                    .unwrap();
                // Reviewed evidence: the drift is in the workspace, not the plan.
                let mut seal = pool.begin().await.unwrap();
                seal_plan_resource_evidence(
                    &mut seal,
                    AttricatRepository::DEFAULT_WORKSPACE_ID,
                    plan_id,
                )
                .await
                .unwrap();
                seal.commit().await.unwrap();
            } else {
                sqlx::query("UPDATE solution_pack_application_steps SET state='completed',result_snapshot='{}'::jsonb,completed_at=clock_timestamp() WHERE application_id=$1")
                    .bind(application_id).execute(&pool).await.unwrap();
            }
            let repository =
                AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
            let result = repository.prepare_solution_pack_application(plan_id).await;
            assert!(
                matches!(result, Err(RepositoryError::SolutionPackPlanStale)),
                "unexpected retry result: {result:?}"
            );
            let state: String =
                sqlx::query_scalar("SELECT state FROM solution_pack_applications WHERE id=$1")
                    .bind(application_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(state, "invalid");
            let staged: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
            )
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(staged, 0);
        }
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn sample_expiry_cleanup_skips_a_plan_locked_for_application_start(pool: PgPool) {
        let (plan_id, application_id, _) = insert_sample_lifecycle_fixture(&pool, false).await;
        sqlx::query("DELETE FROM solution_pack_application_steps WHERE application_id=$1")
            .bind(application_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM solution_pack_applications WHERE id=$1")
            .bind(application_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE solution_pack_plans SET created_at=clock_timestamp()-interval '2 hours',expires_at=clock_timestamp()-interval '1 second' WHERE id=$1")
            .bind(plan_id).execute(&pool).await.unwrap();

        let mut prepare = pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM solution_pack_plans WHERE id=$1 FOR UPDATE")
            .bind(plan_id)
            .execute(&mut *prepare)
            .await
            .unwrap();
        let cleanup_repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let cleanup = tokio::spawn(async move {
            cleanup_repository
                .cleanup_solution_pack_sample_staging()
                .await
        });
        cleanup.await.unwrap().unwrap();
        let request_id = Uuid::new_v4();
        sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,mapping_snapshot,resumable_until) VALUES ($1,$2,$3,$4,$4,'local_archive','{}'::jsonb,$5,$6,'1.0.0','publish','running','[]'::jsonb,clock_timestamp()+interval '30 days')")
            .bind(application_id).bind(AttricatRepository::DEFAULT_WORKSPACE_ID).bind(plan_id).bind(request_id).bind("0".repeat(64)).bind(format!("attricat.lifecycle.{plan_id}")).execute(&mut *prepare).await.unwrap();
        prepare.commit().await.unwrap();
        let staged: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM solution_pack_plan_sample_records WHERE plan_id=$1",
        )
        .bind(plan_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(staged, 1);
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn abandonment_uses_application_lock_and_step_timeouts(pool: PgPool) {
        let (_, application_id, _) = insert_sample_lifecycle_fixture(&pool, false).await;
        let mut timeout_tx = pool.begin().await.unwrap();
        set_solution_pack_transaction_timeouts(&mut timeout_tx)
            .await
            .unwrap();
        let lock_timeout: String = sqlx::query_scalar("SHOW lock_timeout")
            .fetch_one(&mut *timeout_tx)
            .await
            .unwrap();
        let statement_timeout: String = sqlx::query_scalar("SHOW statement_timeout")
            .fetch_one(&mut *timeout_tx)
            .await
            .unwrap();
        assert_eq!(lock_timeout, "5min");
        assert_eq!(statement_timeout, "5min");
        timeout_tx.rollback().await.unwrap();

        let mut active_step = pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM solution_pack_applications WHERE id=$1 FOR UPDATE")
            .bind(application_id)
            .execute(&mut *active_step)
            .await
            .unwrap();
        let repository =
            AttricatRepository::new(pool.clone(), AttricatRepository::DEFAULT_WORKSPACE_ID);
        let abandon = tokio::spawn(async move {
            repository
                .abandon_solution_pack_application(application_id)
                .await
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !abandon.is_finished(),
            "abandonment bypassed the application lock"
        );
        active_step.rollback().await.unwrap();
        assert_eq!(
            abandon.await.unwrap().unwrap().state,
            SolutionPackApplicationState::Abandoned
        );
    }
}
