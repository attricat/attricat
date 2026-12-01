//! Planning: a validated pack and a snapshot of workspace facts become a
//! reviewable plan of mappings and actions. Planning never reads or writes the
//! workspace itself.

use attricat_domain::states::ExtensionState;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attricat_blueprint::BlueprintKind;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    MAX_IDENTIFIER_BYTES, MAX_SOLUTION_PACK_BLUEPRINTS, MAX_SOLUTION_PACK_PREFIX_BYTES,
    MAX_SOLUTION_PACK_PRESENTATION_ASSETS, SolutionPackBlueprint, SolutionPackError,
    SolutionPackExploreNavigation, SolutionPackExtensionLayout, SolutionPackExtensionRequirement,
    SolutionPackManifest, SolutionPackResource, ValidatedSolutionPack,
    blueprints::visit_embedded_predicate_blueprint_codes,
    guidance::{json_deep_contains, resolve_configuration_template},
    invalid, is_valid_stable_code, parse_version_req, resource_code,
};
use crate::{
    extensions::{ExtensionLayoutPlacement, classify_extension_layout_placement},
    solution_pack_seeds::{
        DependentPlanInput, SeedWorkspaceSnapshot, plan_contexts, plan_dependents,
        plan_prerequisites,
    },
};

attricat_domain::code_enum! {
    /// Whether applying a plan leaves its blueprints as drafts or publishes
    /// them.
    pub enum BlueprintPublication (UnknownBlueprintPublication: "blueprint publication") {
        Draft => "draft",
        Publish => "publish",
    }
}

#[derive(Clone, Debug)]
pub struct InstalledExtensionSnapshot {
    pub installed_release_id: uuid::Uuid,
    pub version: String,
    pub state: ExtensionState,
    pub configuration: Value,
    pub policy_compatible: bool,
    /// Stable contribution key to its manifest-declared outlet.
    pub contributions: BTreeMap<String, String>,
    /// Stable contribution key to the blueprint view it declares, if any.
    pub contribution_views: BTreeMap<String, Option<String>>,
    /// An official-registry release that applying the plan will install,
    /// configure, grant, and enable. Its `installed_release_id` is reserved for
    /// that installation and `configuration` is the configuration it receives.
    pub pending_install: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanningExploreNavigationEntry {
    pub blueprint_code: String,
    pub visible_to_role_codes: Vec<String>,
    pub section: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BlueprintMappingRequest {
    pub key: String,
    pub code: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PresentationAssetMappingRequest {
    pub key: String,
    pub id: uuid::Uuid,
}

#[derive(Clone, Debug)]
pub struct ExistingPresentationAssetSnapshot {
    pub id: uuid::Uuid,
    pub purpose: String,
    pub media_type: String,
    pub byte_size: i64,
    pub sha256: String,
}

#[derive(Clone, Debug)]
pub struct ExistingBlueprintSnapshot {
    pub id: uuid::Uuid,
    pub code: String,
    pub version: i64,
    pub kind: String,
    /// Hash of the stored definition after the same YAML parse/serialize
    /// canonicalization used for normalized pack definitions.
    pub canonical_definition_hash: String,
    /// Raw stored-source hash retained as immutable stale evidence.
    pub definition_hash: String,
}

#[derive(Debug)]
pub struct PlanningWorkspaceSnapshot {
    pub workspace_id: uuid::Uuid,
    /// How many catalog resets the workspace has had; see [`TargetIdScope`].
    pub catalog_epoch: i64,
    pub physical_codes: BTreeSet<String>,
    /// Explicit selections keyed by pack-local blueprint key. Missing targets
    /// are rejected before the planner is called; the planner never searches.
    pub existing_blueprints: BTreeMap<String, ExistingBlueprintSnapshot>,
    pub existing_presentation_assets: BTreeMap<String, ExistingPresentationAssetSnapshot>,
    pub installed_extensions: BTreeMap<String, InstalledExtensionSnapshot>,
    pub explore_navigation: Vec<PlanningExploreNavigationEntry>,
    pub explore_navigation_valid: bool,
    pub extension_layout: Value,
    pub extension_layout_valid: bool,
    pub role_codes: BTreeSet<String>,
    pub published_record_codes: BTreeSet<String>,
    pub seed: SeedWorkspaceSnapshot,
}

impl PlanningWorkspaceSnapshot {
    pub(crate) fn target_id_scope(&self) -> TargetIdScope {
        TargetIdScope {
            workspace_id: self.workspace_id,
            catalog_epoch: self.catalog_epoch,
        }
    }
}

/// What a pack's generated target IDs are unique to: the workspace, and its
/// catalog epoch. A catalog reset advances the epoch, so re-applying a pack
/// after one creates new IDs, and nothing cached under the IDs the reset
/// deleted, such as an immutable published revision, is served for them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TargetIdScope {
    pub workspace_id: uuid::Uuid,
    pub catalog_epoch: i64,
}

/// A persisted kind or action that no variant names.
#[derive(Debug, thiserror::Error)]
#[error("unknown persisted solution-pack value '{0}'")]
pub struct UnknownPlanValue(pub String);

/// The kind of resource a plan maps or acts on. Persisted as the
/// `resource_kind` of plan mappings, plan actions and application steps.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PlanResourceKind {
    Blueprint,
    PresentationAsset,
    WorkspaceSetting,
    Prerequisite,
    Context,
    PublicationChannel,
    Rule,
    Workflow,
    SavedSearch,
    SampleRecord,
}

impl PlanResourceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blueprint => "blueprint",
            Self::PresentationAsset => "presentation_asset",
            Self::WorkspaceSetting => "workspace_setting",
            Self::Prerequisite => "prerequisite",
            Self::Context => "context",
            Self::PublicationChannel => "publication_channel",
            Self::Rule => "rule",
            Self::Workflow => "workflow",
            Self::SavedSearch => "saved_search",
            Self::SampleRecord => "sample_record",
        }
    }
}

impl TryFrom<String> for PlanResourceKind {
    type Error = UnknownPlanValue;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "blueprint" => Ok(Self::Blueprint),
            "presentation_asset" => Ok(Self::PresentationAsset),
            "workspace_setting" => Ok(Self::WorkspaceSetting),
            "prerequisite" => Ok(Self::Prerequisite),
            "context" => Ok(Self::Context),
            "publication_channel" => Ok(Self::PublicationChannel),
            "rule" => Ok(Self::Rule),
            "workflow" => Ok(Self::Workflow),
            "saved_search" => Ok(Self::SavedSearch),
            "sample_record" => Ok(Self::SampleRecord),
            _ => Err(UnknownPlanValue(value)),
        }
    }
}

/// How a plan mapping chooses its workspace target.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MappingKind {
    /// An existing workspace resource selected explicitly or by a prerequisite.
    Existing,
    /// A resource the plan creates under a generated identity.
    Create,
    /// A workspace-wide setting.
    Workspace,
}

impl MappingKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Existing => "existing",
            Self::Create => "create",
            Self::Workspace => "workspace",
        }
    }
}

impl TryFrom<String> for MappingKind {
    type Error = UnknownPlanValue;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "existing" => Ok(Self::Existing),
            "create" => Ok(Self::Create),
            "workspace" => Ok(Self::Workspace),
            _ => Err(UnknownPlanValue(value)),
        }
    }
}

