//! Planning blueprint mappings, outcomes and normalized payloads.

use super::*;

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

fn validated_blueprint<'a>(
    pack: &'a ValidatedSolutionPack,
    key: &str,
) -> &'a SolutionPackBlueprint {
    pack.blueprint(key).expect("validated blueprint exists")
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
pub(super) fn plan_view_extensions(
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
pub(super) struct PlannedBlueprints {
    pub(super) outcomes: HashMap<String, Outcome>,
    /// Normalized create payloads, by blueprint key.
    payloads: HashMap<String, Value>,
    pub(super) canonical_definition_hashes: BTreeMap<String, String>,
}

pub(super) fn plan_blueprint_outcomes(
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
pub(super) fn plan_blueprint_actions(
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

fn blueprint_kind_name(kind: BlueprintKind) -> &'static str {
    match kind {
        BlueprintKind::Record => "record",
        BlueprintKind::Mixin => "mixin",
    }
}

pub(in super::super) fn normalized_blueprint_payload(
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
    if let Some(relationships) = source_blueprint_selectors(node) {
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
