//! Strict, side-effect-free validation for solution-pack v1 archives.
//!
//! A validated pack is still only portable input to a future workspace plan. This
//! module neither persists a pack nor applies its resources.

use attricat_domain::attribute_options::{Cardinality, ContextEditable};
use attricat_domain::navigation::{MAX_EXPLORE_NAVIGATION_SECTION_CHARS, is_valid_section_label};
use attricat_domain::value_type::ValueType;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::{Cursor, Read},
    path::{Component, Path},
};

use attricat_blueprint::BlueprintKind;
use attricat_validation::is_valid_code;
use semver::{Version, VersionReq};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;

use crate::{
    extensions::valid_contribution_key,
    solution_pack_sample_data::{
        ValidatedSampleData, explicit_fact_attribute_codes, prohibited_attribute_code,
        prohibited_numeric, prohibited_scalar, validate_sample_data,
    },
    solution_pack_seeds::{
        SeedContext, SeedRule, SeedSavedSearch, SeedWorkflow, SolutionPackBlueprintReuse,
        SolutionPackPrerequisite, ValidatedSeeds, seed_resources, validate_seed_content,
        validate_seed_manifest,
    },
};

mod blueprints;
mod guidance;
mod plan;
mod presentation_assets;
#[cfg(test)]
mod tests;

use blueprints::validate_content;
use guidance::{validate_configuration_templates, validate_guidance_and_checks};
use presentation_assets::{validate_presentation_asset_resource, validate_presentation_assets};

pub use guidance::{
    CONFIGURATION_TEMPLATE_REF_KEY, json_deep_contains, resolve_configuration_template,
};
pub use plan::*;
pub use presentation_assets::validate_presentation_asset_bytes;

mod limits;
mod manifest;
mod sample_facts;
mod validation;

use limits::MAX_DESCRIPTION_BYTES;
pub(crate) use limits::{
    MAX_ARCHIVE_PATH_BYTES, MAX_IDENTIFIER_BYTES, MAX_NAME_BYTES, MAX_VERSION_REQUIREMENT_BYTES,
};
pub use limits::{
    MAX_SOLUTION_PACK_ARCHIVE_BYTES, MAX_SOLUTION_PACK_ARCHIVE_ENTRIES,
    MAX_SOLUTION_PACK_ASSET_DIMENSION, MAX_SOLUTION_PACK_ASSET_PIXELS,
    MAX_SOLUTION_PACK_BLUEPRINT_ATTRIBUTES, MAX_SOLUTION_PACK_BLUEPRINT_INCLUDES,
    MAX_SOLUTION_PACK_BLUEPRINTS, MAX_SOLUTION_PACK_CHECK_RUN_RESPONSE_BYTES,
    MAX_SOLUTION_PACK_CHECKLIST_BYTES, MAX_SOLUTION_PACK_CHECKLIST_ITEMS, MAX_SOLUTION_PACK_CHECKS,
    MAX_SOLUTION_PACK_CHECKS_BYTES, MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_BYTES,
    MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_DEPTH, MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_ITEMS,
    MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_KEY_BYTES,
    MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_STRING_BYTES, MAX_SOLUTION_PACK_EXPANDED_BYTES,
    MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ENTRIES, MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ROLES,
    MAX_SOLUTION_PACK_EXTENSION_LAYOUT_ENTRIES, MAX_SOLUTION_PACK_EXTENSION_REQUIREMENTS,
    MAX_SOLUTION_PACK_FILE_BYTES, MAX_SOLUTION_PACK_INSPECTION_RESPONSE_BYTES,
    MAX_SOLUTION_PACK_MANIFEST_BYTES, MAX_SOLUTION_PACK_PLAN_RESPONSE_BYTES,
    MAX_SOLUTION_PACK_PREFIX_BYTES, MAX_SOLUTION_PACK_PRESENTATION_ASSET_BYTES,
    MAX_SOLUTION_PACK_PRESENTATION_ASSET_TOTAL_BYTES, MAX_SOLUTION_PACK_PRESENTATION_ASSETS,
    MAX_SOLUTION_PACK_README_BYTES, MAX_SOLUTION_PACK_RELEASE_NOTES_BYTES,
    MAX_SOLUTION_PACK_RESOLVED_INCLUDE_ATTRIBUTES, MAX_SOLUTION_PACK_SVG_BYTES,
    MAX_SOLUTION_PACK_TOTAL_BLUEPRINT_COMPLEXITY, MAX_SOLUTION_PACK_WORKSPACE_SETTINGS,
    SOLUTION_PACK_DEFINITION_EXTENSION, SOLUTION_PACK_MANIFEST_PATH,
    SOLUTION_PACK_MANIFEST_VERSION, SOLUTION_PACK_PLAN_EXPIRY_HOURS,
    SOLUTION_PACK_RESOURCE_FORMAT_VERSION,
};
pub use manifest::{
    EXPLORE_NAVIGATION_KEY, EXPLORE_NAVIGATION_SETTING, EXTENSION_LAYOUT_KEY,
    EXTENSION_LAYOUT_SETTING, LEXICON_KEY, LEXICON_SETTING, SolutionPackAttricat,
    SolutionPackCheckDefinition, SolutionPackCheckPredicate, SolutionPackChecksFile,
    SolutionPackConfigurationTemplateRef, SolutionPackDocumentation, SolutionPackExploreNavigation,
    SolutionPackExploreNavigationEntry, SolutionPackExtensionLayout,
    SolutionPackExtensionLayoutEntry, SolutionPackExtensionRequirement, SolutionPackFileRef,
    SolutionPackLexicon, SolutionPackLexiconLanguage, SolutionPackManifest,
    SolutionPackPresentationAssetResource, SolutionPackResource, SolutionPackResources,
    SolutionPackSampleDataResource, SolutionPackSetupChecklist, SolutionPackSetupChecklistItem,
};
use manifest::{WORKSPACE_SETTING_FILE_EXTENSION, WORKSPACE_SETTING_KEYS};
use sample_facts::validate_sample_resource;
use validation::{
    validate_declared_files, validate_explore_navigation, validate_extension_layout,
    validate_lexicon, validate_manifest,
};