/// What applying a plan does with one resource. Persisted as the `action` of
/// plan actions.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanActionKind {
    Create,
    Map,
    Append,
    Satisfied,
    Skip,
    Conflict,
    Blocked,
}

impl PlanActionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Map => "map",
            Self::Append => "append",
            Self::Satisfied => "satisfied",
            Self::Skip => "skip",
            Self::Conflict => "conflict",
            Self::Blocked => "blocked",
        }
    }

    /// Whether a plan containing this action can be applied.
    pub const fn is_applicable(self) -> bool {
        !matches!(self, Self::Conflict | Self::Blocked)
    }

    /// Whether the resource's target exists once the plan is applied, so
    /// other resources can depend on it.
    pub const fn provides_target(self) -> bool {
        matches!(self, Self::Create | Self::Map)
    }
}

impl TryFrom<String> for PlanActionKind {
    type Error = UnknownPlanValue;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "create" => Ok(Self::Create),
            "map" => Ok(Self::Map),
            "append" => Ok(Self::Append),
            "satisfied" => Ok(Self::Satisfied),
            "skip" => Ok(Self::Skip),
            "conflict" => Ok(Self::Conflict),
            "blocked" => Ok(Self::Blocked),
            _ => Err(UnknownPlanValue(value)),
        }
    }
}

attricat_domain::code_enum! {
    /// Whether a plan's extension requirement is met.
    pub enum RequirementStatus (UnknownRequirementStatus: "extension requirement status") {
        Satisfied => "satisfied",
        /// Met once applying the plan installs a registry release.
        Install => "install",
        /// A required extension is missing or unusable; the plan cannot apply.
        Blocked => "blocked",
        /// An optional extension is missing or unusable.
        Skipped => "skipped",
    }
}

/// A planned action and its reason code.
pub(crate) type Outcome = (PlanActionKind, &'static str);

#[derive(Clone, Debug)]
pub struct PlannedMapping {
    pub resource_kind: PlanResourceKind,
    pub logical_key: String,
    pub target_id: uuid::Uuid,
    pub target_code: String,
    pub target_version: Option<i64>,
    pub mapping_kind: MappingKind,
    pub snapshot: Value,
}

#[derive(Clone, Debug)]
pub struct PlannedAction {
    pub resource_kind: PlanResourceKind,
    pub logical_key: String,
    pub action: PlanActionKind,
    pub reason_code: &'static str,
    pub summary: Value,
    pub normalized_payload: Option<Value>,
    pub preconditions: Value,
}

#[derive(Clone, Debug)]
pub struct PlannedExtensionRequirement {
    pub logical_key: String,
    pub extension_id: String,
    pub version_requirement: String,
    pub required: bool,
    pub configuration_template_path: Option<String>,
    pub configuration_template_sha256: Option<String>,
    pub status: RequirementStatus,
    pub reason_code: &'static str,
    pub installed_release_id: Option<uuid::Uuid>,
    pub installed_version: Option<String>,
    pub installed_state: Option<ExtensionState>,
    pub configuration_matches: Option<bool>,
    pub evaluation_template: Value,
}

#[derive(Debug)]
pub struct SolutionPackPlanDraft {
    pub ready: bool,
    pub mappings: Vec<PlannedMapping>,
    pub actions: Vec<PlannedAction>,
    pub extension_requirements: Vec<PlannedExtensionRequirement>,
    /// Canonical physical definitions computed from the current archive and
    /// this plan's exact logical-key mappings. This is repository-only release
    /// evidence and is not itself persisted as an executable payload.
    pub blueprint_canonical_definition_hashes: BTreeMap<String, String>,
}

impl SolutionPackPlanDraft {
    /// Whether every action and required extension allows applying the plan.
    pub fn is_applicable(&self) -> bool {
        self.actions
            .iter()
            .all(|action| action.action.is_applicable())
            && self
                .extension_requirements
                .iter()
                .all(|requirement| requirement.status != RequirementStatus::Blocked)
    }
}

pub fn evaluate_extension_requirement(
    requirement: &SolutionPackExtensionRequirement,
    template: Option<&Value>,
    installed: Option<&InstalledExtensionSnapshot>,
) -> PlannedExtensionRequirement {
    // A release the plan installs receives the plan's template itself.
    let configuration_matches = installed.map(|installed| {
        installed.pending_install
            || template
                .is_none_or(|template| json_deep_contains(&installed.configuration, template))
    });
    let reason_code = match installed {
        None => "missing",
        Some(installed)
            if Version::parse(&installed.version).map_or(true, |version| {
                !parse_version_req(&requirement.version)
                    .expect("requirement version validated")
                    .matches(&version)
            }) =>
        {
            "incompatible_version"
        }
        Some(installed) if installed.state == ExtensionState::Quarantined => "quarantined",
        Some(installed) if !installed.policy_compatible => "policy_incompatible",
        Some(_) if configuration_matches != Some(true) => "configuration_mismatch",
        Some(_) => "satisfied",
    };
    let pending_install = installed.is_some_and(|installed| installed.pending_install);
    let reason_code = if pending_install && reason_code == "satisfied" {
        "install"
    } else {
        reason_code
    };
    // A pending release is not installed yet, so it reports no installed state.
    let installed = installed.filter(|installed| !installed.pending_install);
    let configuration_matches = if pending_install {
        None
    } else {
        configuration_matches
    };
    let status = match reason_code {
        "satisfied" => RequirementStatus::Satisfied,
        "install" => RequirementStatus::Install,
        _ if requirement.required => RequirementStatus::Blocked,
        _ => RequirementStatus::Skipped,
    };
    PlannedExtensionRequirement {
        logical_key: requirement.key.clone(),
        extension_id: requirement.id.clone(),
        version_requirement: requirement.version.clone(),
        required: requirement.required,
        configuration_template_path: requirement
            .configuration_template
            .as_ref()
            .map(|reference| reference.path.clone()),
        configuration_template_sha256: requirement
            .configuration_template
            .as_ref()
            .map(|reference| reference.sha256.clone()),
        status,
        reason_code,
        installed_release_id: installed.map(|installed| installed.installed_release_id),
        installed_version: installed.map(|installed| installed.version.clone()),
        installed_state: installed.map(|installed| installed.state),
        configuration_matches,
        evaluation_template: template.cloned().unwrap_or_else(|| serde_json::json!({})),
    }
}

fn extension_requirement_for_contribution<'a>(
    manifest: &'a SolutionPackManifest,
    contribution: &str,
) -> &'a SolutionPackExtensionRequirement {
    let extension_id = contribution
        .split_once(':')
        .map(|(extension_id, _)| extension_id)
        .expect("validated contribution key");
    manifest
        .extensions
        .iter()
        .find(|requirement| requirement.id == extension_id)
        .expect("validated contribution has an extension requirement")
}

fn contribution_unmet_reason(
    requirement: &SolutionPackExtensionRequirement,
    contribution: &str,
    outlet: &str,
    installed: Option<&InstalledExtensionSnapshot>,
) -> Option<&'static str> {
    let installed = installed?;
    let version_matches = Version::parse(&installed.version).is_ok_and(|version| {
        parse_version_req(&requirement.version)
            .expect("validated extension requirement")
            .matches(&version)
    });
    if !version_matches {
        return Some("incompatible_version");
    }
    if installed.state == ExtensionState::Quarantined {
        return Some("quarantined");
    }
    if !installed.policy_compatible {
        return Some("policy_incompatible");
    }
    match installed.contributions.get(contribution) {
        None => Some("contribution_missing"),
        Some(declared_outlet) if declared_outlet != outlet => Some("outlet_mismatch"),
        Some(_) => None,
    }
}

