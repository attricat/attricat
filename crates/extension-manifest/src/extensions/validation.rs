//! Manifest validation: permissions, server exports, UI contributions, cells and editors.

use super::*;

mod contributions;
mod host_permission;
mod server;

pub(super) use contributions::{
    valid_language_tag, validate_cell, validate_cell_namespace, validate_editor,
};

impl Manifest {
    pub fn validate(&self, host_api: &str) -> Result<(), ManifestError> {
        if self.manifest_version != MANIFEST_VERSION {
            return Err(ManifestError::UnsupportedManifestVersion(
                self.manifest_version,
            ));
        }
        let host = Version::parse(host_api)
            .map_err(|_| ManifestError::Invalid("host API version is invalid".into()))?;
        let range = VersionReq::parse(&self.attricat.host_api).map_err(|_| {
            ManifestError::Invalid("attricat.host_api must be a SemVer range".into())
        })?;
        if !range.matches(&host) {
            return Err(ManifestError::Invalid(
                "attricat.host_api is incompatible with this host".into(),
            ));
        }
        Version::parse(&self.version)
            .map_err(|_| ManifestError::Invalid("version must be SemVer".into()))?;
        if self.name.trim().is_empty()
            || self.description.trim().is_empty()
            || self.icons.is_empty()
        {
            return Err(ManifestError::Invalid(
                "name, description, and at least one icon are required".into(),
            ));
        }
        valid_id(&self.attricat.id, "attricat.id")?;
        let mut ids = HashSet::new();
        for id in self.permissions.iter().chain(&self.optional_permissions) {
            if !CAPABILITIES.contains(&id.as_str()) {
                return Err(ManifestError::Invalid(format!("unknown capability '{id}'")));
            }
            if !ids.insert(id) {
                return Err(ManifestError::Invalid(format!(
                    "duplicate capability '{id}'"
                )));
            }
        }
        let requires_network = self.permissions.iter().any(|p| p == "network.request");
        let may_request_network = requires_network
            || self
                .optional_permissions
                .iter()
                .any(|p| p == "network.request");
        if !self.host_permissions.is_empty() && !requires_network {
            return Err(ManifestError::Invalid(
                "required host_permissions require required network.request".into(),
            ));
        }
        if !self.optional_host_permissions.is_empty() && !may_request_network {
            return Err(ManifestError::Invalid(
                "optional_host_permissions require network.request".into(),
            ));
        }
        for permission in self
            .host_permissions
            .iter()
            .chain(&self.optional_host_permissions)
        {
            permission.validate()?;
            if let Some(field) = &permission.host_from {
                let declared = self.configuration.as_ref().is_some_and(|configuration| {
                    configuration.schema["properties"][field]["type"] == "string"
                });
                if !declared {
                    return Err(ManifestError::Invalid(format!(
                        "host permission '{}' takes its host from '{field}', which the configuration schema must declare as a string",
                        permission.id
                    )));
                }
            }
        }
        unique(
            self.host_permissions
                .iter()
                .chain(&self.optional_host_permissions)
                .map(|p| &p.id),
            "host permission",
        )?;
        if self.artifacts.is_empty() {
            return Err(ManifestError::Invalid(
                "at least one artifact is required".into(),
            ));
        }
        unique(self.artifacts.iter().map(|a| &a.id), "artifact")?;
        for artifact in &self.artifacts {
            artifact.validate()?;
        }
        // Every native contribution runs in the extension's one Worker.
        if self
            .artifacts
            .iter()
            .filter(|artifact| artifact.kind == ArtifactKind::ClientNative)
            .count()
            > 1
        {
            return Err(ManifestError::Invalid(
                "a release may declare at most one client_native artifact".into(),
            ));
        }
        unique(self.dependencies.iter().map(|d| &d.id), "dependency")?;
        for dependency in &self.dependencies {
            valid_id(&dependency.id, "dependency id")?;
            VersionReq::parse(&dependency.version).map_err(|_| {
                ManifestError::Invalid(format!(
                    "dependency '{}' has an invalid SemVer range",
                    dependency.id
                ))
            })?;
        }
        unique(
            self.event_contracts.exports.iter().map(|item| &item.id),
            "event export",
        )?;
        for contract in &self.event_contracts.exports {
            contract.validate(&self.attricat.id)?;
        }
        let consumed_contracts = self
            .event_contracts
            .consumes
            .iter()
            .map(|item| (&item.provider, &item.contract))
            .collect::<HashSet<_>>();
        if consumed_contracts.len() != self.event_contracts.consumes.len() {
            return Err(ManifestError::Invalid(
                "duplicate event contract consumption".into(),
            ));
        }
        for contract in &self.event_contracts.consumes {
            contract.validate(&self.attricat.id)?;
        }
        if !self.event_contracts.exports.is_empty()
            && !self.permissions.iter().any(|item| item == "events.emit")
        {
            return Err(ManifestError::Invalid(
                "event exports require events.emit".into(),
            ));
        }
        if !self.event_contracts.consumes.is_empty()
            && !self
                .permissions
                .iter()
                .any(|item| item == "events.subscribe")
        {
            return Err(ManifestError::Invalid(
                "event contract consumption requires events.subscribe".into(),
            ));
        }
        if let Some(configuration) = &self.configuration
            && (configuration.version == 0 || !configuration.schema.is_object())
        {
            return Err(ManifestError::Invalid(
                "configuration requires a positive version and object JSON Schema".into(),
            ));
        }
        if let Some(configuration) = &self.scoped_configuration {
            if configuration.version == 0
                || !configuration.schema.is_object()
                || configuration.scopes.is_empty()
            {
                return Err(ManifestError::Invalid(
                    "scoped_configuration requires a positive version, object JSON Schema, and scopes".into(),
                ));
            }
            let scopes = configuration.scopes.iter().collect::<HashSet<_>>();
            if scopes.len() != configuration.scopes.len() {
                return Err(ManifestError::Invalid(
                    "scoped_configuration scopes must be unique".into(),
                ));
            }
            if !self
                .permissions
                .iter()
                .chain(&self.optional_permissions)
                .any(|item| item == "configuration.write")
            {
                return Err(ManifestError::Invalid(
                    "scoped_configuration requires configuration.write".into(),
                ));
            }
        }
        if let Some(server) = &self.server {
            unique(
                server.event_handlers.iter().map(|handler| &handler.id),
                "event handler",
            )?;
            for handler in &server.event_handlers {
                handler.validate(&self.permissions)?;
            }
            unique(
                server.commands.iter().map(|command| &command.id),
                "server command",
            )?;
            for command in &server.commands {
                command.validate(&self.permissions)?;
            }
            unique(
                server.operations.iter().map(|operation| &operation.id),
                "server operation",
            )?;
            for operation in &server.operations {
                operation.validate()?;
                if operation.interactive.is_some()
                    && !self
                        .permissions
                        .iter()
                        .chain(&self.optional_permissions)
                        .any(|item| item == "client.operations.start")
                {
                    return Err(ManifestError::Invalid(format!(
                        "interactive operation '{}' requires client.operations.start",
                        operation.id
                    )));
                }
            }
            self.validate_connections_and_exports(server)?;
            self.validate_webhooks(server)?;
            self.validate_secret_declarations(server)?;
            if (!server.event_handlers.is_empty()
                || !server.commands.is_empty()
                || !server.operations.is_empty()
                || !server.webhooks.is_empty())
                && !self
                    .artifacts
                    .iter()
                    .any(|artifact| artifact.kind == ArtifactKind::ServerWasm)
            {
                return Err(ManifestError::Invalid(
                    "event handlers require a server_wasm artifact".into(),
                ));
            }
        }
        let mut attribute_type_versions = HashSet::new();
        for attribute_type in &self.attribute_types {
            attribute_type.validate()?;
            if !attribute_type_versions.insert((&attribute_type.id, &attribute_type.version)) {
                return Err(ManifestError::Invalid(format!(
                    "duplicate attribute type '{}@{}'",
                    attribute_type.id, attribute_type.version
                )));
            }
        }
        unique(
            self.ui.iter().map(|contribution| &contribution.id),
            "UI contribution",
        )?;
        let mut outlets = HashSet::new();
        for contribution in &self.ui {
            valid_id(&contribution.id, "UI contribution id")?;
            let contribution_key = format!("{}:{}", self.attricat.id, contribution.id);
            if !valid_contribution_key(&contribution_key) {
                return Err(ManifestError::Invalid(format!(
                    "UI contribution '{}' stable key exceeds the layout key limit",
                    contribution.id
                )));
            }
            self.validate_contribution_settings(contribution)?;
            let host_rendered = matches!(
                contribution.kind,
                UiContributionKind::Navigation
                    | UiContributionKind::Action
                    | UiContributionKind::Cell
                    | UiContributionKind::FormAssist
            );
            let rendering = self.rendering_mode(contribution);
            if !host_rendered && (contribution.version == 0 || rendering.is_none()) {
                return Err(ManifestError::Invalid(format!(
                    "UI contribution '{}' must reference a client_frame or client_native artifact",
                    contribution.id
                )));
            }
            if let Some(mode) = rendering {
                // Routes have no outlet: they are full pages, drawn in a frame.
                let allowed = contribution
                    .outlet
                    .as_ref()
                    .map_or(&[RenderingMode::Frame][..], UiOutlet::rendering_modes);
                if !allowed.contains(&mode) {
                    return Err(ManifestError::Invalid(format!(
                        "UI contribution '{}' cannot use a {} artifact at this outlet",
                        contribution.id,
                        match mode {
                            RenderingMode::Frame => "client_frame",
                            RenderingMode::Native => "client_native",
                        }
                    )));
                }
            }
            if matches!(contribution.kind, UiContributionKind::Navigation)
                && (contribution.version == 0
                    || contribution.artifact.is_some()
                    || contribution.outlet.is_some()
                    || contribution.route.as_deref().is_none_or(str::is_empty))
            {
                return Err(ManifestError::Invalid(format!(
                    "navigation UI contribution '{}' requires a route and cannot declare an artifact or outlet",
                    contribution.id
                )));
            }
            let expected_view = contribution
                .outlet
                .as_ref()
                .and_then(UiOutlet::blueprint_view);
            match (expected_view, contribution.view) {
                (Some(expected), Some(view)) if expected == view => {}
                (Some(expected), None) => {
                    return Err(ManifestError::Invalid(format!(
                        "UI contribution '{}' must declare view: {}",
                        contribution.id,
                        expected.as_str()
                    )));
                }
                (Some(expected), Some(view)) => {
                    return Err(ManifestError::Invalid(format!(
                        "UI contribution '{}' belongs to the {} view, not {}",
                        contribution.id,
                        expected.as_str(),
                        view.as_str()
                    )));
                }
                (None, Some(_)) => {
                    return Err(ManifestError::Invalid(format!(
                        "only record and Explorer UI contributions may declare view ('{}')",
                        contribution.id
                    )));
                }
                (None, None) => {}
            }
            if matches!(contribution.kind, UiContributionKind::Cell) {
                validate_cell_namespace(&self.attricat.id, &contribution.id)?;
                validate_cell(contribution)?;
            } else if contribution.cell.is_some() {
                return Err(ManifestError::Invalid(format!(
                    "only cell UI contributions may declare cell ('{}')",
                    contribution.id
                )));
            }
            if matches!(contribution.kind, UiContributionKind::Editor) {
                validate_editor(contribution)?;
            } else if contribution.editor.is_some() {
                return Err(ManifestError::Invalid(format!(
                    "only editor UI contributions may declare editor ('{}')",
                    contribution.id
                )));
            }
            if matches!(contribution.kind, UiContributionKind::FormAssist) {
                self.validate_form_assist(contribution)?;
            } else if contribution.form_assist.is_some() {
                return Err(ManifestError::Invalid(format!(
                    "only form_assist UI contributions may declare form_assist ('{}')",
                    contribution.id
                )));
            }
            if matches!(contribution.kind, UiContributionKind::Action) {
                self.validate_action(contribution)?;
            } else if matches!(contribution.kind, UiContributionKind::Tab) {
                self.validate_record_tab(contribution)?;
            } else if matches!(contribution.kind, UiContributionKind::FormAssist) {
                // Its `when` is checked with the rest of the assist.
            } else if contribution.invoke.is_some()
                || contribution.when.is_some()
                || contribution.confirm.is_some()
                || contribution.icon.is_some()
            {
                return Err(ManifestError::Invalid(format!(
                    "only action and tab UI contributions may declare invoke, when, confirm or icon ('{}')",
                    contribution.id
                )));
            }
            for (language, translation) in &contribution.translations {
                let title = translation.title.trim();
                if contribution.title.is_none()
                    || !valid_language_tag(language)
                    || title.is_empty()
                    || title.chars().count() > MAX_TRANSLATED_TITLE_CHARS
                {
                    return Err(ManifestError::Invalid(format!(
                        "UI contribution '{}' has an invalid '{language}' translation",
                        contribution.id
                    )));
                }
            }
            if let Some(outlet) = &contribution.outlet {
                let required = match outlet {
                    UiOutlet::Navigation => None,
                    UiOutlet::RecordTab => Some("client.record_tab"),
                    UiOutlet::BlueprintAttributeConfiguration => {
                        Some("client.blueprint_configuration")
                    }
                    UiOutlet::RecordAction => Some("client.record_action"),
                    UiOutlet::ExplorerRowAction => Some("client.explorer_row_action"),
                    UiOutlet::ExplorerTableCell => Some("client.explorer_table_cell"),
                    UiOutlet::BlueprintDetailPanel => Some("client.blueprint_detail_panel"),
                    UiOutlet::ExplorerAction => Some("client.explorer_action"),
                    UiOutlet::ExplorerBulkAction => Some("client.explorer_bulk_action"),
                    UiOutlet::RecordHeaderAction => Some("client.record_header_action"),
                    UiOutlet::RecordAttributeAction => Some(RECORD_FIELD_NOTES_CAPABILITY),
                    UiOutlet::BlueprintPanel => Some("client.blueprint_panel"),
                    UiOutlet::BlueprintPublishCheck => Some("client.blueprint_publish_check"),
                    UiOutlet::AuditEventPanel => Some("client.audit_event_panel"),
                    UiOutlet::DataHealthCard => Some("client.data_health_card"),
                    UiOutlet::ActionDialog => Some("client.action_dialog"),
                    UiOutlet::ExportMapping => Some("client.export_mapping"),
                    UiOutlet::AttributeEditor => Some("client.attribute_editor"),
                    UiOutlet::RecordForm => Some(FORM_ASSIST_CAPABILITY),
                    // It only proposes a configuration the person managing
                    // the extension could type as JSON, so it needs no grant.
                    UiOutlet::ExtensionConfiguration => None,
                };
                if let Some(capability) = required
                    && !self
                        .permissions
                        .iter()
                        .chain(&self.optional_permissions)
                        .any(|item| item == capability)
                {
                    return Err(ManifestError::Invalid(format!(
                        "UI outlet requires capability '{capability}'"
                    )));
                }
            }
            match (&contribution.kind, &contribution.outlet) {
                (UiContributionKind::Route, None) | (UiContributionKind::Navigation, None) => {}
                (UiContributionKind::Embedded, Some(outlet))
                | (UiContributionKind::Action, Some(outlet))
                | (UiContributionKind::Panel, Some(outlet))
                | (UiContributionKind::Dialog, Some(outlet))
                | (UiContributionKind::Tab, Some(outlet))
                | (UiContributionKind::Cell, Some(outlet))
                | (UiContributionKind::Editor, Some(outlet))
                | (UiContributionKind::FormAssist, Some(outlet)) => {
                    // Extensions may each contribute one frame to a content
                    // outlet. A single extension cannot rely on duplicate
                    // ordering; actions, dialogs, tabs, cells and editors are
                    // distinct items, and native contributions share one
                    // Worker instead of each mounting a frame, so they may.
                    let repeatable = matches!(
                        contribution.kind,
                        UiContributionKind::Action
                            | UiContributionKind::Dialog
                            | UiContributionKind::Tab
                            | UiContributionKind::Cell
                            | UiContributionKind::Editor
                            | UiContributionKind::FormAssist
                    ) || rendering == Some(RenderingMode::Native);
                    if !repeatable && !outlets.insert(outlet) {
                        return Err(ManifestError::Invalid(
                            "only one contribution may target each UI outlet".into(),
                        ));
                    }
                    let valid_kind = matches!(
                        (&contribution.kind, outlet),
                        (UiContributionKind::Action, UiOutlet::ExplorerRowAction)
                            | (UiContributionKind::Cell, UiOutlet::ExplorerTableCell)
                            | (UiContributionKind::Action, UiOutlet::ExplorerAction)
                            | (UiContributionKind::Action, UiOutlet::ExplorerBulkAction)
                            | (UiContributionKind::Action, UiOutlet::RecordHeaderAction)
                            | (UiContributionKind::Panel, UiOutlet::BlueprintDetailPanel)
                            | (UiContributionKind::Panel, UiOutlet::BlueprintPanel)
                            | (UiContributionKind::Panel, UiOutlet::BlueprintPublishCheck)
                            | (UiContributionKind::Panel, UiOutlet::AuditEventPanel)
                            | (UiContributionKind::Panel, UiOutlet::DataHealthCard)
                            | (UiContributionKind::Embedded, UiOutlet::Navigation)
                            | (UiContributionKind::Tab, UiOutlet::RecordTab)
                            | (
                                UiContributionKind::Embedded,
                                UiOutlet::BlueprintAttributeConfiguration
                            )
                            | (UiContributionKind::Action, UiOutlet::RecordAction)
                            | (UiContributionKind::Action, UiOutlet::RecordAttributeAction)
                            | (UiContributionKind::Dialog, UiOutlet::ActionDialog)
                            | (UiContributionKind::Panel, UiOutlet::ExportMapping)
                            | (UiContributionKind::Editor, UiOutlet::AttributeEditor)
                            | (UiContributionKind::FormAssist, UiOutlet::RecordForm)
                            | (UiContributionKind::Panel, UiOutlet::ExtensionConfiguration)
                    );
                    if !valid_kind {
                        return Err(ManifestError::Invalid(
                            "this UI outlet requires its explicit contribution kind".into(),
                        ));
                    }
                }
                (UiContributionKind::Route, Some(_))
                | (UiContributionKind::Navigation, Some(_)) => {
                    return Err(ManifestError::Invalid(
                        "route and navigation UI contributions cannot declare an outlet".into(),
                    ));
                }
                (UiContributionKind::Embedded, None)
                | (UiContributionKind::Action, None)
                | (UiContributionKind::Panel, None)
                | (UiContributionKind::Dialog, None)
                | (UiContributionKind::Tab, None)
                | (UiContributionKind::Cell, None)
                | (UiContributionKind::Editor, None)
                | (UiContributionKind::FormAssist, None) => {
                    return Err(ManifestError::Invalid(
                        "embedded UI contributions require an outlet".into(),
                    ));
                }
            }
            if contribution.outlet == Some(UiOutlet::ExtensionConfiguration) {
                if self.configuration.is_none() {
                    return Err(ManifestError::Invalid(format!(
                        "configuration editor '{}' requires a configuration schema",
                        contribution.id
                    )));
                }
                // Native contributions may repeat an outlet; this one may not.
                if !outlets.insert(&UiOutlet::ExtensionConfiguration) {
                    return Err(ManifestError::Invalid(
                        "an extension may declare one configuration editor".into(),
                    ));
                }
                if contribution.version != 1 {
                    return Err(ManifestError::Invalid(format!(
                        "configuration editor '{}' must use version 1",
                        contribution.id
                    )));
                }
            }
            if contribution.outlet == Some(UiOutlet::ActionDialog) && contribution.version != 1 {
                return Err(ManifestError::Invalid(format!(
                    "action dialog contribution '{}' must use version 1",
                    contribution.id
                )));
            }
            if matches!(
                contribution.kind,
                UiContributionKind::Route
                    | UiContributionKind::Navigation
                    | UiContributionKind::Dialog
            ) && contribution
                .title
                .as_deref()
                .is_none_or(|title| title.trim().is_empty())
            {
                return Err(ManifestError::Invalid(
                    "route, navigation, and dialog UI contributions require a non-empty title"
                        .into(),
                ));
            }
        }
        for contribution in &self.ui {
            if let Some(ActionInvocation::Dialog(dialog)) = &contribution.invoke
                && !self.ui.iter().any(|target| {
                    target.id == *dialog && matches!(target.kind, UiContributionKind::Dialog)
                })
            {
                return Err(ManifestError::Invalid(format!(
                    "action '{}' must invoke a dialog UI contribution in the same extension",
                    contribution.id
                )));
            }
            if matches!(contribution.kind, UiContributionKind::Navigation)
                && !self.ui.iter().any(|target| {
                    target.id == contribution.route.as_deref().expect("validated route")
                        && matches!(target.kind, UiContributionKind::Route)
                })
            {
                return Err(ManifestError::Invalid(format!(
                    "navigation UI contribution '{}' must target a route UI contribution in the same extension",
                    contribution.id
                )));
            }
        }
        self.validate_record_field_notes()?;
        Ok(())
    }

