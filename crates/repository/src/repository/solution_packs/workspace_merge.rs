//! Merging pack extension layout, Explore navigation and lexicon into workspace settings.

use super::*;

pub(super) fn parse_extension_layout_payload(
    value: Value,
) -> Result<Vec<ExtensionLayoutPayloadEntry>, RepositoryError> {
    let payload: ExtensionLayoutPayload = serde_json::from_value(value).map_err(|_| {
        RepositoryError::InvalidSolutionPackPlan(
            "invalid persisted extension layout payload".into(),
        )
    })?;
    if payload.entries.is_empty()
        || payload.entries.len() > crate::solution_packs::MAX_SOLUTION_PACK_EXTENSION_LAYOUT_ENTRIES
    {
        return Err(RepositoryError::InvalidSolutionPackPlan(
            "persisted extension layout entry count is invalid".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for entry in &payload.entries {
        if !valid_contribution_key(&entry.contribution)
            || !seen.insert(entry.contribution.as_str())
            || serde_json::from_value::<crate::extensions::UiOutlet>(Value::String(
                entry.outlet.clone(),
            ))
            .is_err()
            || (entry.promoted && (entry.outlet != "navigation" || entry.hidden))
        {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "persisted extension layout entry is invalid".into(),
            ));
        }
    }
    Ok(payload.entries)
}

pub(super) fn extension_layout_snapshots(
    entries: &[ExtensionLayoutPayloadEntry],
) -> Vec<ExtensionContributionSnapshotPayload> {
    entries
        .iter()
        .map(|entry| ExtensionContributionSnapshotPayload {
            contribution: entry.contribution.clone(),
            outlet: entry.outlet.clone(),
            installed_release_id: entry.installed_release_id,
            installed_version: entry.installed_version.clone(),
        })
        .collect()
}

pub(super) fn extension_layout_entries_all_exact(
    current: &Value,
    desired: &[ExtensionLayoutPayloadEntry],
) -> bool {
    desired.iter().all(|entry| {
        classify_extension_layout_placement(
            current,
            &entry.contribution,
            &entry.outlet,
            entry.hidden,
            entry.promoted,
        ) == ExtensionLayoutPlacement::Exact
    })
}

pub(super) fn extension_layout_entries_appendable(
    current: &Value,
    desired: &[ExtensionLayoutPayloadEntry],
) -> bool {
    desired.iter().all(|entry| {
        matches!(
            classify_extension_layout_placement(
                current,
                &entry.contribution,
                &entry.outlet,
                entry.hidden,
                entry.promoted,
            ),
            ExtensionLayoutPlacement::Exact | ExtensionLayoutPlacement::Absent
        )
    })
}

pub(super) fn merge_extension_layout(
    mut current: Value,
    desired: &[ExtensionLayoutPayloadEntry],
) -> Result<Value, RepositoryError> {
    for entry in desired {
        if classify_extension_layout_placement(
            &current,
            &entry.contribution,
            &entry.outlet,
            entry.hidden,
            entry.promoted,
        ) == ExtensionLayoutPlacement::Exact
        {
            continue;
        }
        let outlets = current
            .get_mut("outlets")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| {
                RepositoryError::InvalidSolutionPackPlan(
                    "persisted workspace extension layout is invalid".into(),
                )
            })?;
        let outlet = outlets.entry(entry.outlet.clone()).or_insert_with(|| {
            if entry.outlet == "navigation" {
                serde_json::json!({"order": [], "hidden": [], "promoted": []})
            } else {
                serde_json::json!({"order": [], "hidden": []})
            }
        });
        let list = if entry.hidden { "hidden" } else { "order" };
        outlet[list]
            .as_array_mut()
            .expect("validated outlet list")
            .push(Value::String(entry.contribution.clone()));
        if entry.promoted {
            outlet["promoted"]
                .as_array_mut()
                .expect("navigation promotion list")
                .push(Value::String(entry.contribution.clone()));
        }
    }
    super::super::extensions::validate_workspace_extension_layout(&current)?;
    Ok(current)
}

pub(super) fn json_sha256(value: &Value) -> Result<String, RepositoryError> {
    canonical_json_sha256(value)
        .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))
}

