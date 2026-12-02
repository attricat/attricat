//! Manifest validation: permissions, server exports, UI contributions, cells and editors.

use super::*;

impl Manifest {
    /// Validates only stable v1 contracts. Package retrieval and component
    /// execution deliberately stay outside this shared layer.
    /// Field notes come from a declared command, and badge actions exist only
    /// when the extension provides the notes that reach them.
    pub(super) fn validate_record_field_notes(&self) -> Result<(), ManifestError> {
        let badge_actions = self
            .ui
            .iter()
            .any(|item| item.outlet == Some(UiOutlet::RecordAttributeAction));
        let Some(notes) = &self.record_field_notes else {
            return if badge_actions {
                Err(ManifestError::Invalid(
                    "record_attribute_action contributions require record_field_notes".into(),
                ))
            } else {
                Ok(())
            };
        };
        if notes.version != RECORD_FIELD_NOTES_VERSION {
            return Err(ManifestError::Invalid(format!(
                "record_field_notes must use version {RECORD_FIELD_NOTES_VERSION}"
            )));
        }
        if !self
            .permissions
            .iter()
            .chain(&self.optional_permissions)
            .any(|item| item == RECORD_FIELD_NOTES_CAPABILITY)
        {
            return Err(ManifestError::Invalid(format!(
                "record_field_notes requires capability '{RECORD_FIELD_NOTES_CAPABILITY}'"
            )));
        }
        let declared = match &notes.source {
            FieldNotesSource::Command(command) => self
                .server
                .as_ref()
                .is_some_and(|server| server.commands.iter().any(|item| item.id == *command)),
            FieldNotesSource::Client(artifact) => self
                .artifacts
                .iter()
                .any(|item| item.id == *artifact && item.kind == ArtifactKind::ClientFrame),
        };
        if !declared {
            return Err(ManifestError::Invalid(
                "record_field_notes must use a declared command or client_frame artifact".into(),
            ));
        }
        Ok(())
    }

    /// A form assist is only its declaration and the blueprints it serves:
    /// no artifact, route, title or action settings, a declared server
    /// command, and `when` naming blueprints and nothing else.
    pub(super) fn validate_form_assist(
        &self,
        contribution: &UiContribution,
    ) -> Result<(), ManifestError> {
        let invalid = |reason: String| {
            ManifestError::Invalid(format!("form_assist '{}' {reason}", contribution.id))
        };
        if contribution.version == 0 {
            return Err(invalid("requires a positive version".into()));
        }
        if contribution.artifact.is_some()
            || contribution.route.is_some()
            || contribution.title.is_some()
            || contribution.invoke.is_some()
            || contribution.confirm.is_some()
            || contribution.icon.is_some()
            || !contribution.accepts.is_empty()
            || !contribution.translations.is_empty()
        {
            return Err(invalid(
                "cannot declare an artifact, route, title, translations, invoke, confirm, accepts or icon"
                    .into(),
            ));
        }
        let declaration = contribution
            .form_assist
            .as_ref()
            .ok_or_else(|| invalid("requires a form_assist declaration".into()))?;
        declaration.validate().map_err(invalid)?;
        // The blueprint's detail view decides where an assist runs; `when`
        // may only narrow it further by blueprint code.
        let blueprints = match &contribution.when {
            None => &Vec::new(),
            Some(ActionCondition {
                blueprints,
                min_records: None,
                max_records: None,
                requires_write: false,
                has_tags,
                missing_tags,
            }) if has_tags.is_empty() && missing_tags.is_empty() => blueprints,
            _ => {
                return Err(invalid("may only limit when.blueprints".into()));
            }
        };
        let mut seen = HashSet::new();
        if blueprints
            .iter()
            .any(|code| !attricat_validation::is_valid_code(code) || !seen.insert(code))
        {
            return Err(invalid(
                "when.blueprints has an invalid or repeated code".into(),
            ));
        }
        let declared = self.server.as_ref().is_some_and(|server| {
            server
                .commands
                .iter()
                .any(|command| command.id == declaration.command)
        });
        if !declared {
            return Err(invalid(format!(
                "must call a declared server command, not '{}'",
                declaration.command
            )));
        }
        Ok(())
    }

