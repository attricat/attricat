//! UI contributions: actions, tabs, field notes and form assists.

use super::*;

impl Manifest {
    /// Validates only stable v1 contracts. Package retrieval and component
    /// execution deliberately stay outside this shared layer.
    /// Field notes come from a declared command, and badge actions exist only
    /// when the extension provides the notes that reach them.
    pub(in super::super) fn validate_record_field_notes(&self) -> Result<(), ManifestError> {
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
    pub(in super::super) fn validate_form_assist(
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
    pub(in super::super) fn validate_record_tab(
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

    /// Whether the extension may take the files a contribution accepts.
    fn validate_accepted_files(&self, contribution: &UiContribution) -> Result<(), String> {
        for (capability, purpose) in [
            (CLIENT_FILES_UPLOAD_CAPABILITY, "to accept a file"),
            ("artifacts.read", "to read the file it accepts"),
        ] {
            if !self
                .permissions
                .iter()
                .chain(&self.optional_permissions)
                .any(|item| item == capability)
            {
                return Err(format!("needs capability '{capability}' {purpose}"));
            }
        }
        if contribution.accepts.len() > MAX_ACTION_ACCEPTED_MEDIA_TYPES
            || !contribution
                .accepts
                .iter()
                .all(|item| valid_media_type(item))
        {
            return Err(format!(
                "accepts must list 1-{MAX_ACTION_ACCEPTED_MEDIA_TYPES} lowercase media types"
            ));
        }
        Ok(())
    }

    /// Settings that belong to some contributions only: `placement` to the
    /// Explorer's toolbar and bulk actions, `accepts` to actions and dialogs.
    pub(in super::super) fn validate_contribution_settings(
        &self,
        contribution: &UiContribution,
    ) -> Result<(), ManifestError> {
        let invalid = |reason: String| {
            ManifestError::Invalid(format!("contribution '{}' {reason}", contribution.id))
        };
        if contribution.placement.is_some()
            && !matches!(
                contribution.outlet,
                Some(UiOutlet::ExplorerAction | UiOutlet::ExplorerBulkAction)
            )
        {
            return Err(invalid(
                "can set placement only as an Explorer toolbar or bulk action".into(),
            ));
        }
        if !contribution.accepts.is_empty() && contribution.outlet == Some(UiOutlet::ActionDialog) {
            self.validate_accepted_files(contribution)
                .map_err(invalid)?;
        }
        Ok(())
    }

    /// A host-rendered action: one action outlet, a short title, and one
    /// invocation of a dialog or command this extension declares.
    pub(in super::super) fn validate_action(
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
            self.validate_accepted_files(contribution)
                .map_err(invalid)?;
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
                // and every other action surface names some. A search run takes
                // the Explorer's search, or its selected records.
                let scope = declared.interactive.as_ref().map(|item| item.scope);
                let toolbar = contribution.outlet == Some(UiOutlet::ExplorerAction);
                if scope == Some(InteractiveScope::Search) {
                    if !matches!(
                        contribution.outlet,
                        Some(UiOutlet::ExplorerAction | UiOutlet::ExplorerBulkAction)
                    ) {
                        return Err(invalid(
                            "can start a search operation only from the Explorer's actions".into(),
                        ));
                    }
                } else if toolbar != (scope == Some(InteractiveScope::Blueprint)) {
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
}

/// A table column names a cell by its ID alone, so the ID must identify one
/// extension: `<extension-id>.<name>`. A name without dots leaves one possible
/// owner, since `acme` could otherwise declare what `acme.foo` means by
/// `acme.foo.bar`. `attricat.` belongs to the built-in renderers.
pub(in super::super) fn validate_cell_namespace(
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
pub(in super::super) fn valid_language_tag(tag: &str) -> bool {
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

/// A cell is only its declaration: the host draws it, so it has no artifact,
/// title or action settings.
pub(in super::super) fn validate_cell(contribution: &UiContribution) -> Result<(), ManifestError> {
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
pub(in super::super) fn validate_editor(
    contribution: &UiContribution,
) -> Result<(), ManifestError> {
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