fn contribution_availability_reason(
    requirement: &SolutionPackExtensionRequirement,
    contribution: &str,
    outlet: &str,
    installed: Option<&InstalledExtensionSnapshot>,
) -> Option<&'static str> {
    if installed.is_none() {
        Some("missing")
    } else {
        contribution_unmet_reason(requirement, contribution, outlet, installed)
    }
}

pub fn validate_presentation_asset_mapping_requests(
    pack: &ValidatedSolutionPack,
    mappings: &[PresentationAssetMappingRequest],
) -> Result<(), SolutionPackError> {
    if mappings.len() > MAX_SOLUTION_PACK_PRESENTATION_ASSETS {
        return invalid("too many presentation asset mappings");
    }
    let declared = pack
        .manifest()
        .resources
        .presentation_assets
        .iter()
        .map(|resource| resource.key.as_str())
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    for mapping in mappings {
        if !declared.contains(mapping.key.as_str()) {
            return invalid(format!(
                "unknown presentation asset mapping key '{}'",
                mapping.key
            ));
        }
        if !seen.insert(mapping.key.as_str()) {
            return invalid(format!(
                "duplicate presentation asset mapping key '{}'",
                mapping.key
            ));
        }
    }
    Ok(())
}

pub fn validate_blueprint_mapping_requests(
    pack: &ValidatedSolutionPack,
    mappings: &[BlueprintMappingRequest],
) -> Result<(), SolutionPackError> {
    if mappings.len() > MAX_SOLUTION_PACK_BLUEPRINTS {
        return invalid("too many blueprint mappings");
    }
    let declared = pack
        .manifest()
        .resources
        .blueprints
        .iter()
        .map(|resource| resource.key.as_str())
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    for mapping in mappings {
        if !declared.contains(mapping.key.as_str()) {
            return invalid(format!("unknown blueprint mapping key '{}'", mapping.key));
        }
        if !seen.insert(mapping.key.as_str()) {
            return invalid(format!("duplicate blueprint mapping key '{}'", mapping.key));
        }
        if pack
            .manifest()
            .resources
            .blueprints
            .iter()
            .any(|resource| resource.key == mapping.key && resource.reuse.is_some())
        {
            return invalid(format!(
                "blueprint '{}' is reused from a prerequisite and cannot be mapped explicitly",
                mapping.key
            ));
        }
        if mapping.code.len() > MAX_IDENTIFIER_BYTES || !is_valid_stable_code(&mapping.code) {
            return invalid(format!(
                "invalid existing blueprint code for '{}'",
                mapping.key
            ));
        }
    }
    Ok(())
}

/// Builds a plan from an already validated local archive and an explicit set
/// of previously resolved existing-blueprint selections. No selection is ever
/// inferred from a code collision.
pub fn build_solution_pack_plan(
    pack: &ValidatedSolutionPack,
    prefix: &str,
    publication: BlueprintPublication,
    workspace: &PlanningWorkspaceSnapshot,
) -> Result<SolutionPackPlanDraft, SolutionPackError> {
    validate_plan_prefix(prefix)?;
    let manifest = pack.manifest();

    let (prerequisite_mappings, prerequisite_actions, prerequisite_outcomes) = plan_prerequisites(
        pack,
        prefix,
        publication,
        workspace.target_id_scope(),
        &workspace.seed,
    );
    let mut mappings_by_key = plan_resource_mappings(pack, prefix, publication, workspace)?;
    let view_extensions = plan_view_extensions(pack, workspace);
    let mut blueprints = plan_blueprint_outcomes(
        pack,
        publication,
        workspace,
        &mappings_by_key,
        &prerequisite_outcomes,
    )?;

    let created_blueprint_codes = mappings_by_key
        .values()
        .filter(|mapping| {
            mapping.resource_kind == PlanResourceKind::Blueprint
                && mapping.mapping_kind == MappingKind::Create
        })
        .map(|mapping| mapping.target_code.clone())
        .collect::<BTreeSet<_>>();
    let (context_mappings, context_actions, planned_contexts) = plan_contexts(
        pack,
        prefix,
        publication,
        workspace.target_id_scope(),
        &workspace.physical_codes,
        &created_blueprint_codes,
        &workspace.seed,
    )?;
    let (dependent_mappings, dependent_actions) = plan_dependents(&DependentPlanInput {
        pack,
        prefix,
        publication,
        target_ids: workspace.target_id_scope(),
        seed: &workspace.seed,
        blueprint_outcomes: &blueprints.outcomes,
        blueprint_mappings: &mappings_by_key,
        contexts: &planned_contexts,
    })?;
    for mapping in prerequisite_mappings
        .into_iter()
        .chain(context_mappings)
        .chain(dependent_mappings)
    {
        mappings_by_key.insert(mapping.logical_key.clone(), mapping);
    }

    // Prerequisites and contexts come first: blueprints, samples, rules and
    // saved searches may depend on them.
    let mut actions = prerequisite_actions;
    actions.extend(context_actions);
    actions.extend(plan_blueprint_actions(
        pack,
        publication,
        workspace,
        &mappings_by_key,
        &view_extensions,
        &mut blueprints,
    )?);
    actions.extend(plan_presentation_asset_actions(
        pack,
        workspace,
        &mappings_by_key,
    ));

    let extension_requirements = manifest
        .extensions
        .iter()
        .map(|requirement| {
            // Blueprint references become the codes this plan gives them.
            let template = pack
                .configuration_template(&requirement.key)
                .map(|template| {
                    resolve_configuration_template(template, &|key| {
                        mappings_by_key
                            .get(key)
                            .map(|mapping| mapping.target_code.clone())
                    })
                });
            evaluate_extension_requirement(
                requirement,
                template.as_ref(),
                workspace.installed_extensions.get(&requirement.id),
            )
        })
        .collect::<Vec<_>>();
    if let Some(navigation) = pack.explore_navigation() {
        let resource = workspace_setting_resource(manifest, EXPLORE_NAVIGATION_KEY);
        if !workspace.explore_navigation_valid {
            // The current navigation must be repaired before anything else
            // about workspace settings can be planned.
            actions.push(invalid_workspace_setting_action(
                resource,
                "explore_navigation",
                "invalid_current_navigation",
            ));
            actions.extend(dependent_actions);
            return Ok(SolutionPackPlanDraft {
                ready: false,
                mappings: mappings_by_key.into_values().collect(),
                actions,
                extension_requirements,
                blueprint_canonical_definition_hashes: blueprints.canonical_definition_hashes,
            });
        }
        actions.push(plan_explore_navigation_action(
            navigation,
            resource,
            publication,
            workspace,
            &mappings_by_key,
            &blueprints.outcomes,
        ));
    }
    if let Some(entries) = pack.lexicon() {
        actions.push(plan_lexicon_action(
            entries,
            workspace_setting_resource(manifest, LEXICON_KEY),
        ));
    }
    if let Some(layout) = pack.extension_layout() {
        let resource = workspace_setting_resource(manifest, EXTENSION_LAYOUT_KEY);
        actions.push(if workspace.extension_layout_valid {
            plan_extension_layout_action(layout, resource, manifest, workspace)
        } else {
            invalid_workspace_setting_action(
                resource,
                "extension_layout",
                "invalid_current_extension_layout",
            )
        });
    }
    actions.extend(dependent_actions);

    let mut draft = SolutionPackPlanDraft {
        ready: false,
        mappings: mappings_by_key.into_values().collect(),
        actions,
        extension_requirements,
        blueprint_canonical_definition_hashes: blueprints.canonical_definition_hashes,
    };
    draft.ready = draft.is_applicable();
    Ok(draft)
}