/// Chunk size for draining the archive after the tar end marker.
const TRAILING_READ_BUFFER_BYTES: usize = 8 * 1024;
const SHA256_BYTES: usize = 32;
const SHA256_HEX_CHARS: usize = SHA256_BYTES * 2;

#[derive(Clone, Debug)]
pub struct NormalizedPresentationAsset {
    pub bytes: Vec<u8>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct ValidatedPresentationAsset {
    pub key: String,
    pub purpose: String,
    pub media_type: String,
    pub source_sha256: String,
    pub source_byte_size: usize,
    pub stored_sha256: String,
    pub stored_bytes: Vec<u8>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SolutionPackError {
    #[error("solution-pack manifest_version {0} is unsupported")]
    UnsupportedManifestVersion(u32),
    #[error("{0}")]
    Invalid(String),
}

/// An archive whose container, manifest, declared files, content, and logical
/// references have all been validated without reading or mutating workspace state.
#[derive(Debug)]
pub struct ValidatedSolutionPack {
    manifest: SolutionPackManifest,
    archive_sha256: String,
    files: BTreeMap<String, Vec<u8>>,
    blueprints: BTreeMap<String, SolutionPackBlueprint>,
    explore_navigation: Option<SolutionPackExploreNavigation>,
    extension_layout: Option<SolutionPackExtensionLayout>,
    lexicon: Option<Vec<attricat_lexicon::Entry>>,
    configuration_templates: BTreeMap<String, Value>,
    presentation_assets: BTreeMap<String, ValidatedPresentationAsset>,
    sample_data: Option<ValidatedSampleData>,
    guidance: SolutionPackGuidance,
    checks: Vec<SolutionPackCheckDefinition>,
    seeds: ValidatedSeeds,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SolutionPackGuidance {
    pub readme_markdown: Option<String>,
    pub release_notes_markdown: Option<String>,
    pub setup_checklist: Option<SolutionPackSetupChecklist>,
}

/// A validated portable blueprint source. References in this source remain
/// pack-local logical keys until a future workspace plan maps them to native
/// blueprint codes and revisions.
#[derive(Debug)]
pub struct SolutionPackBlueprint {
    key: String,
    code: String,
    source: String,
    includes: Vec<SolutionPackBlueprintInclude>,
    dependencies: BTreeSet<String>,
    table_path_dependencies: BTreeSet<String>,
    /// Other blueprints an attribute's `default_from` path reads from, which
    /// saving the blueprint resolves, so they are published first.
    default_from_dependencies: BTreeSet<String>,
    /// Blueprints a movement targets or reads its factor from, which
    /// publication checks, so they are published first.
    movement_dependencies: BTreeSet<String>,
    kind: BlueprintKind,
    effective_attributes: Vec<attricat_blueprint::EffectiveAttribute>,
    unique_keys: Vec<attricat_blueprint::UniqueKeyDefinition>,
    /// `(view, "<extension-id>/<contribution-id>")` for each entry the
    /// blueprint's `detail` and `table` views list under `extensions`.
    view_extensions: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct SolutionPackBlueprintInclude {
    alias: String,
    key: String,
}

impl SolutionPackBlueprint {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn includes(&self) -> &[SolutionPackBlueprintInclude] {
        &self.includes
    }

    pub fn dependencies(&self) -> &BTreeSet<String> {
        &self.dependencies
    }

    pub fn table_path_dependencies(&self) -> &BTreeSet<String> {
        &self.table_path_dependencies
    }

    pub fn default_from_dependencies(&self) -> &BTreeSet<String> {
        &self.default_from_dependencies
    }

    pub fn view_extensions(&self) -> &[(String, String)] {
        &self.view_extensions
    }

    pub fn movement_dependencies(&self) -> &BTreeSet<String> {
        &self.movement_dependencies
    }

    pub fn kind(&self) -> BlueprintKind {
        self.kind.clone()
    }

    pub fn effective_attributes(&self) -> &[attricat_blueprint::EffectiveAttribute] {
        &self.effective_attributes
    }

    pub fn unique_keys(&self) -> &[attricat_blueprint::UniqueKeyDefinition] {
        &self.unique_keys
    }
}

impl SolutionPackBlueprintInclude {
    pub fn alias(&self) -> &str {
        &self.alias
    }

    pub fn key(&self) -> &str {
        &self.key
    }
}

#[derive(Clone, Copy)]
struct ArchiveLimits {
    compressed_bytes: usize,
    expanded_bytes: usize,
    file_bytes: usize,
    manifest_bytes: usize,
    entries: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            compressed_bytes: MAX_SOLUTION_PACK_ARCHIVE_BYTES,
            expanded_bytes: MAX_SOLUTION_PACK_EXPANDED_BYTES,
            file_bytes: MAX_SOLUTION_PACK_FILE_BYTES,
            manifest_bytes: MAX_SOLUTION_PACK_MANIFEST_BYTES,
            entries: MAX_SOLUTION_PACK_ARCHIVE_ENTRIES,
        }
    }
}

impl ValidatedSolutionPack {
    pub fn from_tar_zst(archive: &[u8]) -> Result<Self, SolutionPackError> {
        Self::from_tar_zst_with_limits(archive, ArchiveLimits::default())
    }

    fn from_tar_zst_with_limits(
        archive: &[u8],
        limits: ArchiveLimits,
    ) -> Result<Self, SolutionPackError> {
        if archive.len() > limits.compressed_bytes {
            return invalid("solution-pack archive exceeds the compressed size limit");
        }

        let decoder = zstd::stream::read::Decoder::new(Cursor::new(archive)).map_err(|_| {
            SolutionPackError::Invalid("solution-pack archive is not valid zstd data".into())
        })?;
        // The extra byte lets us distinguish an exact-limit stream from a stream
        // that would expand beyond the limit. Draining after tar parsing also
        // accounts for tar padding and trailing decompressed data.
        let bounded_decoder = decoder.take(limits.expanded_bytes as u64 + 1);
        let mut tar = tar::Archive::new(bounded_decoder);
        let mut files = BTreeMap::new();
        let mut seen_paths = HashSet::new();
        let mut total_file_bytes = 0usize;
        let mut entries = tar.entries().map_err(|_| {
            SolutionPackError::Invalid("solution-pack archive is not valid tar data".into())
        })?;

        for (index, entry) in entries.by_ref().enumerate() {
            if index >= limits.entries {
                return invalid("solution-pack archive has too many entries");
            }
            let mut entry = entry.map_err(|_| {
                SolutionPackError::Invalid("solution-pack archive has an invalid entry".into())
            })?;
            let path = entry
                .path()
                .map_err(|_| {
                    SolutionPackError::Invalid("solution-pack archive entry path is invalid".into())
                })?
                .to_str()
                .ok_or_else(|| {
                    SolutionPackError::Invalid(
                        "solution-pack archive entry paths must be UTF-8".into(),
                    )
                })?
                .to_owned();
            let entry_type = entry.header().entry_type();
            let normalized_path = if entry_type.is_dir() {
                path.strip_suffix('/').unwrap_or(&path)
            } else {
                &path
            };
            if !safe_archive_path(normalized_path) {
                return invalid("solution-pack archive has an unsafe entry path");
            }
            if !seen_paths.insert(normalized_path.to_owned()) {
                return invalid("solution-pack archive contains duplicate entry paths");
            }
            if entry_type.is_dir() {
                continue;
            }
            if !entry_type.is_file() {
                return invalid("solution-pack archive contains a non-file entry");
            }

            let declared_size = usize::try_from(entry.size()).map_err(|_| {
                SolutionPackError::Invalid("solution-pack archive entry is too large".into())
            })?;
            let per_file_limit = if path == SOLUTION_PACK_MANIFEST_PATH {
                limits.manifest_bytes
            } else {
                limits.file_bytes
            };
            if declared_size > per_file_limit {
                return invalid(if path == SOLUTION_PACK_MANIFEST_PATH {
                    "solution-pack manifest exceeds the size limit"
                } else {
                    "solution-pack archive file exceeds the per-file size limit"
                });
            }
            if total_file_bytes.saturating_add(declared_size) > limits.expanded_bytes {
                return invalid("solution-pack archive exceeds the expanded size limit");
            }

            let mut bytes = Vec::with_capacity(declared_size);
            entry
                .by_ref()
                .take(declared_size as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| {
                    SolutionPackError::Invalid(
                        "solution-pack archive entry could not be read".into(),
                    )
                })?;
            if bytes.len() != declared_size {
                return invalid("solution-pack archive entry size is invalid");
            }
            total_file_bytes += bytes.len();
            files.insert(path, bytes);
        }

        let mut bounded_decoder = tar.into_inner();
        let mut trailing = [0u8; TRAILING_READ_BUFFER_BYTES];
        loop {
            let count = bounded_decoder.read(&mut trailing).map_err(|_| {
                SolutionPackError::Invalid("solution-pack archive could not be decompressed".into())
            })?;
            if count == 0 {
                break;
            }
            if trailing[..count].iter().any(|byte| *byte != 0) {
                return invalid("solution-pack archive contains data after the tar end marker");
            }
        }
        if bounded_decoder.limit() == 0 {
            return invalid("solution-pack archive exceeds the expanded size limit");
        }

        let manifest_bytes = files.remove(SOLUTION_PACK_MANIFEST_PATH).ok_or_else(|| {
            SolutionPackError::Invalid(format!(
                "solution-pack archive must contain {SOLUTION_PACK_MANIFEST_PATH} at its root"
            ))
        })?;
        let manifest: SolutionPackManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|_| {
                SolutionPackError::Invalid(
                    "solution-pack.json is not a valid strict v1 manifest".into(),
                )
            })?;
        validate_manifest(&manifest)?;
        validate_declared_files(&manifest, &files)?;
        let blueprints = validate_content(&manifest, &files)?;
        let seeds = validate_seed_content(&manifest, &files, &blueprints)?;
        let explore_navigation = validate_explore_navigation(&manifest, &files, &blueprints)?;
        let extension_layout = validate_extension_layout(&manifest, &files)?;
        let lexicon = validate_lexicon(&manifest, &files)?;
        let configuration_templates = validate_configuration_templates(&manifest, &files)?;
        let presentation_assets = validate_presentation_assets(&manifest, &files)?;
        let sample_data = validate_sample_resource(&manifest, &files, &blueprints, &seeds)?;
        let (guidance, checks) =
            validate_guidance_and_checks(&manifest, &files, &extension_layout)?;

        Ok(Self {
            manifest,
            archive_sha256: sha256_hex(archive),
            files,
            blueprints,
            explore_navigation,
            extension_layout,
            lexicon,
            configuration_templates,
            presentation_assets,
            sample_data,
            guidance,
            checks,
            seeds,
        })
    }

    pub fn manifest(&self) -> &SolutionPackManifest {
        &self.manifest
    }

    pub fn archive_sha256(&self) -> &str {
        &self.archive_sha256
    }

    pub fn files(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.files
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
    }

    pub fn blueprint(&self, key: &str) -> Option<&SolutionPackBlueprint> {
        self.blueprints.get(key)
    }

    pub fn explore_navigation(&self) -> Option<&SolutionPackExploreNavigation> {
        self.explore_navigation.as_ref()
    }

    pub fn extension_layout(&self) -> Option<&SolutionPackExtensionLayout> {
        self.extension_layout.as_ref()
    }

    /// Validated, normalized lexicon entries across all languages.
    pub fn lexicon(&self) -> Option<&[attricat_lexicon::Entry]> {
        self.lexicon.as_deref()
    }

    /// The configuration template as the pack declares it, references and
    /// all; see [`resolve_configuration_template`].
    pub fn configuration_template(&self, key: &str) -> Option<&Value> {
        self.configuration_templates.get(key)
    }

    /// The configuration template with each blueprint reference replaced by
    /// the code the pack itself gives that blueprint. Its shape is what a
    /// plan writes, so it is what the extension's schema is checked against
    /// before mappings are known.
    pub fn configuration_template_with_pack_codes(&self, key: &str) -> Option<Value> {
        self.configuration_template(key).map(|template| {
            resolve_configuration_template(template, &|blueprint| {
                self.blueprint(blueprint)
                    .map(|blueprint| blueprint.code().to_owned())
            })
        })
    }

    pub fn presentation_asset(&self, key: &str) -> Option<&ValidatedPresentationAsset> {
        self.presentation_assets.get(key)
    }

    pub fn presentation_assets(&self) -> impl Iterator<Item = &ValidatedPresentationAsset> {
        self.presentation_assets.values()
    }

    pub fn sample_data(&self) -> Option<&ValidatedSampleData> {
        self.sample_data.as_ref()
    }

    pub fn guidance(&self) -> &SolutionPackGuidance {
        &self.guidance
    }

    pub fn checks(&self) -> &[SolutionPackCheckDefinition] {
        &self.checks
    }

    /// A declared archive file, such as a bundled sample file.
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    pub fn rule(&self, key: &str) -> Option<&SeedRule> {
        self.seeds.rules.get(key)
    }

    pub fn workflow(&self, key: &str) -> Option<&SeedWorkflow> {
        self.seeds.workflows.get(key)
    }

    pub fn saved_search(&self, key: &str) -> Option<&SeedSavedSearch> {
        self.seeds.saved_searches.get(key)
    }

    pub fn context(&self, key: &str) -> Option<&SeedContext> {
        self.seeds.contexts.get(key)
    }

    pub fn contexts(&self) -> impl Iterator<Item = &SeedContext> {
        self.seeds.contexts.values()
    }
}

pub(crate) fn validate_acyclic<'a>(
    graph: &HashMap<&'a str, Vec<&'a str>>,
    label: &str,
) -> Result<(), SolutionPackError> {
    fn visit<'a>(
        node: &'a str,
        graph: &HashMap<&'a str, Vec<&'a str>>,
        visiting: &mut HashSet<&'a str>,
        visited: &mut HashSet<&'a str>,
        label: &str,
    ) -> Result<(), SolutionPackError> {
        if visited.contains(node) {
            return Ok(());
        }
        if !visiting.insert(node) {
            return invalid(format!("{label} references contain a cycle at '{node}'"));
        }
        if let Some(dependencies) = graph.get(node) {
            for dependency in dependencies {
                visit(dependency, graph, visiting, visited, label)?;
            }
        }
        visiting.remove(node);
        visited.insert(node);
        Ok(())
    }

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    for node in graph.keys() {
        visit(node, graph, &mut visiting, &mut visited, label)?;
    }
    Ok(())
}

