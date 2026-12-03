//! The named values a stored plan uses.

use super::*;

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
