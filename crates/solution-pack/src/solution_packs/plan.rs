//! Planning: a validated pack and a snapshot of workspace facts become a
//! reviewable plan of mappings and actions. Planning never reads or writes the
//! workspace itself.

use attricat_domain::states::ExtensionState;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use semver::Version;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    EXPLORE_NAVIGATION_KEY, EXPLORE_NAVIGATION_SETTING, EXTENSION_LAYOUT_KEY,
    EXTENSION_LAYOUT_SETTING, LEXICON_KEY, LEXICON_SETTING, MAX_IDENTIFIER_BYTES,
    MAX_SOLUTION_PACK_BLUEPRINTS, MAX_SOLUTION_PACK_PREFIX_BYTES,
    MAX_SOLUTION_PACK_PRESENTATION_ASSETS, SolutionPackBlueprint, SolutionPackError,
    SolutionPackExploreNavigation, SolutionPackExtensionLayout, SolutionPackExtensionRequirement,
    SolutionPackManifest, SolutionPackResource, ValidatedSolutionPack,
    blueprints::{
        VIEW_NODE_COLLECTIONS, source_blueprint_selectors, visit_embedded_predicate_blueprint_codes,
    },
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

mod blueprints;
mod kinds;
mod requirements;
mod workspace_settings;

#[cfg(test)]
pub(super) use blueprints::normalized_blueprint_payload;

pub use blueprints::validate_blueprint_mapping_requests;
use blueprints::{plan_blueprint_actions, plan_blueprint_outcomes, plan_view_extensions};
pub use kinds::{
    MappingKind, PlanActionKind, PlanResourceKind, UnknownMappingKind, UnknownPlanActionKind,
    UnknownPlanResourceKind,
};
pub use requirements::evaluate_extension_requirement;
use requirements::{contribution_availability_reason, extension_requirement_for_contribution};
use workspace_settings::{
    invalid_workspace_setting_action, plan_explore_navigation_action, plan_extension_layout_action,
    plan_lexicon_action, workspace_setting_resource,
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

/// The target code of every presentation asset mapping; assets have no code
/// of their own.
const PRESENTATION_ASSET_CODE: &str = "presentation_asset";

/// The precondition that no workspace resource has taken a created
/// resource's code.
pub(crate) fn target_absent(resource_kind: PlanResourceKind, code: &str) -> Value {
    serde_json::json!([{"kind": "target_absent", "resource_kind": resource_kind, "code": code}])
}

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
                EXPLORE_NAVIGATION_SETTING,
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
                EXTENSION_LAYOUT_SETTING,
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
                target_code: PRESENTATION_ASSET_CODE.to_owned(),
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
            EXPLORE_NAVIGATION_SETTING,
        ),
        (pack.lexicon().is_some(), LEXICON_KEY, LEXICON_SETTING),
        (
            pack.extension_layout().is_some(),
            EXTENSION_LAYOUT_KEY,
            EXTENSION_LAYOUT_SETTING,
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
            (PlanActionKind::Create | PlanActionKind::Conflict, _) => {
                target_absent(PlanResourceKind::PresentationAsset, PRESENTATION_ASSET_CODE)
            }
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
