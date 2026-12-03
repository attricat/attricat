//! Planning Explore navigation, the lexicon and the extension layout.

use super::*;

pub(super) const EXPLORE_NAVIGATION_KEY: &str = "workspace/explore-navigation";

pub(super) const LEXICON_KEY: &str = "workspace/lexicon";

pub(super) const EXTENSION_LAYOUT_KEY: &str = "workspace/extension-layout";

pub(super) fn workspace_setting_resource<'a>(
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

/// A conflict for a workspace setting whose current value cannot be read.
pub(super) fn invalid_workspace_setting_action(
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

pub(super) fn plan_explore_navigation_action(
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
pub(super) fn plan_lexicon_action(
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

pub(super) fn plan_extension_layout_action(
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
