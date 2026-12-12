//! The manifest and the resource files it declares.

use super::*;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackManifest {
    pub manifest_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub attricat: SolutionPackAttricat,
    pub resources: SolutionPackResources,
    #[serde(default)]
    pub extensions: Vec<SolutionPackExtensionRequirement>,
    #[serde(default, deserialize_with = "deserialize_optional_non_null")]
    pub documentation: Option<SolutionPackDocumentation>,
    #[serde(default, deserialize_with = "deserialize_optional_non_null")]
    pub checks: Option<SolutionPackFileRef>,
    /// Seeds that must already be applied; see [`SolutionPackPrerequisite`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prerequisites: Vec<SolutionPackPrerequisite>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackDocumentation {
    #[serde(default, deserialize_with = "deserialize_optional_non_null")]
    pub readme: Option<SolutionPackFileRef>,
    #[serde(default, deserialize_with = "deserialize_optional_non_null")]
    pub release_notes: Option<SolutionPackFileRef>,
    #[serde(default, deserialize_with = "deserialize_optional_non_null")]
    pub setup_checklist: Option<SolutionPackFileRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackFileRef {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackSetupChecklist {
    pub format_version: u32,
    pub items: Vec<SolutionPackSetupChecklistItem>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackSetupChecklistItem {
    pub key: String,
    pub title: String,
    pub markdown: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub check: Option<String>,
}

/// Resource keys of the workspace settings a pack may declare. Each one's file
/// is its key with [`WORKSPACE_SETTING_FILE_EXTENSION`].
pub const EXPLORE_NAVIGATION_KEY: &str = "workspace/explore-navigation";
pub const LEXICON_KEY: &str = "workspace/lexicon";
pub const EXTENSION_LAYOUT_KEY: &str = "workspace/extension-layout";
pub(super) const WORKSPACE_SETTING_KEYS: [&str; 3] =
    [EXPLORE_NAVIGATION_KEY, LEXICON_KEY, EXTENSION_LAYOUT_KEY];
pub(super) const WORKSPACE_SETTING_FILE_EXTENSION: &str = ".json";

/// Names of the workspace settings: the `kind` of each one's file, and the
/// setting a plan mapping or action reports.
pub const EXPLORE_NAVIGATION_SETTING: &str = "explore_navigation";
pub const LEXICON_SETTING: &str = "lexicon";
pub const EXTENSION_LAYOUT_SETTING: &str = "extension_layout";

fn deserialize_optional_non_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackChecksFile {
    pub format_version: u32,
    pub checks: Vec<SolutionPackCheckDefinition>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackCheckDefinition {
    pub key: String,
    pub title: String,
    pub predicate: SolutionPackCheckPredicate,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SolutionPackCheckPredicate {
    BlueprintPublished { blueprint: String },
    ExtensionInstalled { extension: String },
    ExtensionEnabled { extension: String },
    ExtensionConfigurationMatches { extension: String },
    ExploreNavigationEntryPresent { blueprint: String },
    WorkspaceExtensionLayoutPlacementPresent { contribution: String },
}

impl SolutionPackCheckPredicate {
    pub fn predicate_type(&self) -> &'static str {
        match self {
            Self::BlueprintPublished { .. } => "blueprint_published",
            Self::ExtensionInstalled { .. } => "extension_installed",
            Self::ExtensionEnabled { .. } => "extension_enabled",
            Self::ExtensionConfigurationMatches { .. } => "extension_configuration_matches",
            Self::ExploreNavigationEntryPresent { .. } => "explore_navigation_entry_present",
            Self::WorkspaceExtensionLayoutPlacementPresent { .. } => {
                "workspace_extension_layout_placement_present"
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackAttricat {
    pub host_api: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackResources {
    #[serde(default)]
    pub blueprints: Vec<SolutionPackResource>,
    #[serde(default)]
    pub workspace_settings: Vec<SolutionPackResource>,
    #[serde(default)]
    pub presentation_assets: Vec<SolutionPackPresentationAssetResource>,
    #[serde(default, deserialize_with = "deserialize_optional_non_null")]
    pub sample_data: Option<SolutionPackSampleDataResource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<SolutionPackResource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<SolutionPackResource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_searches: Vec<SolutionPackResource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contexts: Vec<SolutionPackResource>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackSampleDataResource {
    pub key: String,
    pub path: String,
    pub sha256: String,
    /// Bundled files that sample records attach through ordinary file storage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SolutionPackFileRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackPresentationAssetResource {
    pub key: String,
    pub path: String,
    pub required: bool,
    pub purpose: String,
    pub media_type: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackResource {
    pub key: String,
    pub path: String,
    pub required: bool,
    pub sha256: String,
    /// Blueprints only: reuse the exact blueprint a prerequisite seed installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse: Option<SolutionPackBlueprintReuse>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackExtensionRequirement {
    pub key: String,
    pub id: String,
    pub version: String,
    pub required: bool,
    pub configuration_template: Option<SolutionPackConfigurationTemplateRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackConfigurationTemplateRef {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackExploreNavigation {
    pub format_version: u32,
    pub kind: String,
    /// Section labels in sidebar order. Every one groups at least one entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<String>,
    pub entries: Vec<SolutionPackExploreNavigationEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackExploreNavigationEntry {
    pub blueprint: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visible_to_role_codes: Vec<String>,
    /// One of the declared `sections`. Without one, the pack leaves the
    /// shortcut's grouping to the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

/// Translations for `{{…}}` references in the pack's catalog labels, applied
/// as solution-pack lexicon entries that workspace entries override.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackLexicon {
    pub format_version: u32,
    pub kind: String,
    pub languages: Vec<SolutionPackLexiconLanguage>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackLexiconLanguage {
    pub language: String,
    pub entries: Vec<attricat_lexicon::LexiconFileEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackExtensionLayout {
    pub format_version: u32,
    pub kind: String,
    pub entries: Vec<SolutionPackExtensionLayoutEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolutionPackExtensionLayoutEntry {
    pub contribution: String,
    pub outlet: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub promoted: bool,
    pub required: bool,
}