pub(crate) fn validate_pack_id(value: &str) -> Result<(), SolutionPackError> {
    if value.is_empty()
        || value.len() > MAX_IDENTIFIER_BYTES
        || value.split('.').count() < 2
        || !value.split('.').all(is_valid_id_segment)
    {
        return invalid("id must be a lowercase reverse-DNS-style stable identifier");
    }
    Ok(())
}

fn is_valid_id_segment(segment: &str) -> bool {
    segment
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase())
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !segment.ends_with('-')
}

pub(crate) fn is_valid_stable_code(value: &str) -> bool {
    value.len() <= MAX_IDENTIFIER_BYTES
        && is_valid_code(value)
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
        && uuid::Uuid::parse_str(value).is_err()
}

pub(crate) fn validate_bounded_text(
    value: &str,
    field: &str,
    max_bytes: usize,
) -> Result<(), SolutionPackError> {
    if value.is_empty()
        || value.trim() != value
        || value.len() > max_bytes
        || value.chars().any(|character| {
            (character.is_control() && !matches!(character, '\n' | '\t'))
                || ('\u{7f}'..='\u{9f}').contains(&character)
        })
    {
        return invalid(format!(
            "{field} must be non-empty, trimmed, control-free, and at most {max_bytes} bytes"
        ));
    }
    Ok(())
}