    /// A record tab: a short title the host renders in the tab bar, an
    /// optional host icon, and at most the blueprints it appears on.
    pub(super) fn validate_record_tab(
        &self,
        contribution: &UiContribution,
    ) -> Result<(), ManifestError> {
        let invalid =
            |reason: String| ManifestError::Invalid(format!("tab '{}' {reason}", contribution.id));
        if contribution.version != 1 {
            return Err(invalid("must use version 1".into()));
        }
        if self
            .ui
            .iter()
            .filter(|item| matches!(item.kind, UiContributionKind::Tab))
            .count()
            > MAX_RECORD_TABS_PER_EXTENSION
        {
            return Err(invalid(format!(
                "exceeds the limit of {MAX_RECORD_TABS_PER_EXTENSION} record tabs per extension"
            )));
        }
        let fits = |title: &str| {
            let title = title.trim();
            !title.is_empty() && title.chars().count() <= MAX_RECORD_TAB_TITLE_CHARS
        };
        if !contribution.title.as_deref().is_some_and(fits)
            || !contribution
                .translations
                .values()
                .all(|translation| fits(&translation.title))
        {
            return Err(invalid(format!(
                "requires titles of 1-{MAX_RECORD_TAB_TITLE_CHARS} characters"
            )));
        }
        if contribution.invoke.is_some()
            || contribution.confirm.is_some()
            || !contribution.accepts.is_empty()
        {
            return Err(invalid("cannot declare invoke, confirm or accepts".into()));
        }
        if let Some(when) = &contribution.when {
            // A tab belongs to one record the viewer already opened; only the
            // blueprint decides whether it appears.
            if when.min_records.is_some()
                || when.max_records.is_some()
                || when.requires_write
                || !when.has_tags.is_empty()
                || !when.missing_tags.is_empty()
            {
                return Err(invalid("may only limit when.blueprints".into()));
            }
            for code in &when.blueprints {
                valid_id(code, "when.blueprints entry")?;
            }
        }
        if let Some(icon) = &contribution.icon
            && !HOST_ICONS.contains(&icon.as_str())
        {
            return Err(invalid(format!("names unknown icon '{icon}'")));
        }
        Ok(())
    }

