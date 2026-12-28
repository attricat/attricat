//! Server components: events, commands, operations, webhooks, secrets and exports.

use super::*;

impl Manifest {
    pub(in super::super) fn validate_webhooks(&self, server: &Server) -> Result<(), ManifestError> {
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

    pub(in super::super) fn validate_secret_declarations(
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

    pub(in super::super) fn validate_connections_and_exports(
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

impl EventContractExport {
    pub(in super::super) fn validate(&self, extension_id: &str) -> Result<(), ManifestError> {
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
    pub(in super::super) fn validate(&self, extension_id: &str) -> Result<(), ManifestError> {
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
    pub(in super::super) fn validate(&self, permissions: &[String]) -> Result<(), ManifestError> {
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
    pub(in super::super) fn validate(&self, permissions: &[String]) -> Result<(), ManifestError> {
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
    pub(in super::super) fn validate(&self) -> Result<(), ManifestError> {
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
                    InteractiveScope::Blueprint | InteractiveScope::Search => {
                        interactive.max_selection != 0
                    }
                })
        {
            return Err(ManifestError::Invalid(format!(
                "interactive operation '{}' requires version 1 and max_selection 1-{MAX_INTERACTIVE_SELECTION}, or scope 'blueprint' or 'search' without max_selection",
                self.id
            )));
        }
        Ok(())
    }
}
