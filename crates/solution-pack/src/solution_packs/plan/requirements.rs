//! Whether installed extensions meet a pack's requirements.

use super::*;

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

pub(super) fn extension_requirement_for_contribution<'a>(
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

pub(super) fn contribution_availability_reason(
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