/// The workspace code a plan generates for a pack resource that it creates:
/// the plan prefix and the resource's pack-local code.
pub fn physical_code(prefix: &str, logical_key: &str) -> Result<String, SolutionPackError> {
    let code = format!("{prefix}_{}", resource_code(logical_key));
    if code.len() > MAX_IDENTIFIER_BYTES || !is_valid_stable_code(&code) {
        return invalid(format!(
            "prefix produces an invalid physical code for '{logical_key}'"
        ));
    }
    Ok(code)
}

const EXPLORE_NAVIGATION_KEY: &str = "workspace/explore-navigation";
const LEXICON_KEY: &str = "workspace/lexicon";
const EXTENSION_LAYOUT_KEY: &str = "workspace/extension-layout";

fn validated_blueprint<'a>(
    pack: &'a ValidatedSolutionPack,
    key: &str,
) -> &'a SolutionPackBlueprint {
    pack.blueprint(key).expect("validated blueprint exists")
}

fn workspace_setting_resource<'a>(
    manifest: &'a SolutionPackManifest,
    key: &str,
) -> &'a SolutionPackResource {
    manifest
        .resources
        .workspace_settings
        .iter()
        .find(|resource| resource.key == key)
        .expect("validated workspace setting has a manifest resource")
}

/// Maps every blueprint, presentation asset and workspace setting to its
/// workspace target: an explicit selection or a generated identity.
fn plan_resource_mappings(
    pack: &ValidatedSolutionPack,
    prefix: &str,
    publication: BlueprintPublication,
    workspace: &PlanningWorkspaceSnapshot,
) -> Result<BTreeMap<String, PlannedMapping>, SolutionPackError> {
    let manifest = pack.manifest();
    let target_id = |key: &str| {
        deterministic_target_id(workspace.target_id_scope(), pack, prefix, publication, key)
    };
    let mut mappings = BTreeMap::new();
    for resource in &manifest.resources.blueprints {
        let logical_key = &resource.key;
        let mapping = if let Some(existing) = workspace.existing_blueprints.get(logical_key) {
            PlannedMapping {
                resource_kind: PlanResourceKind::Blueprint,
                logical_key: logical_key.clone(),
                target_id: existing.id,
                target_code: existing.code.clone(),
                target_version: Some(existing.version),
                mapping_kind: MappingKind::Existing,
                snapshot: serde_json::json!({
                    "id": existing.id,
                    "code": existing.code,
                    "version": existing.version,
                    "kind": existing.kind,
                    "canonical_definition_hash": existing.canonical_definition_hash,
                    "definition_hash": existing.definition_hash,
                    "status": "published",
                    "deleted": false,
                }),
            }
        } else {
            let generated_code = physical_code(prefix, logical_key)?;
            PlannedMapping {
                resource_kind: PlanResourceKind::Blueprint,
                logical_key: logical_key.clone(),
                target_id: target_id(logical_key),
                snapshot: serde_json::json!({"code": generated_code, "version": 1}),
                target_code: generated_code,
                target_version: Some(1),
                mapping_kind: MappingKind::Create,
            }
        };
        mappings.insert(logical_key.clone(), mapping);
    }
    for resource in &manifest.resources.presentation_assets {
        let validated_asset = pack
            .presentation_asset(&resource.key)
            .expect("validated presentation asset exists");
        let existing = workspace.existing_presentation_assets.get(&resource.key);
        let (target_id, mapping_kind, snapshot) = match existing {
            Some(existing) => (
                existing.id,
                MappingKind::Existing,
                serde_json::json!({
                    "id": existing.id,
                    "purpose": existing.purpose,
                    "media_type": existing.media_type,
                    "byte_size": existing.byte_size,
                    "sha256": existing.sha256,
                    "source_sha256": validated_asset.source_sha256,
                }),
            ),
            None => (
                target_id(&resource.key),
                MappingKind::Create,
                serde_json::json!({}),
            ),
        };
        mappings.insert(
            resource.key.clone(),
            PlannedMapping {
                resource_kind: PlanResourceKind::PresentationAsset,
                logical_key: resource.key.clone(),
                target_id,
                target_code: "presentation_asset".to_owned(),
                target_version: None,
                mapping_kind,
                snapshot,
            },
        );
    }
    let settings = [
        (
            pack.explore_navigation().is_some(),
            EXPLORE_NAVIGATION_KEY,
            "explore_navigation",
        ),
        (pack.lexicon().is_some(), LEXICON_KEY, "lexicon"),
        (
            pack.extension_layout().is_some(),
            EXTENSION_LAYOUT_KEY,
            "extension_layout",
        ),
    ];
    for (_, key, setting) in settings.into_iter().filter(|(declared, ..)| *declared) {
        mappings.insert(
            key.to_owned(),
            PlannedMapping {
                resource_kind: PlanResourceKind::WorkspaceSetting,
                logical_key: key.to_owned(),
                target_id: workspace.workspace_id,
                target_code: setting.to_owned(),
                target_version: None,
                mapping_kind: MappingKind::Workspace,
                snapshot: serde_json::json!({ "setting": setting }),
            },
        );
    }
    Ok(mappings)
}

/// How a blueprint view's `extensions` entry stands in the workspace, as
/// the plan reports it in `summary.view_extensions[].status`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ViewExtensionStatus {
    Available,
    ExtensionNotInstalled,
    ExtensionNotEnabled,
    ContributionMissing,
    ContributionHasNoView,
    ContributionTargetsOtherView,
}

impl ViewExtensionStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::ExtensionNotInstalled => "extension_not_installed",
            Self::ExtensionNotEnabled => "extension_not_enabled",
            Self::ContributionMissing => "contribution_missing",
            Self::ContributionHasNoView => "contribution_has_no_view",
            Self::ContributionTargetsOtherView => "contribution_targets_other_view",
        }
    }

    /// Only a contribution that exists but targets another view, or declares
    /// none, is a warning: the host ignores entries for missing or disabled
    /// extensions, so a pack may list extensions installed later or
    /// separately.
    const fn is_warning(self) -> bool {
        matches!(
            self,
            Self::ContributionHasNoView | Self::ContributionTargetsOtherView
        )
    }
}

fn view_extension_status(
    view: &str,
    entry: &str,
    workspace: &PlanningWorkspaceSnapshot,
) -> ViewExtensionStatus {
    let (extension_id, contribution_id) =
        attricat_blueprint::view_extension_key(entry).expect("validated view extension entry");
    let Some(installed) = workspace.installed_extensions.get(extension_id) else {
        return ViewExtensionStatus::ExtensionNotInstalled;
    };
    if installed.state != ExtensionState::Enabled && !installed.pending_install {
        return ViewExtensionStatus::ExtensionNotEnabled;
    }
    match installed
        .contribution_views
        .get(&format!("{extension_id}:{contribution_id}"))
    {
        None => ViewExtensionStatus::ContributionMissing,
        Some(None) => ViewExtensionStatus::ContributionHasNoView,
        Some(Some(declared)) if declared != view => {
            ViewExtensionStatus::ContributionTargetsOtherView
        }
        Some(Some(_)) => ViewExtensionStatus::Available,
    }
}