fn is_safe_configuration_template_path(value: &str) -> bool {
    value.strip_prefix("extensions/").is_some_and(|path| {
        path.ends_with(".json")
            && path.split('/').all(|component| {
                component
                    .bytes()
                    .next()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                    && component.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
                    })
            })
    })
}

pub(crate) fn safe_archive_path(value: &str) -> bool {
    if value.is_empty()
        || value.len() > MAX_ARCHIVE_PATH_BYTES
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains(['\\', '\0', ':'])
        || value
            .chars()
            .any(|character| character <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&character))
        || value.split('/').any(|part| part.is_empty())
    {
        return false;
    }
    Path::new(value)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
}

pub(crate) fn resource_code(key: &str) -> &str {
    key.rsplit_once('/').expect("resource key validated").1
}

pub fn parse_version_req(value: &str) -> Result<VersionReq, semver::Error> {
    VersionReq::parse(value).or_else(|original_error| {
        let comparators = value.split_ascii_whitespace().collect::<Vec<_>>();
        if comparators.len() < 2 || comparators.iter().any(|item| item.contains(',')) {
            return Err(original_error);
        }
        VersionReq::parse(&comparators.join(", "))
    })
}

pub(crate) fn parse_sha256(value: &str) -> Result<[u8; SHA256_BYTES], ()> {
    if value.len() != SHA256_HEX_CHARS
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(());
    }
    let mut digest = [0u8; SHA256_BYTES];
    for (index, byte) in digest.iter_mut().enumerate() {
        let offset = index * 2;
        *byte = (hex_nibble(value.as_bytes()[offset])? << 4)
            | hex_nibble(value.as_bytes()[offset + 1])?;
    }
    Ok(digest)
}

fn hex_nibble(byte: u8) -> Result<u8, ()> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(()),
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(SHA256_HEX_CHARS);
    for byte in digest {
        use std::fmt::Write;
        write!(&mut output, "{byte:02x}").expect("writing to a String cannot fail");
    }
    output
}

pub(crate) fn invalid<T>(message: impl Into<String>) -> Result<T, SolutionPackError> {
    Err(SolutionPackError::Invalid(message.into()))
}
