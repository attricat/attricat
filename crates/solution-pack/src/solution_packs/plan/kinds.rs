//! The named values a stored plan uses.

attricat_domain::code_enum! {
    /// The kind of resource a plan maps or acts on. Persisted as the
    /// `resource_kind` of plan mappings, plan actions and application steps.
    pub enum PlanResourceKind (UnknownPlanResourceKind: "solution-pack plan resource kind") {
        Blueprint => "blueprint",
        PresentationAsset => "presentation_asset",
        WorkspaceSetting => "workspace_setting",
        Prerequisite => "prerequisite",
        Context => "context",
        PublicationChannel => "publication_channel",
        Rule => "rule",
        Workflow => "workflow",
        SavedSearch => "saved_search",
        SampleRecord => "sample_record",
    }
}

attricat_domain::code_enum! {
    /// How a plan mapping chooses its workspace target.
    pub enum MappingKind (UnknownMappingKind: "solution-pack plan mapping kind") {
        /// An existing workspace resource selected explicitly or by a prerequisite.
        Existing => "existing",
        /// A resource the plan creates under a generated identity.
        Create => "create",
        /// A workspace-wide setting.
        Workspace => "workspace",
    }
}

attricat_domain::code_enum! {
    /// What applying a plan does with one resource. Persisted as the `action` of
    /// plan actions.
    pub enum PlanActionKind (UnknownPlanActionKind: "solution-pack plan action") {
        Create => "create",
        Map => "map",
        Append => "append",
        Satisfied => "satisfied",
        Skip => "skip",
        Conflict => "conflict",
        Blocked => "blocked",
    }
}

impl PlanActionKind {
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