    /// Validates a configuration value against the intentionally small v1 JSON
    /// Schema subset: object/properties/required/additionalProperties and the
    /// primitive `type` values. More schema vocabulary requires a new contract.
    pub fn validate_configuration(&self, value: &Value) -> Result<(), ManifestError> {
        let Some(configuration) = &self.configuration else {
            // An installation stores `{}` until someone configures it.
            return if value.is_null() || value.as_object().is_some_and(|object| object.is_empty()) {
                Ok(())
            } else {
                Err(ManifestError::Invalid(
                    "this extension does not declare configuration".into(),
                ))
            };
        };
        validate_schema(&configuration.schema, value)
    }
}

impl ExtensionAttributeType {
    pub(super) fn validate(&self) -> Result<(), ManifestError> {
        valid_id(&self.id, "attribute type id")?;
        Version::parse(&self.version).map_err(|_| {
            ManifestError::Invalid(format!(
                "attribute type '{}' version must be SemVer",
                self.id
            ))
        })?;
        if !matches!(
            ValueType::parse(&self.primitive),
            Some(
                ValueType::String
                    | ValueType::Number
                    | ValueType::Integer
                    | ValueType::Boolean
                    | ValueType::Date
                    | ValueType::Datetime
                    | ValueType::Time
                    | ValueType::Json
            )
        ) {
            return Err(ManifestError::Invalid(format!(
                "attribute type '{}' has unsupported primitive '{}'",
                self.id, self.primitive
            )));
        }
        for (label, schema) in [
            ("value_schema", self.value_schema.as_ref()),
            ("configuration_schema", self.configuration_schema.as_ref()),
        ] {
            if let Some(schema) = schema {
                attricat_validation::validate_json_schema_definition(schema).map_err(
                    |message| {
                        ManifestError::Invalid(format!(
                            "attribute type '{}'.{label} is not valid JSON Schema: {message}",
                            self.id
                        ))
                    },
                )?;
            }
        }
        Ok(())
    }
}

