//! Checking the manifest, its declared files and workspace settings.

use super::*;

pub(super) fn validate_manifest(manifest: &SolutionPackManifest) -> Result<(), SolutionPackError> {
    if manifest.manifest_version != SOLUTION_PACK_MANIFEST_VERSION {
        return Err(SolutionPackError::UnsupportedManifestVersion(
            manifest.manifest_version,
        ));
    }
    validate_pack_id(&manifest.id)?;
    Version::parse(&manifest.version)
        .map_err(|_| SolutionPackError::Invalid("version must be SemVer".into()))?;
    validate_bounded_text(&manifest.name, "name", MAX_NAME_BYTES)?;
    validate_bounded_text(&manifest.description, "description", MAX_DESCRIPTION_BYTES)?;
    let host = Version::parse(crate::extensions::SUPPORTED_HOST_API)
        .map_err(|_| SolutionPackError::Invalid("supported host API version is invalid".into()))?;
    let host_api = parse_version_req(&manifest.attricat.host_api).map_err(|_| {
        SolutionPackError::Invalid("attricat.host_api must be a SemVer range".into())
    })?;
    if !host_api.matches(&host) {
        return invalid("attricat.host_api is incompatible with this host");
    }

    if manifest.resources.blueprints.is_empty()
        && manifest.resources.workspace_settings.is_empty()
        && manifest.resources.presentation_assets.is_empty()
        && manifest.resources.sample_data.is_none()
        && seed_resources(manifest).next().is_none()
    {
        return invalid(
            "at least one blueprint, workspace setting, presentation asset, sample-data, rule, workflow, saved-search, or context resource is required",
        );
    }
    if manifest.resources.blueprints.len() > MAX_SOLUTION_PACK_BLUEPRINTS {
        return invalid("solution-pack manifest declares too many blueprints");
    }
    if manifest.resources.presentation_assets.len() > MAX_SOLUTION_PACK_PRESENTATION_ASSETS {
        return invalid("solution-pack manifest declares too many presentation assets");
    }
    if manifest.resources.workspace_settings.len() > MAX_SOLUTION_PACK_WORKSPACE_SETTINGS {
        return invalid("solution-pack manifest declares too many workspace settings");
    }

    let mut keys = HashSet::new();
    let mut paths = HashSet::new();
    for (kind, resource) in manifest
        .resources
        .blueprints
        .iter()
        .map(|resource| ("blueprints", resource))
        .chain(
            manifest
                .resources
                .workspace_settings
                .iter()
                .map(|resource| ("workspace_settings", resource)),
        )
    {
        validate_resource(kind, resource)?;
        if !keys.insert(&resource.key) {
            return invalid(format!("duplicate resource key '{}'", resource.key));
        }
        if !paths.insert(&resource.path) {
            return invalid(format!("duplicate resource path '{}'", resource.path));
        }
    }
    for resource in &manifest.resources.presentation_assets {
        validate_presentation_asset_resource(resource)?;
        if !keys.insert(&resource.key) {
            return invalid(format!("duplicate resource key '{}'", resource.key));
        }
        if !paths.insert(&resource.path) {
            return invalid(format!("duplicate resource path '{}'", resource.path));
        }
    }
    if let Some(resource) = &manifest.resources.sample_data {
        if resource.key != "sample-data/default" || resource.path != "sample-data/sample-data.json"
        {
            return invalid("sample-data must use the fixed key and path");
        }
        parse_sha256(&resource.sha256).map_err(|()| {
            SolutionPackError::Invalid(
                "sample-data sha256 must be 64 lowercase hexadecimal characters".into(),
            )
        })?;
        if !keys.insert(&resource.key) || !paths.insert(&resource.path) {
            return invalid("duplicate sample-data key or path");
        }
        if resource.files.len() > crate::solution_pack_sample_data::MAX_SAMPLE_FILES {
            return invalid("sample-data declares too many files");
        }
        for file in &resource.files {
            if !crate::solution_pack_sample_data::valid_sample_file_path(&file.path) {
                return invalid(format!("sample-data file path '{}' is invalid", file.path));
            }
            parse_sha256(&file.sha256).map_err(|()| {
                SolutionPackError::Invalid(format!(
                    "sample-data file '{}' sha256 must be 64 lowercase hexadecimal characters",
                    file.path
                ))
            })?;
            if !paths.insert(&file.path) {
                return invalid(format!("duplicate resource path '{}'", file.path));
            }
        }
    }
    validate_seed_manifest(manifest)?;
    for (_, _, resource) in seed_resources(manifest) {
        if !keys.insert(&resource.key) {
            return invalid(format!("duplicate resource key '{}'", resource.key));
        }
        if !paths.insert(&resource.path) {
            return invalid(format!("duplicate resource path '{}'", resource.path));
        }
    }
    for prerequisite in &manifest.prerequisites {
        if !keys.insert(&prerequisite.key) {
            return invalid(format!("duplicate resource key '{}'", prerequisite.key));
        }
    }

    if manifest.extensions.len() > MAX_SOLUTION_PACK_EXTENSION_REQUIREMENTS {
        return invalid("solution-pack manifest declares too many extension requirements");
    }
    let mut extension_ids = HashSet::new();
    for requirement in &manifest.extensions {
        validate_extension_requirement(requirement)?;
        if !keys.insert(&requirement.key) {
            return invalid(format!("duplicate resource key '{}'", requirement.key));
        }
        if !extension_ids.insert(&requirement.id) {
            return invalid(format!(
                "duplicate extension requirement id '{}'",
                requirement.id
            ));
        }
        if let Some(template) = &requirement.configuration_template
            && !paths.insert(&template.path)
        {
            return invalid(format!("duplicate resource path '{}'", template.path));
        }
    }
    if manifest
        .documentation
        .as_ref()
        .is_some_and(|documentation| {
            documentation.readme.is_none()
                && documentation.release_notes.is_none()
                && documentation.setup_checklist.is_none()
        })
    {
        return invalid("solution-pack documentation must declare at least one file");
    }
    for (label, reference, suffix) in guidance_file_references(manifest) {
        if !safe_archive_path(&reference.path) || !reference.path.ends_with(suffix) {
            return invalid(format!("solution-pack {label} path is invalid"));
        }
        parse_sha256(&reference.sha256).map_err(|()| {
            SolutionPackError::Invalid(format!(
                "solution-pack {label} sha256 must be 64 lowercase hexadecimal characters"
            ))
        })?;
        if !paths.insert(&reference.path) {
            return invalid(format!("duplicate resource path '{}'", reference.path));
        }
    }
    Ok(())
}