/// Per-blueprint evidence for the `extensions` its views list.
fn plan_view_extensions(
    pack: &ValidatedSolutionPack,
    workspace: &PlanningWorkspaceSnapshot,
) -> HashMap<String, Vec<Value>> {
    pack.manifest()
        .resources
        .blueprints
        .iter()
        .map(|resource| {
            let evidence = validated_blueprint(pack, &resource.key)
                .view_extensions()
                .iter()
                .map(|(view, entry)| {
                    let status = view_extension_status(view, entry, workspace);
                    serde_json::json!({
                        "view": view,
                        "contribution": entry,
                        "status": status.as_str(),
                        "warning": status.is_warning(),
                    })
                })
                .collect();
            (resource.key.clone(), evidence)
        })
        .collect()
}

/// Blueprint outcomes and the normalized definitions they were decided from.
struct PlannedBlueprints {
    outcomes: HashMap<String, Outcome>,
    /// Normalized create payloads, by blueprint key.
    payloads: HashMap<String, Value>,
    canonical_definition_hashes: BTreeMap<String, String>,
}

fn plan_blueprint_outcomes(
    pack: &ValidatedSolutionPack,
    publication: BlueprintPublication,
    workspace: &PlanningWorkspaceSnapshot,
    mappings: &BTreeMap<String, PlannedMapping>,
    prerequisite_outcomes: &BTreeMap<String, Outcome>,
) -> Result<PlannedBlueprints, SolutionPackError> {
    let manifest = pack.manifest();
    let mut generated_code_counts = HashMap::<&str, usize>::new();
    for resource in manifest
        .resources
        .blueprints
        .iter()
        .filter(|resource| resource.required)
    {
        *generated_code_counts
            .entry(&mappings[&resource.key].target_code)
            .or_default() += 1;
    }

    let mut planned = PlannedBlueprints {
        outcomes: HashMap::new(),
        payloads: HashMap::new(),
        canonical_definition_hashes: BTreeMap::new(),
    };
    for resource in &manifest.resources.blueprints {
        let logical_key = &resource.key;
        let blueprint = validated_blueprint(pack, logical_key);
        let mapping = &mappings[logical_key];
        let normalized = normalized_blueprint_payload(blueprint, mappings, publication)?;
        let canonical_definition_hash = attricat_blueprint::canonical_definition_hash(
            normalized["definition"]
                .as_str()
                .expect("normalized blueprint definition is a string"),
        )
        .expect("normalized blueprint definition is YAML");
        let explicitly_mapped = mapping.mapping_kind == MappingKind::Existing;
        let mapping_compatible = explicitly_mapped && {
            let existing = &workspace.existing_blueprints[logical_key];
            existing.canonical_definition_hash == canonical_definition_hash
                && existing.kind == blueprint_kind_name(blueprint.kind())
        };
        planned
            .canonical_definition_hashes
            .insert(logical_key.clone(), canonical_definition_hash);
        planned.payloads.insert(logical_key.clone(), normalized);

        let prerequisite_available = resource.reuse.as_ref().map(|reuse| {
            prerequisite_outcomes
                .get(&reuse.prerequisite)
                .is_some_and(|(action, _)| *action == PlanActionKind::Map)
        });
        let outcome = if prerequisite_available == Some(false) {
            (PlanActionKind::Blocked, "prerequisite_unavailable")
        } else if prerequisite_available == Some(true) && !explicitly_mapped {
            (
                PlanActionKind::Blocked,
                "prerequisite_blueprint_unavailable",
            )
        } else if prerequisite_available == Some(true) && !mapping_compatible {
            (
                PlanActionKind::Conflict,
                "prerequisite_blueprint_incompatible",
            )
        } else if prerequisite_available == Some(true) {
            (PlanActionKind::Map, "prerequisite_blueprint_match")
        } else if !resource.required && !explicitly_mapped {
            (PlanActionKind::Skip, "optional_not_selected")
        } else if explicitly_mapped && !mapping_compatible {
            (PlanActionKind::Conflict, "existing_blueprint_incompatible")
        } else if explicitly_mapped {
            (PlanActionKind::Map, "exact_blueprint_match")
        } else if generated_code_counts[mapping.target_code.as_str()] > 1 {
            (PlanActionKind::Conflict, "duplicate_target_code")
        } else if workspace.physical_codes.contains(&mapping.target_code) {
            (PlanActionKind::Conflict, "target_code_exists")
        } else if publication == BlueprintPublication::Draft
            && !blueprint.table_path_dependencies().is_empty()
        {
            (
                PlanActionKind::Blocked,
                "draft_table_path_target_unpublished",
            )
        } else if publication == BlueprintPublication::Draft
            && !blueprint.default_from_dependencies().is_empty()
        {
            (
                PlanActionKind::Blocked,
                "draft_default_from_target_unpublished",
            )
        } else {
            (PlanActionKind::Create, "target_absent")
        };
        planned.outcomes.insert(logical_key.clone(), outcome);
    }

    // A blueprint whose dependency is not created or mapped cannot be either.
    loop {
        let newly_blocked = planned
            .outcomes
            .iter()
            .filter(|(key, (action, _))| {
                action.provides_target()
                    && validated_blueprint(pack, key)
                        .dependencies()
                        .iter()
                        .any(|dependency| !planned.outcomes[dependency].0.provides_target())
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        if newly_blocked.is_empty() {
            break;
        }
        for key in newly_blocked {
            planned
                .outcomes
                .insert(key, (PlanActionKind::Blocked, "dependency_not_creatable"));
        }
    }
    Ok(planned)
}

/// Blueprint actions in apply order.
fn plan_blueprint_actions(
    pack: &ValidatedSolutionPack,
    publication: BlueprintPublication,
    workspace: &PlanningWorkspaceSnapshot,
    mappings: &BTreeMap<String, PlannedMapping>,
    view_extensions: &HashMap<String, Vec<Value>>,
    blueprints: &mut PlannedBlueprints,
) -> Result<Vec<PlannedAction>, SolutionPackError> {
    let resources = pack
        .manifest()
        .resources
        .blueprints
        .iter()
        .map(|resource| (resource.key.as_str(), resource))
        .collect::<BTreeMap<_, _>>();

    // Includes constrain apply order. A published target is also required
    // before ordinary validation can resolve a relationship table path. Other
    // relationship references may legitimately be cyclic. Blueprints that are
    // not created already exist, so their own outbound edges impose no order.
    let ordering_dependencies = resources
        .keys()
        .map(|key| {
            let blueprint = validated_blueprint(pack, key);
            let mut dependencies = BTreeSet::new();
            if blueprints.outcomes[*key].0 == PlanActionKind::Create {
                dependencies.extend(
                    blueprint
                        .includes()
                        .iter()
                        .map(|include| include.key().to_owned()),
                );
                if publication == BlueprintPublication::Publish {
                    dependencies.extend(blueprint.table_path_dependencies().iter().cloned());
                    // Saving resolves a default_from path through the
                    // published blueprints it reaches.
                    dependencies.extend(blueprint.default_from_dependencies().iter().cloned());
                    // Publishing checks a movement's target and factor
                    // blueprints, which must be published already.
                    dependencies.extend(blueprint.movement_dependencies().iter().cloned());
                }
            }
            ((*key).to_owned(), dependencies)
        })
        .collect::<BTreeMap<_, _>>();

    let mut actions = Vec::with_capacity(resources.len());
    for logical_key in topological_resource_order(&ordering_dependencies)? {
        let resource = resources
            .get(logical_key.as_str())
            .expect("dependency graph contains declared resources");
        let mapping = &mappings[&logical_key];
        let (action, reason_code) = blueprints.outcomes[&logical_key];
        let normalized_payload = if action == PlanActionKind::Create {
            blueprints.payloads.remove(&logical_key)
        } else {
            None
        };
        let preconditions = if action == PlanActionKind::Map {
            let existing = &workspace.existing_blueprints[&logical_key];
            serde_json::json!([{
                "kind": "existing_blueprint",
                "id": existing.id,
                "code": existing.code,
                "version": existing.version,
                "definition_hash": existing.definition_hash,
                "canonical_definition_hash": existing.canonical_definition_hash,
                "blueprint_kind": existing.kind,
                "status": "published",
                "deleted": false
            }])
        } else if matches!(action, PlanActionKind::Create | PlanActionKind::Conflict)
            && mapping.mapping_kind == MappingKind::Create
        {
            serde_json::json!([{
                "kind": "target_absent",
                "resource_kind": PlanResourceKind::Blueprint,
                "code": mapping.target_code,
            }])
        } else {
            serde_json::json!([])
        };
        let mut summary = serde_json::json!({
            "target_code": mapping.target_code,
            "target_version": mapping.target_version,
            "required": resource.required,
            "dependencies": validated_blueprint(pack, &logical_key).dependencies(),
            "view_extensions": view_extensions.get(&logical_key).cloned().unwrap_or_default(),
        });
        if let Some(reuse) = &resource.reuse {
            summary["reuse"] = serde_json::json!(reuse);
        }
        actions.push(PlannedAction {
            resource_kind: PlanResourceKind::Blueprint,
            logical_key,
            action,
            reason_code,
            summary,
            normalized_payload,
            preconditions,
        });
    }
    Ok(actions)
}

fn plan_presentation_asset_actions(
    pack: &ValidatedSolutionPack,
    workspace: &PlanningWorkspaceSnapshot,
    mappings: &BTreeMap<String, PlannedMapping>,
) -> Vec<PlannedAction> {
    let mut actions = Vec::new();
    for resource in &pack.manifest().resources.presentation_assets {
        let asset = pack
            .presentation_asset(&resource.key)
            .expect("validated presentation asset exists");
        let mapping = &mappings[&resource.key];
        let existing = workspace.existing_presentation_assets.get(&resource.key);
        let (action, reason_code) = match existing {
            Some(existing)
                if existing.purpose == asset.purpose
                    && existing.media_type == asset.media_type
                    && existing.byte_size == asset.stored_bytes.len() as i64
                    && existing.sha256 == asset.stored_sha256 =>
            {
                (PlanActionKind::Map, "exact_asset_match")
            }
            Some(_) => (PlanActionKind::Conflict, "existing_asset_incompatible"),
            None if resource.required => (PlanActionKind::Create, "target_absent"),
            None => (PlanActionKind::Skip, "optional_not_selected"),
        };
        let normalized_payload = (action == PlanActionKind::Create).then(|| {
            serde_json::json!({
                "purpose": asset.purpose,
                "media_type": asset.media_type,
                "byte_size": asset.stored_bytes.len(),
                "source_byte_size": asset.source_byte_size,
                "source_sha256": asset.source_sha256,
                "stored_sha256": asset.stored_sha256,
                "width": asset.width,
                "height": asset.height,
            })
        });
        let preconditions = match (action, existing) {
            (PlanActionKind::Map, Some(existing)) => serde_json::json!([{
                "kind": "existing_presentation_asset",
                "id": existing.id,
                "purpose": existing.purpose,
                "media_type": existing.media_type,
                "byte_size": existing.byte_size,
                "sha256": existing.sha256,
                "source_sha256": asset.source_sha256,
            }]),
            (PlanActionKind::Create | PlanActionKind::Conflict, _) => serde_json::json!([{
                "kind": "target_absent",
                "resource_kind": PlanResourceKind::PresentationAsset,
                "code": "presentation_asset",
            }]),
            _ => serde_json::json!([]),
        };
        actions.push(PlannedAction {
            resource_kind: PlanResourceKind::PresentationAsset,
            logical_key: resource.key.clone(),
            action,
            reason_code,
            summary: serde_json::json!({
                "target_id": mapping.target_id,
                "required": resource.required,
                "purpose": asset.purpose,
                "media_type": asset.media_type,
                "byte_size": asset.stored_bytes.len(),
                "source_byte_size": asset.source_byte_size,
                "source_sha256": asset.source_sha256,
                "stored_sha256": asset.stored_sha256,
                "width": asset.width,
                "height": asset.height,
            }),
            normalized_payload,
            preconditions,
        });
    }
    actions
}

/// A conflict for a workspace setting whose current value cannot be read.
fn invalid_workspace_setting_action(
    resource: &SolutionPackResource,
    setting: &str,
    reason_code: &'static str,
) -> PlannedAction {
    PlannedAction {
        resource_kind: PlanResourceKind::WorkspaceSetting,
        logical_key: resource.key.clone(),
        action: PlanActionKind::Conflict,
        reason_code,
        summary: serde_json::json!({
            "setting": setting,
            "required": resource.required,
            "entries": [],
        }),
        normalized_payload: None,
        preconditions: serde_json::json!([]),
    }
}

/// The action for a workspace setting built from per-entry outcomes.
fn workspace_setting_action(
    resource: &SolutionPackResource,
    setting: &str,
    (action, reason_code): Outcome,
    evidence: Vec<Value>,
    payload_entries: Vec<Value>,
) -> PlannedAction {
    PlannedAction {
        resource_kind: PlanResourceKind::WorkspaceSetting,
        logical_key: resource.key.clone(),
        action,
        reason_code,
        summary: serde_json::json!({
            "setting": setting,
            "required": resource.required,
            "entries": evidence,
        }),
        normalized_payload: matches!(action, PlanActionKind::Append | PlanActionKind::Satisfied)
            .then(|| serde_json::json!({ "entries": payload_entries })),
        preconditions: serde_json::json!([]),
    }
}

fn plan_explore_navigation_action(
    navigation: &SolutionPackExploreNavigation,
    resource: &SolutionPackResource,
    publication: BlueprintPublication,
    workspace: &PlanningWorkspaceSnapshot,
    mappings: &BTreeMap<String, PlannedMapping>,
    blueprint_outcomes: &HashMap<String, Outcome>,
) -> PlannedAction {
    let mut evidence = Vec::with_capacity(navigation.entries.len());
    let mut payload_entries = Vec::with_capacity(navigation.entries.len());
    let mut unmet_reason = None;
    // Sections the applied shortcuts use, so apply declares no empty ones.
    let mut payload_sections = HashSet::new();
    let mut conflict_reason = None;
    let current_by_code = workspace
        .explore_navigation
        .iter()
        .map(|entry| {
            let mut roles = entry.visible_to_role_codes.clone();
            roles.sort();
            (
                entry.blueprint_code.as_str(),
                (roles, entry.section.as_deref()),
            )
        })
        .collect::<HashMap<_, _>>();
    for entry in &navigation.entries {
        let mapping = &mappings[&entry.blueprint];
        let roles_available = entry
            .visible_to_role_codes
            .iter()
            .all(|role| workspace.role_codes.contains(role));
        let blueprint_available =
            blueprint_outcomes
                .get(&entry.blueprint)
                .is_some_and(|(action, _)| match action {
                    PlanActionKind::Map => true,
                    PlanActionKind::Create => publication == BlueprintPublication::Publish,
                    _ => false,
                });
        let (outcome, reason) = if !roles_available {
            unmet_reason.get_or_insert("unknown_role_code");
            ("unmet", "unknown_role_code")
        } else if let Some((current_roles, current_section)) =
            current_by_code.get(mapping.target_code.as_str())
        {
            if *current_roles != entry.visible_to_role_codes {
                conflict_reason.get_or_insert("visibility_mismatch");
                ("conflict", "visibility_mismatch")
            } else if entry
                .section
                .as_deref()
                .is_some_and(|section| Some(section) != *current_section)
            {
                // A pack entry without a section leaves grouping to the
                // workspace; one with a section needs the shortcut there.
                conflict_reason.get_or_insert("section_mismatch");
                ("conflict", "section_mismatch")
            } else if workspace
                .published_record_codes
                .contains(&mapping.target_code)
            {
                ("satisfied", "exact_match")
            } else {
                unmet_reason.get_or_insert("blueprint_not_published");
                ("unmet", "blueprint_not_published")
            }
        } else if !blueprint_available {
            let reason = if publication != BlueprintPublication::Publish {
                "blueprint_not_published"
            } else {
                "blueprint_not_creatable"
            };
            unmet_reason.get_or_insert(reason);
            ("unmet", reason)
        } else {
            ("append", "target_absent")
        };
        let evidence_outcome = if !resource.required && matches!(outcome, "unmet" | "conflict") {
            "skip"
        } else {
            outcome
        };
        evidence.push(serde_json::json!({
            "blueprint": entry.blueprint,
            "blueprint_code": mapping.target_code,
            "visible_to_role_codes": entry.visible_to_role_codes,
            "section": entry.section,
            "outcome": evidence_outcome,
            "reason_code": reason,
        }));
        if matches!(outcome, "append" | "satisfied") {
            payload_entries.push(serde_json::json!({
                "blueprint_key": entry.blueprint,
                "blueprint_code": mapping.target_code,
                "visible_to_role_codes": entry.visible_to_role_codes,
                "section": entry.section,
            }));
            if let Some(section) = &entry.section {
                payload_sections.insert(section.as_str());
            }
        }
    }
    let has_append = evidence.iter().any(|entry| entry["outcome"] == "append");
    let outcome = if resource.required
        && let Some(reason) = conflict_reason
    {
        (PlanActionKind::Conflict, reason)
    } else if resource.required
        && let Some(reason) = unmet_reason
    {
        (PlanActionKind::Blocked, reason)
    } else if payload_entries.is_empty() {
        (
            PlanActionKind::Skip,
            unmet_reason
                .or(conflict_reason)
                .unwrap_or("visibility_mismatch"),
        )
    } else if has_append {
        (PlanActionKind::Append, "target_absent")
    } else {
        (PlanActionKind::Satisfied, "exact_match")
    };
    let mut action = workspace_setting_action(
        resource,
        "explore_navigation",
        outcome,
        evidence,
        payload_entries,
    );
    if let Some(Value::Object(payload)) = &mut action.normalized_payload {
        let sections: Vec<&String> = navigation
            .sections
            .iter()
            .filter(|section| payload_sections.contains(section.as_str()))
            .collect();
        payload.insert("sections".into(), serde_json::json!(sections));
    }
    action
}

/// Lexicon entries never conflict: apply adds missing entries, updates ones a
/// pack supplied, and keeps entries the workspace wrote.
fn plan_lexicon_action(
    entries: &[attricat_lexicon::Entry],
    resource: &SolutionPackResource,
) -> PlannedAction {
    let languages: BTreeSet<&str> = entries
        .iter()
        .map(|entry| entry.language.as_str())
        .collect();
    PlannedAction {
        resource_kind: PlanResourceKind::WorkspaceSetting,
        logical_key: resource.key.clone(),
        action: PlanActionKind::Append,
        reason_code: "workspace_entries_preserved",
        summary: serde_json::json!({
            "setting": "lexicon",
            "required": resource.required,
            "languages": languages,
            "entry_count": entries.len(),
        }),
        normalized_payload: Some(serde_json::json!({"entries": entries})),
        preconditions: serde_json::json!([]),
    }
}

fn plan_extension_layout_action(
    layout: &SolutionPackExtensionLayout,
    resource: &SolutionPackResource,
    manifest: &SolutionPackManifest,
    workspace: &PlanningWorkspaceSnapshot,
) -> PlannedAction {
    let mut evidence = Vec::with_capacity(layout.entries.len());
    let mut payload_entries = Vec::new();
    let mut required_unmet = None;
    let mut required_conflict = false;
    let mut has_append = false;
    for entry in &layout.entries {
        let requirement = extension_requirement_for_contribution(manifest, &entry.contribution);
        let installed = workspace.installed_extensions.get(&requirement.id);
        let availability = contribution_availability_reason(
            requirement,
            &entry.contribution,
            &entry.outlet,
            installed,
        );
        let (outcome, reason) = match (availability, installed) {
            (Some(reason), _) if entry.required => {
                required_unmet.get_or_insert(reason);
                (PlanActionKind::Blocked, reason)
            }
            (Some(reason), _) => (PlanActionKind::Skip, reason),
            (None, installed) => {
                let installed = installed.expect("available contribution is installed");
                let outcome = match classify_extension_layout_placement(
                    &workspace.extension_layout,
                    &entry.contribution,
                    &entry.outlet,
                    entry.hidden,
                    entry.promoted,
                ) {
                    ExtensionLayoutPlacement::Exact => (PlanActionKind::Satisfied, "exact_match"),
                    ExtensionLayoutPlacement::Absent => {
                        has_append = true;
                        (PlanActionKind::Append, "target_absent")
                    }
                    ExtensionLayoutPlacement::Conflict if entry.required => {
                        required_conflict = true;
                        (PlanActionKind::Conflict, "placement_mismatch")
                    }
                    ExtensionLayoutPlacement::Conflict => {
                        (PlanActionKind::Skip, "placement_mismatch")
                    }
                };
                if matches!(
                    outcome.0,
                    PlanActionKind::Append | PlanActionKind::Satisfied
                ) {
                    payload_entries.push(serde_json::json!({
                        "contribution": entry.contribution,
                        "outlet": entry.outlet,
                        "hidden": entry.hidden,
                        "promoted": entry.promoted,
                        "installed_release_id": installed.installed_release_id,
                        "installed_version": installed.version,
                    }));
                }
                outcome
            }
        };
        evidence.push(serde_json::json!({
            "contribution": entry.contribution,
            "outlet": entry.outlet,
            "hidden": entry.hidden,
            "promoted": entry.promoted,
            "required": entry.required,
            "outcome": outcome,
            "reason_code": reason,
        }));
    }
    let outcome = if required_conflict {
        (PlanActionKind::Conflict, "placement_mismatch")
    } else if let Some(reason) = required_unmet {
        (PlanActionKind::Blocked, reason)
    } else if payload_entries.is_empty() {
        (PlanActionKind::Skip, "optional_contributions_unmet")
    } else if has_append {
        (PlanActionKind::Append, "target_absent")
    } else {
        (PlanActionKind::Satisfied, "exact_match")
    };
    workspace_setting_action(
        resource,
        "extension_layout",
        outcome,
        evidence,
        payload_entries,
    )
}

fn blueprint_kind_name(kind: BlueprintKind) -> &'static str {
    match kind {
        BlueprintKind::Record => "record",
        BlueprintKind::Mixin => "mixin",
    }
}

pub(crate) fn deterministic_target_id(
    scope: TargetIdScope,
    pack: &ValidatedSolutionPack,
    prefix: &str,
    publication: BlueprintPublication,
    logical_key: &str,
) -> uuid::Uuid {
    let mut hasher = Sha256::new();
    hasher.update(b"attricat.solution-pack.target-id.v1\0");
    hasher.update(scope.workspace_id.as_bytes());
    // A workspace that was never reset keeps the IDs it had before epochs.
    if scope.catalog_epoch > 0 {
        hasher.update(b"catalog-epoch\0");
        hasher.update(scope.catalog_epoch.to_be_bytes());
    }
    for value in [
        pack.archive_sha256(),
        prefix,
        publication.as_str(),
        logical_key,
    ] {
        hasher.update((value.len() as u64).to_be_bytes());
        hasher.update(value.as_bytes());
    }
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes)
}