impl Artifact {
    pub(super) fn validate(&self) -> Result<(), ManifestError> {
        valid_id(&self.id, "artifact id")?;
        match (&self.kind, &self.ui_kit) {
            (ArtifactKind::ClientNative, None) => {
                return Err(ManifestError::Invalid(format!(
                    "client_native artifact '{}' requires a ui_kit range",
                    self.id
                )));
            }
            (ArtifactKind::ClientNative, Some(range)) => {
                if VersionReq::parse(range).is_err() {
                    return Err(ManifestError::Invalid(format!(
                        "artifact '{}' ui_kit must be a SemVer range",
                        self.id
                    )));
                }
                if negotiated_ui_kit(range).is_none() {
                    return Err(ManifestError::Invalid(format!(
                        "artifact '{}' ui_kit '{range}' matches no UI kit version this host supports ({})",
                        self.id,
                        SUPPORTED_UI_KIT_VERSIONS.join(", ")
                    )));
                }
            }
            (_, Some(_)) => {
                return Err(ManifestError::Invalid(format!(
                    "artifact '{}' may declare ui_kit only as a client_native artifact",
                    self.id
                )));
            }
            (_, None) => {}
        }
        if self.path.starts_with('/')
            || self
                .path
                .split('/')
                .any(|s| s.is_empty() || s == "." || s == "..")
        {
            return Err(ManifestError::Invalid(format!(
                "artifact '{}' has an unsafe path",
                self.id
            )));
        }
        Ok(())
    }
}