fn guidance_file_references(
    manifest: &SolutionPackManifest,
) -> Vec<(&'static str, &SolutionPackFileRef, &'static str)> {
    let mut references = Vec::new();
    if let Some(documentation) = &manifest.documentation {
        if let Some(reference) = &documentation.readme {
            references.push(("README", reference, ".md"));
        }
        if let Some(reference) = &documentation.release_notes {
            references.push(("release notes", reference, ".md"));
        }
        if let Some(reference) = &documentation.setup_checklist {
            references.push(("setup checklist", reference, ".json"));
        }
    }
    if let Some(reference) = &manifest.checks {
        references.push(("checks", reference, ".json"));
    }
    references
}

fn validate_extension_requirement(
    requirement: &SolutionPackExtensionRequirement,
) -> Result<(), SolutionPackError> {
    let Some(code) = requirement.key.strip_prefix("extensions/") else {
        return invalid(format!(
            "extension requirement key '{}' must be in the extensions/ namespace",
            requirement.key
        ));
    };
    if requirement.key.len() > MAX_IDENTIFIER_BYTES
        || !is_valid_stable_code(code)
        || code.contains('/')
    {
        return invalid(format!(
            "extension requirement key '{}' is invalid",
            requirement.key
        ));
    }
    crate::extensions::valid_id(&requirement.id, "extension requirement id")
        .map_err(|error| SolutionPackError::Invalid(error.to_string()))?;
    if requirement.version.is_empty()
        || requirement.version.len() > MAX_VERSION_REQUIREMENT_BYTES
        || requirement.version.trim() != requirement.version
    {
        return invalid(format!(
            "extension requirement '{}' version must be a trimmed SemVer range of at most {MAX_VERSION_REQUIREMENT_BYTES} bytes",
            requirement.key
        ));
    }
    parse_version_req(&requirement.version).map_err(|_| {
        SolutionPackError::Invalid(format!(
            "extension requirement '{}' version must be a SemVer range",
            requirement.key
        ))
    })?;
    if let Some(template) = &requirement.configuration_template {
        if !safe_archive_path(&template.path)
            || !is_safe_configuration_template_path(&template.path)
        {
            return invalid(format!(
                "extension requirement '{}' configuration template path is invalid",
                requirement.key
            ));
        }
        parse_sha256(&template.sha256).map_err(|()| {
            SolutionPackError::Invalid(format!(
                "extension requirement '{}' configuration template sha256 must be 64 lowercase hexadecimal characters",
                requirement.key
            ))
        })?;
    }
    Ok(())
}