/// Re-validates persisted lexicon entries; plans are data, not trusted code.
pub(super) fn parse_lexicon_payload(
    payload: Value,
) -> Result<Vec<attricat_lexicon::Entry>, RepositoryError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LexiconPayload {
        entries: Vec<attricat_lexicon::Entry>,
    }
    let payload: LexiconPayload = serde_json::from_value(payload).map_err(|_| {
        RepositoryError::InvalidSolutionPackPlan("persisted lexicon payload is invalid".into())
    })?;
    if payload.entries.is_empty() || payload.entries.len() > attricat_lexicon::MAX_FILE_ENTRIES {
        return Err(RepositoryError::InvalidSolutionPackPlan(
            "persisted lexicon payload is invalid".into(),
        ));
    }
    payload
        .entries
        .into_iter()
        .map(|entry| {
            entry.validated().map_err(|_| {
                RepositoryError::InvalidSolutionPackPlan(
                    "persisted lexicon payload is invalid".into(),
                )
            })
        })
        .collect()
}

pub(super) fn parse_explore_navigation_payload(
    value: Value,
) -> Result<PackExploreNavigation, RepositoryError> {
    let payload: ExploreNavigationPayload = serde_json::from_value(value).map_err(|_| {
        RepositoryError::InvalidSolutionPackPlan(
            "invalid persisted Explore navigation payload".into(),
        )
    })?;
    if payload.entries.is_empty()
        || payload.entries.len()
            > crate::solution_packs::MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ENTRIES
    {
        return Err(RepositoryError::InvalidSolutionPackPlan(
            "persisted Explore navigation entry count is invalid".into(),
        ));
    }
    let declared: std::collections::HashSet<&str> =
        payload.sections.iter().map(String::as_str).collect();
    if declared.len() != payload.sections.len()
        || payload
            .sections
            .iter()
            .any(|section| !is_valid_section_label(section))
        || payload
            .entries
            .iter()
            .filter_map(|entry| entry.section.as_deref())
            .any(|section| !declared.contains(section))
    {
        return Err(RepositoryError::InvalidSolutionPackPlan(
            "persisted Explore navigation sections are invalid".into(),
        ));
    }
    Ok(PackExploreNavigation {
        entries: payload
            .entries
            .into_iter()
            .map(|entry| ExploreNavigationEntry {
                blueprint_code: entry.blueprint_code,
                visible_to_role_codes: entry.visible_to_role_codes,
                section: entry.section,
            })
            .collect(),
        sections: payload.sections,
    })
}

/// Whether the workspace's shortcut is the one a pack's shortcut asks for:
/// the same blueprint and roles, and the pack's section if it names one. A
/// pack shortcut without a section leaves its grouping to the workspace.
pub(super) fn navigation_entry_matches(
    current: &ExploreNavigationEntry,
    desired: &ExploreNavigationEntry,
) -> bool {
    let sorted_roles = |entry: &ExploreNavigationEntry| {
        let mut roles = entry.visible_to_role_codes.clone();
        roles.sort();
        roles
    };
    current.blueprint_code == desired.blueprint_code
        && sorted_roles(current) == sorted_roles(desired)
        && desired
            .section
            .as_ref()
            .is_none_or(|section| current.section.as_ref() == Some(section))
}

pub(super) fn navigation_entries_all_exact(
    current: &[ExploreNavigationEntry],
    desired: &[ExploreNavigationEntry],
) -> bool {
    desired.iter().all(|desired| {
        let mut matches = current
            .iter()
            .filter(|current| current.blueprint_code == desired.blueprint_code);
        matches
            .next()
            .is_some_and(|current| navigation_entry_matches(current, desired))
            && matches.next().is_none()
    })
}

pub(super) fn navigation_entries_appendable(
    current: &[ExploreNavigationEntry],
    desired: &[ExploreNavigationEntry],
) -> bool {
    desired.iter().all(|desired| {
        let mut matches = current
            .iter()
            .filter(|current| current.blueprint_code == desired.blueprint_code);
        match matches.next() {
            None => true,
            Some(current) => navigation_entry_matches(current, desired) && matches.next().is_none(),
        }
    })
}

pub(super) fn solution_pack_navigation_error(error: RepositoryError) -> RepositoryError {
    match error {
        RepositoryError::Database(_) => error,
        _ => RepositoryError::SolutionPackPlanStale,
    }
}

pub(super) fn solution_pack_layout_error(error: RepositoryError) -> RepositoryError {
    match error {
        RepositoryError::Database(_) => error,
        _ => RepositoryError::SolutionPackPlanStale,
    }
}

pub(super) fn solution_pack_mutation_error(error: RepositoryError) -> RepositoryError {
    match error {
        RepositoryError::CodeTaken(
            super::super::CodedResource::Blueprint | super::super::CodedResource::Context,
        ) => RepositoryError::SolutionPackPlanStale,
        RepositoryError::Database(sqlx::Error::Database(database_error))
            if database_error.is_unique_violation() =>
        {
            RepositoryError::SolutionPackPlanStale
        }
        error => error,
    }
}