pub fn validate_plan_prefix(prefix: &str) -> Result<(), SolutionPackError> {
    if prefix.is_empty()
        || prefix.len() > MAX_SOLUTION_PACK_PREFIX_BYTES
        || !prefix
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        || !prefix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        || prefix.ends_with('_')
    {
        return invalid(format!(
            "prefix must be 1-{MAX_SOLUTION_PACK_PREFIX_BYTES} lowercase ASCII letters, digits, or underscores, start with a letter, and not end with an underscore"
        ));
    }
    Ok(())
}

fn topological_resource_order(
    dependencies: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Vec<String>, SolutionPackError> {
    fn visit(
        key: &str,
        dependencies: &BTreeMap<String, BTreeSet<String>>,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
        ordered: &mut Vec<String>,
    ) -> Result<(), SolutionPackError> {
        if visited.contains(key) {
            return Ok(());
        }
        if !visiting.insert(key.to_owned()) {
            return invalid(format!("resource dependencies contain a cycle at '{key}'"));
        }
        for dependency in &dependencies[key] {
            visit(dependency, dependencies, visiting, visited, ordered)?;
        }
        visiting.remove(key);
        visited.insert(key.to_owned());
        ordered.push(key.to_owned());
        Ok(())
    }

    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut ordered = Vec::with_capacity(dependencies.len());
    for key in dependencies.keys() {
        visit(key, dependencies, &mut visiting, &mut visited, &mut ordered)?;
    }
    Ok(ordered)
}

pub(super) fn normalized_blueprint_payload(
    blueprint: &SolutionPackBlueprint,
    mappings: &BTreeMap<String, PlannedMapping>,
    publication: BlueprintPublication,
) -> Result<Value, SolutionPackError> {
    let mut value: Value = attricat_yaml::from_str(blueprint.source()).map_err(|_| {
        SolutionPackError::Invalid(format!("blueprint '{}' is invalid", blueprint.key()))
    })?;
    let table = value
        .as_object_mut()
        .expect("validated blueprint is a table");
    table.insert(
        "code".to_owned(),
        Value::String(mappings[blueprint.key()].target_code.clone()),
    );
    if let Some(includes) = table.get_mut("includes").and_then(Value::as_array_mut) {
        for include in includes {
            let include = include
                .as_object_mut()
                .expect("validated include is a table");
            let key = include
                .remove("key")
                .and_then(|value| value.as_str().map(str::to_owned))
                .expect("validated include has a key");
            include.insert(
                "code".to_owned(),
                Value::String(mappings[&key].target_code.clone()),
            );
            include.insert(
                "version".to_owned(),
                Value::from(
                    mappings[&key]
                        .target_version
                        .expect("blueprint mappings have a revision"),
                ),
            );
        }
    }
    if let Some(attributes) = table.get_mut("attributes").and_then(Value::as_array_mut) {
        for attribute in attributes {
            if let Some(attribute) = attribute.as_object_mut() {
                normalize_reference(attribute, "target_blueprint", mappings);
                normalize_reference(attribute, "blueprint", mappings);
                if let Some(targets) = attribute
                    .get_mut("target_blueprints")
                    .and_then(Value::as_array_mut)
                {
                    for target in targets {
                        let key = target
                            .as_str()
                            .expect("validated reference is a string")
                            .to_owned();
                        *target = Value::String(mappings[&key].target_code.clone());
                    }
                }
            }
        }
    }
    if let Some(movements) = table.get_mut("movements").and_then(Value::as_array_mut) {
        for movement in movements {
            if let Some(target) = movement.get_mut("target").and_then(Value::as_object_mut) {
                normalize_reference(target, "blueprint", mappings);
            }
        }
    }
    visit_embedded_predicate_blueprint_codes(table, &mut |code| {
        *code = crate::solution_pack_seeds::physical_blueprint_code(mappings, code)?;
        Ok(())
    })?;
    if let Some(views) = table.get_mut("views").and_then(Value::as_object_mut) {
        for view in views.values_mut() {
            if let Some(view) = view.as_object_mut() {
                normalize_view_references(view, mappings);
            }
        }
    }
    // Edit the author's text in place so their comments and layout survive;
    // serialize the value only when that edit cannot be made.
    let definition = match attricat_yaml::rewrite_preserving_layout(blueprint.source(), &value) {
        Some(definition) => definition,
        None => attricat_yaml::to_string(&value).map_err(|_| {
            SolutionPackError::Invalid(format!("blueprint '{}' is invalid", blueprint.key()))
        })?,
    };
    Ok(serde_json::json!({
        "definition": definition,
        "version": 1,
        "publication": publication.as_str(),
    }))
}

fn normalize_reference(
    table: &mut serde_json::Map<String, Value>,
    field: &str,
    mappings: &BTreeMap<String, PlannedMapping>,
) {
    if let Some(reference) = table.get_mut(field) {
        let key = reference
            .as_str()
            .expect("validated reference is a string")
            .to_owned();
        *reference = Value::String(mappings[&key].target_code.clone());
    }
}

fn normalize_view_references(
    node: &mut serde_json::Map<String, Value>,
    mappings: &BTreeMap<String, PlannedMapping>,
) {
    if node.get("type").and_then(Value::as_str) == Some("incoming_relationship_list")
        && let Some(relationships) = node.get_mut("relationships").and_then(Value::as_array_mut)
    {
        for relationship in relationships {
            if let Some(relationship) = relationship.as_object_mut() {
                normalize_reference(relationship, "source_blueprint", mappings);
            }
        }
    }
    for collection in ["children", "tabs", "sections"] {
        if let Some(children) = node.get_mut(collection).and_then(Value::as_array_mut) {
            for child in children {
                if let Some(child) = child.as_object_mut() {
                    normalize_view_references(child, mappings);
                }
            }
        }
    }
}