fn validate_resource(kind: &str, resource: &SolutionPackResource) -> Result<(), SolutionPackError> {
    if kind != "blueprints" && resource.reuse.is_some() {
        return invalid(format!(
            "resource '{}' cannot declare blueprint reuse",
            resource.key
        ));
    }
    if kind == "workspace_settings" {
        let fixed_pair = matches!(
            (resource.key.as_str(), resource.path.as_str()),
            (
                "workspace/explore-navigation",
                "workspace/explore-navigation.json"
            ) | (
                "workspace/extension-layout",
                "workspace/extension-layout.json"
            ) | ("workspace/lexicon", "workspace/lexicon.json")
        );
        if !fixed_pair {
            return invalid("workspace setting must use a supported fixed workspace key and path");
        }
        parse_sha256(&resource.sha256).map_err(|()| {
            SolutionPackError::Invalid(format!(
                "resource '{}' sha256 must be 64 lowercase hexadecimal characters",
                resource.key
            ))
        })?;
        return Ok(());
    }
    let Some(code) = resource.key.strip_prefix(&format!("{kind}/")) else {
        return invalid(format!(
            "resource key '{}' must be in the {kind}/ namespace",
            resource.key
        ));
    };
    if resource.key.len() > MAX_IDENTIFIER_BYTES
        || !is_valid_stable_code(code)
        || code.contains('/')
    {
        return invalid(format!("resource key '{}' is invalid", resource.key));
    }
    if !safe_archive_path(&resource.path)
        || !resource.path.starts_with(&format!("{kind}/"))
        || resource.path == SOLUTION_PACK_MANIFEST_PATH
    {
        return invalid(format!("resource path '{}' is invalid", resource.path));
    }
    if !resource.path.ends_with(SOLUTION_PACK_DEFINITION_EXTENSION) {
        return invalid(format!(
            "resource path '{}' must end in {SOLUTION_PACK_DEFINITION_EXTENSION}",
            resource.path
        ));
    }
    parse_sha256(&resource.sha256).map_err(|()| {
        SolutionPackError::Invalid(format!(
            "resource '{}' sha256 must be 64 lowercase hexadecimal characters",
            resource.key
        ))
    })?;
    Ok(())
}