impl Manifest {
    /// How a contribution's code is drawn: from the kind of the artifact it
    /// names. `None` when it names no client artifact.
    pub fn rendering_mode(&self, contribution: &UiContribution) -> Option<RenderingMode> {
        let artifact = contribution.artifact.as_ref()?;
        match self
            .artifacts
            .iter()
            .find(|item| item.id == *artifact)?
            .kind
        {
            ArtifactKind::ClientFrame => Some(RenderingMode::Frame),
            ArtifactKind::ClientNative => Some(RenderingMode::Native),
            ArtifactKind::ServerWasm => None,
        }
    }

    /// The scope of the operation an action starts itself.
    pub fn invoked_operation_scope(
        &self,
        contribution: &UiContribution,
    ) -> Option<InteractiveScope> {
        let Some(ActionInvocation::Operation(invoked)) = &contribution.invoke else {
            return None;
        };
        let operations = &self.server.as_ref()?.operations;
        let operation = operations.iter().find(|item| item.id == invoked.id)?;
        Some(operation.interactive.as_ref()?.scope)
    }

    /// The release's native artifact, run in one Worker for all its native
    /// contributions.
    pub fn native_artifact(&self) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .find(|artifact| artifact.kind == ArtifactKind::ClientNative)
    }

    /// The UI kit version the host draws this release's native UI with.
    pub fn negotiated_ui_kit(&self) -> Option<Version> {
        negotiated_ui_kit(self.native_artifact()?.ui_kit.as_deref()?)
    }

    pub(super) fn declares(&self, capability: &str) -> bool {
        self.permissions
            .iter()
            .chain(&self.optional_permissions)
            .any(|item| item == capability)
    }

    /// Every host-permission rule, required and optional.
    pub fn host_permission(&self, id: &str) -> Option<&HostPermission> {
        self.host_permissions
            .iter()
            .chain(&self.optional_host_permissions)
            .find(|rule| rule.id == id)
    }
}

pub(super) fn unique<'a>(
    values: impl Iterator<Item = &'a String>,
    label: &str,
) -> Result<(), ManifestError> {
    let mut seen = HashSet::new();
    for value in values {
        if !seen.insert(value) {
            return Err(ManifestError::Invalid(format!(
                "duplicate {label} '{value}'"
            )));
        }
    }
    Ok(())
}