    /// A host-rendered action: one action outlet, a short title, and one
    /// invocation of a dialog or command this extension declares.
    pub(super) fn validate_action(
        &self,
        contribution: &UiContribution,
    ) -> Result<(), ManifestError> {
        let invalid = |reason: String| {
            ManifestError::Invalid(format!("action '{}' {reason}", contribution.id))
        };
        let declares = |capability: &str| {
            self.permissions
                .iter()
                .chain(&self.optional_permissions)
                .any(|item| item == capability)
        };
        if contribution.version != 1 {
            return Err(invalid("must use version 1".into()));
        }
        if contribution.artifact.is_some() || contribution.route.is_some() {
            return Err(invalid("cannot declare an artifact or route".into()));
        }
        if !contribution.outlet.as_ref().is_some_and(action_outlet) {
            return Err(invalid("requires an action outlet".into()));
        }
        let title = contribution
            .title
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();
        if title.is_empty() || title.chars().count() > MAX_ACTION_TITLE_CHARS {
            return Err(invalid(format!(
                "requires a title of 1-{MAX_ACTION_TITLE_CHARS} characters"
            )));
        }
        if let Some(when) = &contribution.when {
            if when
                .min_records
                .zip(when.max_records)
                .is_some_and(|(min, max)| min > max)
                || when
                    .max_records
                    .is_some_and(|max| max == 0 || max > MAX_INTERACTIVE_SELECTION)
            {
                return Err(invalid(format!(
                    "when.max_records must be 1-{MAX_INTERACTIVE_SELECTION} and not below min_records"
                )));
            }
            // A revision-wide toolbar action names no records whose write
            // access the host could check, so it would always be refused.
            if when.requires_write && contribution.outlet == Some(UiOutlet::ExplorerAction) {
                return Err(invalid(
                    "cannot require write access without records".into(),
                ));
            }
            for code in &when.blueprints {
                valid_id(code, "when.blueprints entry")?;
            }
            for tag in when.has_tags.iter().chain(&when.missing_tags) {
                if tag.trim().is_empty() || tag.len() > MAX_EXTENSION_IDENTIFIER_BYTES {
                    return Err(invalid("names an empty or overlong tag".into()));
                }
            }
        }
        if let Some(confirm) = &contribution.confirm {
            let message = confirm.message.trim();
            if message.is_empty() || message.chars().count() > MAX_ACTION_CONFIRMATION_CHARS {
                return Err(invalid(format!(
                    "requires a confirmation message of 1-{MAX_ACTION_CONFIRMATION_CHARS} characters"
                )));
            }
        }
        if let Some(icon) = &contribution.icon
            && !HOST_ICONS.contains(&icon.as_str())
        {
            return Err(invalid(format!("names unknown icon '{icon}'")));
        }
        if !contribution.accepts.is_empty() {
            if !matches!(contribution.invoke, Some(ActionInvocation::Operation(_))) {
                return Err(invalid(
                    "may accept a file only to start an operation".into(),
                ));
            }
            if !declares(CLIENT_FILES_UPLOAD_CAPABILITY) {
                return Err(invalid(format!(
                    "needs capability '{CLIENT_FILES_UPLOAD_CAPABILITY}' to accept a file"
                )));
            }
            if !declares("artifacts.read") {
                return Err(invalid(
                    "needs capability 'artifacts.read' to read the file it accepts".into(),
                ));
            }
            if contribution.accepts.len() > MAX_ACTION_ACCEPTED_MEDIA_TYPES
                || !contribution
                    .accepts
                    .iter()
                    .all(|item| valid_media_type(item))
            {
                return Err(invalid(format!(
                    "accepts must list 1-{MAX_ACTION_ACCEPTED_MEDIA_TYPES} lowercase media types"
                )));
            }
        }
        match &contribution.invoke {
            None => Err(invalid("must declare what it invokes".into())),
            Some(ActionInvocation::Operation(operation)) => {
                if !declares("client.operations.start") {
                    return Err(invalid(
                        "needs capability 'client.operations.start' to start an operation".into(),
                    ));
                }
                let declared = self.server.as_ref().and_then(|server| {
                    server
                        .operations
                        .iter()
                        .find(|item| item.id == operation.id && item.interactive.is_some())
                });
                let Some(declared) = declared else {
                    return Err(invalid(format!(
                        "invokes undeclared interactive operation '{}'",
                        operation.id
                    )));
                };
                // A revision-wide toolbar action names no records to run on,
                // and every other action surface names some.
                let scope = declared.interactive.as_ref().map(|item| item.scope);
                let toolbar = contribution.outlet == Some(UiOutlet::ExplorerAction);
                if toolbar != (scope == Some(InteractiveScope::Blueprint)) {
                    return Err(invalid(if toolbar {
                        "cannot start a selection operation without records".into()
                    } else {
                        "cannot start a blueprint operation for records".into()
                    }));
                }
                validate_schema(&declared.request_schema, &operation.input)
                    .map_err(|error| invalid(format!("has invalid operation input: {error}")))
            }
            Some(ActionInvocation::Dialog(_)) if !declares("client.action_dialog") => Err(invalid(
                "needs capability 'client.action_dialog' to open a dialog".into(),
            )),
            Some(ActionInvocation::Command(command)) => {
                if !declares("client.commands") {
                    return Err(invalid(
                        "needs capability 'client.commands' to call a command".into(),
                    ));
                }
                let declared = self
                    .server
                    .as_ref()
                    .is_some_and(|server| server.commands.iter().any(|item| item.id == *command));
                if declared {
                    Ok(())
                } else {
                    Err(invalid(format!("invokes undeclared command '{command}'")))
                }
            }
            Some(ActionInvocation::Dialog(_)) => Ok(()),
        }
    }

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
                };
                if required.is_some_and(|capability| {
                    !self
                        .permissions
                        .iter()
                        .chain(&self.optional_permissions)
                        .any(|item| item == capability)
                }) {
                    return Err(ManifestError::Invalid(format!(
                        "UI outlet requires capability '{}'",
                        required.unwrap()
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

    pub(super) fn validate_webhooks(&self, server: &Server) -> Result<(), ManifestError> {
        if server.webhooks.is_empty() {
            return Ok(());
        }
        unique(server.webhooks.iter().map(|webhook| &webhook.id), "webhook")?;
        if server.webhooks.len() > MAX_WEBHOOKS {
            return Err(ManifestError::Invalid(format!(
                "at most {MAX_WEBHOOKS} webhooks may be declared"
            )));
        }
        if !self.declares(WEBHOOKS_RECEIVE_CAPABILITY) {
            return Err(ManifestError::Invalid(format!(
                "webhooks require {WEBHOOKS_RECEIVE_CAPABILITY}"
            )));
        }
        for webhook in &server.webhooks {
            valid_id(&webhook.id, "webhook id")?;
            if webhook.title.trim().is_empty() || webhook.title.len() > MAX_TITLE_BYTES {
                return Err(ManifestError::Invalid(format!(
                    "webhook '{}' needs a title of at most {MAX_TITLE_BYTES} bytes",
                    webhook.id
                )));
            }
            if webhook.max_body_bytes == 0 || webhook.max_body_bytes > MAX_WEBHOOK_BODY_BYTES {
                return Err(ManifestError::Invalid(format!(
                    "webhook '{}' max_body_bytes must be between 1 and {MAX_WEBHOOK_BODY_BYTES}",
                    webhook.id
                )));
            }
        }
        Ok(())
    }

    pub(super) fn validate_secret_declarations(
        &self,
        server: &Server,
    ) -> Result<(), ManifestError> {
        if server.secrets.is_empty() {
            return Ok(());
        }
        unique(server.secrets.iter().map(|secret| &secret.name), "secret")?;
        if server.secrets.len() > MAX_SECRET_DECLARATIONS {
            return Err(ManifestError::Invalid(format!(
                "at most {MAX_SECRET_DECLARATIONS} secrets may be declared"
            )));
        }
        if !self.declares(SECRETS_READ_CAPABILITY) {
            return Err(ManifestError::Invalid(format!(
                "secrets require {SECRETS_READ_CAPABILITY}"
            )));
        }
        for secret in &server.secrets {
            valid_id(&secret.name, "secret name")?;
            if secret.name.len() > MAX_SECRET_NAME_BYTES {
                return Err(ManifestError::Invalid(format!(
                    "secret name '{}' is longer than {MAX_SECRET_NAME_BYTES} bytes",
                    secret.name
                )));
            }
            if secret.title.trim().is_empty() || secret.title.len() > MAX_TITLE_BYTES {
                return Err(ManifestError::Invalid(format!(
                    "secret '{}' needs a title of at most {MAX_TITLE_BYTES} bytes",
                    secret.name
                )));
            }
            if secret.description.as_ref().is_some_and(|text| {
                text.trim().is_empty() || text.len() > MAX_SECRET_DESCRIPTION_BYTES
            }) {
                return Err(ManifestError::Invalid(format!(
                    "secret '{}' description must be non-empty and at most {MAX_SECRET_DESCRIPTION_BYTES} bytes",
                    secret.name
                )));
            }
        }
        Ok(())
    }

    pub(super) fn validate_connections_and_exports(
        &self,
        server: &Server,
    ) -> Result<(), ManifestError> {
        unique(
            server.connections.iter().map(|kind| &kind.id),
            "connection kind",
        )?;
        if !server.connections.is_empty() && !self.declares("connections.use") {
            return Err(ManifestError::Invalid(
                "connection kinds require connections.use".into(),
            ));
        }
        for kind in &server.connections {
            valid_id(&kind.id, "connection kind id")?;
            let grant_types = kind.grant_types.iter().collect::<HashSet<_>>();
            if kind.title.trim().is_empty()
                || kind.title.len() > MAX_TITLE_BYTES
                || kind.grant_types.is_empty()
                || grant_types.len() != kind.grant_types.len()
            {
                return Err(ManifestError::Invalid(format!(
                    "connection kind '{}' needs a title and unique grant types",
                    kind.id
                )));
            }
            if !self
                .host_permission(&kind.host_permission)
                .is_some_and(|rule| rule.methods.iter().any(|method| method == "POST"))
            {
                return Err(ManifestError::Invalid(format!(
                    "connection kind '{}' must name a host permission that allows POST",
                    kind.id
                )));
            }
            if kind.api_host_permissions.is_empty()
                || kind
                    .api_host_permissions
                    .iter()
                    .any(|rule| self.host_permission(rule).is_none())
            {
                return Err(ManifestError::Invalid(format!(
                    "connection kind '{}' must name the declared host permissions its token may be sent to",
                    kind.id
                )));
            }
            if let Some(header) = &kind.token_header {
                let name = header.name.to_ascii_lowercase();
                if name.is_empty()
                    || name.len() > 128
                    || !name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    || matches!(
                        name.as_str(),
                        "host" | "content-length" | "connection" | "transfer-encoding"
                    )
                    || header.prefix.len() > 64
                {
                    return Err(ManifestError::Invalid(format!(
                        "connection kind '{}' has an invalid token header",
                        kind.id
                    )));
                }
            }
            if kind
                .parameters_schema
                .as_ref()
                .is_some_and(|schema| !schema.is_object())
            {
                return Err(ManifestError::Invalid(format!(
                    "connection kind '{}' parameters_schema must be an object JSON Schema",
                    kind.id
                )));
            }
        }
        unique(
            server.exports.iter().map(|export| &export.id),
            "export destination",
        )?;
        if !server.exports.is_empty() && !self.declares("exports.mappings") {
            return Err(ManifestError::Invalid(
                "export destinations require exports.mappings".into(),
            ));
        }
        for export in &server.exports {
            valid_id(&export.id, "export destination id")?;
            if export.title.trim().is_empty() || export.title.len() > MAX_TITLE_BYTES {
                return Err(ManifestError::Invalid(format!(
                    "export destination '{}' needs a title",
                    export.id
                )));
            }
            if export
                .connection
                .as_ref()
                .is_some_and(|kind| !server.connections.iter().any(|item| &item.id == kind))
            {
                return Err(ManifestError::Invalid(format!(
                    "export destination '{}' names an undeclared connection kind",
                    export.id
                )));
            }
            if export
                .preview_command
                .as_ref()
                .is_some_and(|command| !server.commands.iter().any(|item| &item.id == command))
            {
                return Err(ManifestError::Invalid(format!(
                    "export destination '{}' names an undeclared preview command",
                    export.id
                )));
            }
            for operation in [&export.resync_operation, &export.reconcile_operation]
                .into_iter()
                .flatten()
            {
                if !server.operations.iter().any(|item| &item.id == operation) {
                    return Err(ManifestError::Invalid(format!(
                        "export destination '{}' names an undeclared operation '{operation}'",
                        export.id
                    )));
                }
            }
        }
        Ok(())
    }
}

impl HostPermission {
    /// Matches a concrete outbound HTTPS request against this immutable rule.
    /// Redirects are never followed, so the URL checked here is the only
    /// network destination.
    pub fn allows_request(&self, url: &Url, method: &str) -> bool {
        if url.scheme() != "https"
            || url.username() != ""
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !self.methods.iter().any(|allowed| allowed == method)
        {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        // Do not allow a server which decodes path escapes differently to turn
        // an allowlisted prefix into a traversal outside it.
        let path = url.path().to_ascii_lowercase();
        if path.contains("%2e") || path.contains("%2f") || path.contains("%5c") {
            return false;
        }
        self.matches.iter().any(|pattern| {
            let Ok(pattern_url) = Url::parse(pattern) else {
                return false;
            };
            let Some(pattern_host) = pattern_url.host_str() else {
                return false;
            };
            let wildcard = pattern_host.strip_prefix("*.");
            let host_matches = wildcard.map_or_else(
                || host.eq_ignore_ascii_case(pattern_host),
                |suffix| {
                    host.len() > suffix.len()
                        && host.ends_with(suffix)
                        && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
                },
            );
            host_matches
                && url.port_or_known_default() == pattern_url.port_or_known_default()
                && url
                    .path()
                    .starts_with(pattern_url.path().trim_end_matches('*'))
        })
    }

    pub(super) fn validate(&self) -> Result<(), ManifestError> {
        valid_id(&self.id, "host permission id")?;
        if self.matches.is_empty()
            || self.methods.is_empty()
            || self.max_request_bytes == 0
            || self.max_response_bytes == 0
            || self.timeout_ms == 0
            || self.max_request_bytes > MAX_HOST_REQUEST_BYTES
            || self.max_response_bytes > MAX_NETWORK_RESPONSE_BYTES
            || self.timeout_ms > MAX_HOST_TIMEOUT_MILLIS
            || self.max_transfer_bytes > MAX_HOST_TRANSFER_BYTES
        {
            return Err(ManifestError::Invalid(format!(
                "host permission '{}' has empty or unbounded rules",
                self.id
            )));
        }
        for pattern in &self.matches {
            validate_url_pattern(pattern)?;
        }
        for method in &self.methods {
            if !matches!(
                method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE"
            ) {
                return Err(ManifestError::Invalid(format!(
                    "host permission '{}' has unsupported method '{method}'",
                    self.id
                )));
            }
        }
        if let Some(rate_limit) = &self.rate_limit {
            rate_limit.validate(&self.id)?;
        }
        if self.response_headers.len() > MAX_RESPONSE_HEADERS {
            return Err(ManifestError::Invalid(format!(
                "host permission '{}' lists more than {MAX_RESPONSE_HEADERS} response headers",
                self.id
            )));
        }
        let mut headers = HashSet::new();
        for header in &self.response_headers {
            let valid = !header.is_empty()
                && header.len() <= 128
                && header
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
            if !valid
                || FORBIDDEN_RESPONSE_HEADERS.contains(&header.as_str())
                || !headers.insert(header)
            {
                return Err(ManifestError::Invalid(format!(
                    "host permission '{}' has an invalid, duplicate or forbidden response header '{header}'",
                    self.id
                )));
            }
        }
        Ok(())
    }

    /// Whether `url` matches this rule apart from its query string, for
    /// rules that allow query strings.
    pub fn allows_request_with_query(&self, url: &Url, method: &str) -> bool {
        if url.query().is_none() {
            return self.allows_request(url, method);
        }
        if !self.allow_query {
            return false;
        }
        let mut bare = url.clone();
        bare.set_query(None);
        self.allows_request(&bare, method)
    }
}

impl EventContractExport {
    pub(super) fn validate(&self, extension_id: &str) -> Result<(), ManifestError> {
        valid_id(&self.id, "event contract id")?;
        Version::parse(&self.version).map_err(|_| {
            ManifestError::Invalid(format!(
                "event contract '{}' version must be SemVer",
                self.id
            ))
        })?;
        if !self
            .event_type
            .starts_with(&format!("plugin.{extension_id}."))
            || !self
                .event_type
                .rsplit_once(".v")
                .is_some_and(|(_, version)| version.parse::<u32>().is_ok_and(|version| version > 0))
            || !self.schema.is_object()
            || self.max_payload_bytes == 0
            || self.max_payload_bytes > MAX_HOST_REQUEST_BYTES
        {
            return Err(ManifestError::Invalid(format!(
                "event contract '{}' requires an owned versioned type, object schema, and 1-{MAX_HOST_REQUEST_BYTES} byte payload limit",
                self.id
            )));
        }
        Ok(())
    }
}

impl EventContractConsume {
    pub(super) fn validate(&self, extension_id: &str) -> Result<(), ManifestError> {
        valid_id(&self.provider, "event contract provider")?;
        valid_id(&self.contract, "event contract id")?;
        if self.provider == extension_id {
            return Err(ManifestError::Invalid(
                "an extension cannot consume its own event contract".into(),
            ));
        }
        VersionReq::parse(&self.version).map_err(|_| {
            ManifestError::Invalid(format!(
                "event contract '{}:{}' has an invalid SemVer range",
                self.provider, self.contract
            ))
        })?;
        Ok(())
    }
}

impl EventHandler {
    pub(super) fn validate(&self, permissions: &[String]) -> Result<(), ManifestError> {
        valid_id(&self.id, "event handler id")?;
        if self.handler != "handle-event" {
            return Err(ManifestError::Invalid(format!(
                "event handler '{}' must use the v1 handle-event export",
                self.id
            )));
        }
        if !permissions
            .iter()
            .any(|permission| permission == "events.subscribe")
        {
            return Err(ManifestError::Invalid(format!(
                "event handler '{}' requires events.subscribe",
                self.id
            )));
        }
        if self.event_types.is_empty()
            || self.event_types.iter().any(|event_type| {
                event_type.is_empty()
                    || event_type.len() > MAX_EXTENSION_IDENTIFIER_BYTES
                    || !event_type.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
                    })
                    || !event_type.rsplit_once(".v").is_some_and(|(_, version)| {
                        version.parse::<u32>().is_ok_and(|version| version > 0)
                    })
            })
        {
            return Err(ManifestError::Invalid(format!(
                "event handler '{}' must declare versioned event types",
                self.id
            )));
        }
        if self
            .debounce_ms
            .is_some_and(|debounce| debounce == 0 || debounce > MAX_DEBOUNCE_MS)
            || self.max_wait_ms.is_some_and(|wait| {
                self.debounce_ms.is_none_or(|debounce| wait < debounce)
                    || wait > MAX_DEBOUNCE_WAIT_MS
            })
        {
            return Err(ManifestError::Invalid(format!(
                "event handler '{}' needs a debounce of 1 ms to 1 hour and a longest wait of the debounce to 24 hours",
                self.id
            )));
        }
        Ok(())
    }
}

impl ServerCommand {
    pub(super) fn validate(&self, permissions: &[String]) -> Result<(), ManifestError> {
        valid_id(&self.id, "server command id")?;
        valid_id(&self.handler, "server command handler")?;
        if !permissions
            .iter()
            .any(|permission| permission == "client.commands")
        {
            return Err(ManifestError::Invalid(format!(
                "server command '{}' requires client.commands",
                self.id
            )));
        }
        if !self.request_schema.is_object()
            || !self.response_schema.is_object()
            || self.max_request_bytes == 0
            || self.max_request_bytes > MAX_HOST_REQUEST_BYTES
            || self.max_response_bytes == 0
            || self.max_response_bytes > MAX_HOST_RESPONSE_BYTES
        {
            return Err(ManifestError::Invalid(format!(
                "server command '{}' requires bounded object request and response schemas",
                self.id
            )));
        }
        Ok(())
    }
}

impl ServerOperation {
    pub(super) fn validate(&self) -> Result<(), ManifestError> {
        valid_id(&self.id, "server operation id")?;
        valid_id(&self.handler, "server operation handler")?;
        if !self.request_schema.is_object()
            || self.max_request_bytes == 0
            || self.max_request_bytes > MAX_HOST_REQUEST_BYTES
            || self.max_checkpoint_bytes == 0
            || self.max_checkpoint_bytes > MAX_HOST_REQUEST_BYTES
        {
            return Err(ManifestError::Invalid(format!(
                "server operation '{}' requires bounded object request and checkpoint schemas",
                self.id
            )));
        }
        if let Some(interactive) = &self.interactive
            && (interactive.version != 1
                || match interactive.scope {
                    InteractiveScope::Selection => {
                        interactive.max_selection == 0
                            || interactive.max_selection > MAX_INTERACTIVE_SELECTION
                    }
                    InteractiveScope::Blueprint => interactive.max_selection != 0,
                })
        {
            return Err(ManifestError::Invalid(format!(
                "interactive operation '{}' requires version 1 and max_selection 1-{MAX_INTERACTIVE_SELECTION}, or scope 'blueprint' without max_selection",
                self.id
            )));
        }
        Ok(())
    }
}

/// A table column names a cell by its ID alone, so the ID must identify one
/// extension: `<extension-id>.<name>`. A name without dots leaves one possible
/// owner, since `acme` could otherwise declare what `acme.foo` means by
/// `acme.foo.bar`. `attricat.` belongs to the built-in renderers.
pub(super) fn validate_cell_namespace(
    extension_id: &str,
    cell_id: &str,
) -> Result<(), ManifestError> {
    let name = cell_id
        .strip_prefix(extension_id)
        .and_then(|rest| rest.strip_prefix('.'));
    if !name.is_some_and(|name| !name.is_empty() && !name.contains('.'))
        || cell_id.starts_with(BUILT_IN_CELL_PREFIX)
    {
        return Err(ManifestError::Invalid(format!(
            "cell '{cell_id}' must be named '{extension_id}.<name>', with no dots in <name> and outside '{BUILT_IN_CELL_PREFIX}'"
        )));
    }
    Ok(())
}

/// A language code such as `pl` or `pt-BR`.
pub(super) fn valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let language = parts.next().unwrap_or_default();
    let region = parts.next();
    parts.next().is_none()
        && (2..=3).contains(&language.len())
        && language.bytes().all(|byte| byte.is_ascii_lowercase())
        && region.is_none_or(|region| {
            region.len() == 2 && region.bytes().all(|byte| byte.is_ascii_uppercase())
        })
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

/// A cell is only its declaration: the host draws it, so it has no artifact,
/// title or action settings.
pub(super) fn validate_cell(contribution: &UiContribution) -> Result<(), ManifestError> {
    let invalid =
        |reason: String| ManifestError::Invalid(format!("cell '{}' {reason}", contribution.id));
    if contribution.version == 0 {
        return Err(invalid("requires a positive version".into()));
    }
    if contribution.artifact.is_some()
        || contribution.route.is_some()
        || contribution.title.is_some()
        || contribution.invoke.is_some()
        || contribution.when.is_some()
        || contribution.confirm.is_some()
        || contribution.icon.is_some()
    {
        return Err(invalid(
            "cannot declare an artifact, route, title, invoke, when, confirm or icon".into(),
        ));
    }
    contribution
        .cell
        .as_ref()
        .ok_or_else(|| invalid("requires a cell declaration".into()))?
        .validate()
        .map_err(invalid)
}

/// An editor is native UI with only its declaration: the host owns its label,
/// so it has no route or action settings.
pub(super) fn validate_editor(contribution: &UiContribution) -> Result<(), ManifestError> {
    let invalid =
        |reason: String| ManifestError::Invalid(format!("editor '{}' {reason}", contribution.id));
    if contribution.route.is_some()
        || contribution.invoke.is_some()
        || contribution.when.is_some()
        || contribution.confirm.is_some()
        || contribution.icon.is_some()
    {
        return Err(invalid(
            "cannot declare a route, invoke, when, confirm or icon".into(),
        ));
    }
    contribution
        .editor
        .as_ref()
        .ok_or_else(|| invalid("requires an editor declaration".into()))?
        .validate()
        .map_err(invalid)
}

pub(super) fn validate_url_pattern(pattern: &str) -> Result<(), ManifestError> {
    if pattern.contains(['?', '#', '@']) || !pattern.ends_with("/*") {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' must be a query-free path prefix ending in /*"
        )));
    }
    let (scheme, rest) = pattern.split_once("://").ok_or_else(|| {
        ManifestError::Invalid(format!("URL pattern '{pattern}' needs an exact scheme"))
    })?;
    if scheme != "https" || rest.contains("//") {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an unsafe scheme or path"
        )));
    }
    let (authority, path) = rest.split_once('/').ok_or_else(|| {
        ManifestError::Invalid(format!("URL pattern '{pattern}' needs a path prefix"))
    })?;
    if authority.is_empty() || path != "*" && !path.ends_with("/*") {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid path"
        )));
    }
    let host = authority
        .strip_prefix("*.")
        .unwrap_or(authority)
        .split(':')
        .next()
        .unwrap_or("");
    if host.is_empty()
        || host == "*"
        || authority.matches(':').count() > 1
        || host.eq_ignore_ascii_case("localhost")
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid host or port"
        )));
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && !is_public_destination(ip)
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' targets an unsafe destination"
        )));
    }
    if !host.split('.').all(|part| {
        !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    }) {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid host"
        )));
    }
    if let Some((_, port)) = authority.rsplit_once(':')
        && port.parse::<u16>().ok().filter(|p| *p > 0).is_none()
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid port"
        )));
    }
    Ok(())
}