pub(super) fn validate_declared_files(
    manifest: &SolutionPackManifest,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<(), SolutionPackError> {
    let declared = manifest
        .resources
        .blueprints
        .iter()
        .chain(&manifest.resources.workspace_settings)
        .map(|resource| resource.path.as_str())
        .chain(
            manifest
                .resources
                .presentation_assets
                .iter()
                .map(|resource| resource.path.as_str()),
        )
        .chain(
            manifest
                .resources
                .sample_data
                .iter()
                .map(|resource| resource.path.as_str()),
        )
        .chain(
            manifest
                .resources
                .sample_data
                .iter()
                .flat_map(|resource| &resource.files)
                .map(|file| file.path.as_str()),
        )
        .chain(seed_resources(manifest).map(|(_, _, resource)| resource.path.as_str()))
        .chain(
            manifest
                .extensions
                .iter()
                .filter_map(|requirement| requirement.configuration_template.as_ref())
                .map(|template| template.path.as_str()),
        )
        .chain(
            guidance_file_references(manifest)
                .into_iter()
                .map(|(_, reference, _)| reference.path.as_str()),
        )
        .collect::<BTreeSet<_>>();
    let actual = files.keys().map(String::as_str).collect::<BTreeSet<_>>();
    if let Some(missing) = declared.difference(&actual).next() {
        return invalid(format!("declared file '{missing}' is missing"));
    }
    if let Some(extra) = actual.difference(&declared).next() {
        return invalid(format!("archive file '{extra}' is not declared"));
    }

    for (key, path, digest) in manifest
        .resources
        .blueprints
        .iter()
        .chain(&manifest.resources.workspace_settings)
        .map(|resource| {
            (
                resource.key.as_str(),
                resource.path.as_str(),
                resource.sha256.as_str(),
            )
        })
        .chain(
            manifest
                .resources
                .presentation_assets
                .iter()
                .map(|resource| {
                    (
                        resource.key.as_str(),
                        resource.path.as_str(),
                        resource.sha256.as_str(),
                    )
                }),
        )
        .chain(manifest.resources.sample_data.iter().map(|resource| {
            (
                resource.key.as_str(),
                resource.path.as_str(),
                resource.sha256.as_str(),
            )
        }))
        .chain(
            manifest
                .resources
                .sample_data
                .iter()
                .flat_map(|resource| &resource.files)
                .map(|file| (file.path.as_str(), file.path.as_str(), file.sha256.as_str())),
        )
        .chain(seed_resources(manifest).map(|(_, _, resource)| {
            (
                resource.key.as_str(),
                resource.path.as_str(),
                resource.sha256.as_str(),
            )
        }))
        .chain(manifest.extensions.iter().filter_map(|requirement| {
            requirement.configuration_template.as_ref().map(|template| {
                (
                    requirement.key.as_str(),
                    template.path.as_str(),
                    template.sha256.as_str(),
                )
            })
        }))
        .chain(
            guidance_file_references(manifest)
                .into_iter()
                .map(|(label, reference, _)| {
                    (label, reference.path.as_str(), reference.sha256.as_str())
                }),
        )
    {
        let bytes = &files[path];
        let expected = parse_sha256(digest).expect("digest validated with manifest");
        let actual: [u8; SHA256_BYTES] = Sha256::digest(bytes).into();
        if expected.ct_eq(&actual).unwrap_u8() != 1 {
            return invalid(format!("resource '{key}' does not match its sha256 digest"));
        }
    }
    Ok(())
}

pub(super) fn validate_explore_navigation(
    manifest: &SolutionPackManifest,
    files: &BTreeMap<String, Vec<u8>>,
    blueprints: &BTreeMap<String, SolutionPackBlueprint>,
) -> Result<Option<SolutionPackExploreNavigation>, SolutionPackError> {
    let Some(resource) = manifest
        .resources
        .workspace_settings
        .iter()
        .find(|resource| resource.key == "workspace/explore-navigation")
    else {
        return Ok(None);
    };
    let mut navigation: SolutionPackExploreNavigation =
        serde_json::from_slice(&files[&resource.path]).map_err(|_| {
            SolutionPackError::Invalid(
                "workspace Explore navigation is not valid strict JSON".into(),
            )
        })?;
    if navigation.format_version != SOLUTION_PACK_RESOURCE_FORMAT_VERSION {
        return invalid(format!(
            "workspace Explore navigation has unsupported format_version {}",
            navigation.format_version
        ));
    }
    if navigation.kind != "explore_navigation" {
        return invalid("workspace Explore navigation kind must be 'explore_navigation'");
    }
    if navigation.entries.is_empty()
        || navigation.entries.len() > MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ENTRIES
    {
        return invalid(format!(
            "workspace Explore navigation must contain 1-{MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ENTRIES} entries"
        ));
    }
    let mut declared_sections = HashSet::new();
    for section in &navigation.sections {
        if !is_valid_section_label(section) {
            return invalid(format!(
                "workspace Explore navigation section labels must be 1-{MAX_EXPLORE_NAVIGATION_SECTION_CHARS} characters without surrounding whitespace"
            ));
        }
        if !declared_sections.insert(section.as_str()) {
            return invalid(format!(
                "workspace Explore navigation section '{section}' is declared more than once"
            ));
        }
    }
    let used_sections: HashSet<&str> = navigation
        .entries
        .iter()
        .filter_map(|entry| entry.section.as_deref())
        .collect();
    if let Some(section) = navigation
        .entries
        .iter()
        .filter_map(|entry| entry.section.as_deref())
        .find(|section| !declared_sections.contains(section))
    {
        return invalid(format!(
            "workspace Explore navigation entry section '{section}' must be declared in sections"
        ));
    }
    if let Some(section) = navigation
        .sections
        .iter()
        .find(|section| !used_sections.contains(section.as_str()))
    {
        return invalid(format!(
            "workspace Explore navigation section '{section}' groups no entries"
        ));
    }
    let mut blueprint_keys = HashSet::new();
    for entry in &mut navigation.entries {
        if entry.blueprint.len() > MAX_IDENTIFIER_BYTES
            || !entry.blueprint.starts_with("blueprints/")
            || !blueprint_keys.insert(entry.blueprint.clone())
        {
            return invalid(format!(
                "workspace Explore navigation blueprint reference '{}' is invalid or duplicated",
                entry.blueprint
            ));
        }
        let Some(blueprint) = blueprints.get(&entry.blueprint) else {
            return invalid(format!(
                "workspace Explore navigation references undeclared blueprint '{}'",
                entry.blueprint
            ));
        };
        if blueprint.kind() != BlueprintKind::Record {
            return invalid(format!(
                "workspace Explore navigation blueprint '{}' must be a record blueprint",
                entry.blueprint
            ));
        }
        if entry.visible_to_role_codes.len() > MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ROLES {
            return invalid(format!(
                "workspace Explore navigation entry '{}' declares too many role codes",
                entry.blueprint
            ));
        }
        for role_code in &entry.visible_to_role_codes {
            if !is_valid_stable_code(role_code) {
                return invalid(format!(
                    "workspace Explore navigation role code '{role_code}' is invalid"
                ));
            }
        }
        entry.visible_to_role_codes.sort();
        if entry
            .visible_to_role_codes
            .windows(2)
            .any(|pair| pair[0] == pair[1])
        {
            return invalid(format!(
                "workspace Explore navigation entry '{}' contains duplicate role codes",
                entry.blueprint
            ));
        }
    }
    Ok(Some(navigation))
}

pub(super) fn validate_lexicon(
    manifest: &SolutionPackManifest,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<Vec<attricat_lexicon::Entry>>, SolutionPackError> {
    let Some(resource) = manifest
        .resources
        .workspace_settings
        .iter()
        .find(|resource| resource.key == "workspace/lexicon")
    else {
        return Ok(None);
    };
    let lexicon: SolutionPackLexicon =
        serde_json::from_slice(&files[&resource.path]).map_err(|_| {
            SolutionPackError::Invalid("workspace lexicon is not valid strict JSON".into())
        })?;
    if lexicon.format_version != SOLUTION_PACK_RESOURCE_FORMAT_VERSION {
        return invalid(format!(
            "workspace lexicon has unsupported format_version {}",
            lexicon.format_version
        ));
    }
    if lexicon.kind != "lexicon" {
        return invalid("workspace lexicon kind must be 'lexicon'");
    }
    if lexicon.languages.is_empty() {
        return invalid("workspace lexicon must contain at least one language");
    }
    let mut languages = HashSet::new();
    let mut entries = Vec::new();
    for language in lexicon.languages {
        let file = attricat_lexicon::LexiconFile {
            format_version: attricat_lexicon::LEXICON_FILE_FORMAT_VERSION,
            language: language.language,
            entries: language.entries,
        };
        let canonical = attricat_lexicon::canonical_language(&file.language).ok_or_else(|| {
            SolutionPackError::Invalid(format!(
                "workspace lexicon language '{}' is unsupported",
                file.language
            ))
        })?;
        if !languages.insert(canonical.clone()) {
            return invalid(format!(
                "workspace lexicon language '{canonical}' is duplicated"
            ));
        }
        if file.entries.is_empty() {
            return invalid(format!(
                "workspace lexicon language '{canonical}' must contain at least one entry"
            ));
        }
        entries.extend(file.into_entries().map_err(|error| {
            SolutionPackError::Invalid(format!(
                "workspace lexicon language '{canonical}' is invalid: {error}"
            ))
        })?);
        if entries.len() > attricat_lexicon::MAX_FILE_ENTRIES {
            return invalid(format!(
                "workspace lexicon must contain at most {} entries",
                attricat_lexicon::MAX_FILE_ENTRIES
            ));
        }
    }
    Ok(Some(entries))
}

pub(super) fn validate_extension_layout(
    manifest: &SolutionPackManifest,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<SolutionPackExtensionLayout>, SolutionPackError> {
    let Some(resource) = manifest
        .resources
        .workspace_settings
        .iter()
        .find(|resource| resource.key == "workspace/extension-layout")
    else {
        return Ok(None);
    };
    let layout: SolutionPackExtensionLayout = serde_json::from_slice(&files[&resource.path])
        .map_err(|_| {
            SolutionPackError::Invalid("workspace extension layout is not valid strict JSON".into())
        })?;
    if layout.format_version != SOLUTION_PACK_RESOURCE_FORMAT_VERSION {
        return invalid(format!(
            "workspace extension layout has unsupported format_version {}",
            layout.format_version
        ));
    }
    if layout.kind != "extension_layout" {
        return invalid("workspace extension layout kind must be 'extension_layout'");
    }
    if layout.entries.is_empty()
        || layout.entries.len() > MAX_SOLUTION_PACK_EXTENSION_LAYOUT_ENTRIES
    {
        return invalid(format!(
            "workspace extension layout must contain 1-{MAX_SOLUTION_PACK_EXTENSION_LAYOUT_ENTRIES} entries"
        ));
    }
    let requirements = manifest
        .extensions
        .iter()
        .map(|requirement| requirement.id.as_str())
        .collect::<HashSet<_>>();
    let mut contributions = HashSet::new();
    for entry in &layout.entries {
        let Some((extension_id, _)) = entry.contribution.split_once(':') else {
            return invalid(format!(
                "workspace extension layout contribution '{}' is invalid",
                entry.contribution
            ));
        };
        if !valid_contribution_key(&entry.contribution)
            || !contributions.insert(entry.contribution.as_str())
        {
            return invalid(format!(
                "workspace extension layout contribution '{}' is invalid or duplicated",
                entry.contribution
            ));
        }
        if !requirements.contains(extension_id) {
            return invalid(format!(
                "workspace extension layout contribution '{}' has no extension requirement",
                entry.contribution
            ));
        }
        let Ok(outlet) = serde_json::from_value::<crate::extensions::UiOutlet>(Value::String(
            entry.outlet.clone(),
        )) else {
            return invalid(format!(
                "workspace extension layout outlet '{}' is invalid",
                entry.outlet
            ));
        };
        if outlet.blueprint_view().is_some() {
            return invalid(format!(
                "workspace extension layout outlet '{}' is placed by blueprint views, not the workspace layout",
                entry.outlet
            ));
        }
        if entry.promoted && (entry.outlet != "navigation" || entry.hidden) {
            return invalid(format!(
                "workspace extension layout contribution '{}' may be promoted only as visible navigation",
                entry.contribution
            ));
        }
    }
    Ok(Some(layout))
}
