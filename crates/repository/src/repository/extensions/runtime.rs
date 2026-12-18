//! What the extension runtime reads: enabled handlers, providers, event types, installations and export destinations.

use super::*;

impl AttricatRepository {
    /// Lists enabled handler candidates. A candidate is intentionally not an
    /// authorization decision: callers must use
    /// `runtime_extension_installation` directly before invocation.
    pub async fn enabled_extension_handlers(
        &self,
        event: &crate::domain_events::DomainEvent,
    ) -> Result<Vec<ExtensionRuntimeInstallation>, RepositoryError> {
        let event_type = &event.event_type;
        let mut enabled = Vec::new();
        for row in self.runtime_installation_rows(None).await? {
            if !extension_policy::allows(&row.extension_id, row.installed_release_id) {
                continue;
            }
            if let Some(installation) = self.listed_runtime_installation(row).await? {
                let subscribed =
                    installation.manifest.server.as_ref().is_some_and(|server| {
                        server.event_handlers.iter().any(|handler| {
                            handler
                                .event_types
                                .iter()
                                .any(|registered| registered == event_type)
                        })
                    }) && event_contract_subscription_allowed(&installation.manifest, event)
                        && addressed_to(&installation.extension_id, event);
                if subscribed {
                    enabled.push(installation);
                }
            }
        }
        Ok(enabled)
    }

    /// Enabled, authorized installations whose release provides record field
    /// notes, in extension ID order.
    pub async fn enabled_field_note_providers(
        &self,
    ) -> Result<Vec<ExtensionRuntimeInstallation>, RepositoryError> {
        let mut providers = Vec::new();
        for row in self.runtime_installation_rows(None).await? {
            if !extension_policy::allows(&row.extension_id, row.installed_release_id) {
                continue;
            }
            if let Some(installation) = self.listed_runtime_installation(row).await?
                && installation.manifest.record_field_notes.is_some()
                && installation
                    .capability_grants
                    .contains(RECORD_FIELD_NOTES_CAPABILITY)
            {
                providers.push(installation);
            }
        }
        Ok(providers)
    }

    /// Enabled installations granted [`FORM_ASSIST_CAPABILITY`] whose
    /// manifests declare form assists, in extension ID order.
    pub async fn enabled_form_assist_providers(
        &self,
    ) -> Result<Vec<ExtensionRuntimeInstallation>, RepositoryError> {
        let mut providers = Vec::new();
        for row in self.runtime_installation_rows(None).await? {
            if !extension_policy::allows(&row.extension_id, row.installed_release_id) {
                continue;
            }
            if let Some(installation) = self.listed_runtime_installation(row).await?
                && installation
                    .manifest
                    .ui
                    .iter()
                    .any(|contribution| contribution.form_assist.is_some())
                && installation
                    .capability_grants
                    .contains(FORM_ASSIST_CAPABILITY)
            {
                providers.push(installation);
            }
        }
        Ok(providers)
    }

    /// Returns exact event versions that an enabled, authorized server handler
    /// can receive. Plugin types are derived from the consumer's declared
    /// contracts and the currently enabled provider release, rather than a
    /// static core-event catalogue.
    pub async fn enabled_extension_event_types(&self) -> Result<Vec<String>, RepositoryError> {
        let mut installations = HashMap::new();
        for row in self.runtime_installation_rows(None).await? {
            if !extension_policy::allows(&row.extension_id, row.installed_release_id) {
                continue;
            }
            if let Some(installation) = self.listed_runtime_installation(row).await? {
                installations.insert(installation.extension_id.clone(), installation);
            }
        }

        let mut event_types = BTreeSet::new();
        for installation in installations.values() {
            let Some(server) = &installation.manifest.server else {
                continue;
            };
            for handler in &server.event_handlers {
                for event_type in &handler.event_types {
                    if !event_type.starts_with("plugin.") {
                        event_types.insert(event_type.clone());
                    }
                }
            }
            for consumed in &installation.manifest.event_contracts.consumes {
                let Some(provider) = installations.get(&consumed.provider) else {
                    continue;
                };
                let Ok(range) = VersionReq::parse(&consumed.version) else {
                    continue;
                };
                for exported in &provider.manifest.event_contracts.exports {
                    if exported.id != consumed.contract
                        || !Version::parse(&exported.version)
                            .is_ok_and(|version| range.matches(&version))
                    {
                        continue;
                    }
                    if server.event_handlers.iter().any(|handler| {
                        handler
                            .event_types
                            .iter()
                            .any(|event_type| event_type == &exported.event_type)
                    }) {
                        event_types.insert(exported.event_type.clone());
                    }
                }
            }
        }
        Ok(event_types.into_iter().collect())
    }

    /// Re-fetches authorization data from the current installation immediately
    /// before a component runs. The expected release ID prevents a queued
    /// delivery from invoking a replacement release after an upgrade, disable,
    /// grant revocation, or configuration change.
    ///
    /// One statement reads the installation, configuration and grants from a
    /// single snapshot, so an upgrade, disable, configuration change or
    /// revocation can never produce a mixed result; no row lock or explicit
    /// transaction is needed for that. Every call reads committed state, so a
    /// committed revocation applies to the next host call.
    pub async fn runtime_extension_installation(
        &self,
        extension_id: &str,
        expected_release_id: Uuid,
    ) -> Result<Option<ExtensionRuntimeInstallation>, RepositoryError> {
        if !extension_policy::allows(extension_id, expected_release_id) {
            return Ok(None);
        }
        let rows = self
            .runtime_installation_rows(Some((extension_id, expected_release_id)))
            .await?;
        match rows.into_iter().next() {
            Some(row) => self.runtime_installation(row).await,
            None => Ok(None),
        }
    }

    /// Enabled installations with their configuration and grants, optionally
    /// only one exact release.
    pub(super) async fn runtime_installation_rows(
        &self,
        only: Option<(&str, Uuid)>,
    ) -> Result<Vec<RuntimeInstallationRow>, RepositoryError> {
        Ok(sqlx::query_as::<_, RuntimeInstallationRow>(
            concat!("SELECT i.extension_id, i.installed_release_id, i.configuration, ARRAY(SELECT g.grant_kind FROM extension_grants g WHERE g.installation_id = i.id ORDER BY g.grant_kind, g.grant_id) AS grant_kinds, ARRAY(SELECT g.grant_id FROM extension_grants g WHERE g.installation_id = i.id ORDER BY g.grant_kind, g.grant_id) AS grant_ids, ARRAY(SELECT g.destination FROM extension_grants g WHERE g.installation_id = i.id ORDER BY g.grant_kind, g.grant_id) AS grant_destinations, d.revision AS dev_server_revision FROM extension_installations i LEFT JOIN extension_dev_server_artifacts d ON d.installed_release_id = i.installed_release_id JOIN workspaces w ON w.id = i.workspace_id WHERE i.workspace_id = $1 AND i.state = 'enabled' AND ", crate::repository::workspace_admits_installation!(), " AND ($2::text IS NULL OR i.extension_id = $2) AND ($3::uuid IS NULL OR i.installed_release_id = $3) ORDER BY i.extension_id"),
        )
        .bind(self.workspace_id())
        .bind(only.map(|(extension_id, _)| extension_id))
        .bind(only.map(|(_, release_id)| release_id))
        .fetch_all(&self.pool)
        .await?)
    }

    /// [`Self::runtime_installation`] for a caller going through every
    /// installation: a defective one is left out, so it can't stop the others.
    pub(super) async fn listed_runtime_installation(
        &self,
        row: RuntimeInstallationRow,
    ) -> Result<Option<ExtensionRuntimeInstallation>, RepositoryError> {
        let extension_id = row.extension_id.clone();
        match self.runtime_installation(row).await {
            Err(RepositoryError::InvalidExtension(reason)) => {
                tracing::warn!(extension = %extension_id, %reason, "skipping a defective extension installation");
                Ok(None)
            }
            result => result,
        }
    }

    /// Checks one installation row against its release manifest: the
    /// configuration must validate and every declared permission, host
    /// permission and event contract must be granted.
    pub(super) async fn runtime_installation(
        &self,
        row: RuntimeInstallationRow,
    ) -> Result<Option<ExtensionRuntimeInstallation>, RepositoryError> {
        let manifest = self
            .cached_release_manifest(row.installed_release_id)
            .await
            .map_err(|error| match error {
                // Only a decode failure is a defective installation; database
                // errors stay transient.
                RepositoryError::InvalidExtension(_) => {
                    RepositoryError::InvalidExtension("installed manifest cannot be decoded".into())
                }
                error => error,
            })?;
        manifest
            .validate_configuration(&row.configuration)
            .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
        let host_permission_destinations: HashMap<String, String> = row
            .grant_kinds
            .iter()
            .zip(&row.grant_ids)
            .zip(row.grant_destinations)
            .filter(|((kind, _), _)| *kind == GRANT_KIND_HOST_PERMISSION)
            .filter_map(|((_, id), destination)| Some((id.clone(), destination?)))
            .collect();
        let grants: Vec<(String, String)> =
            row.grant_kinds.into_iter().zip(row.grant_ids).collect();
        let capability_grants: HashSet<String> = grants
            .iter()
            .filter(|(kind, _)| kind == GRANT_KIND_CAPABILITY)
            .map(|(_, id)| id.clone())
            .collect();
        let host_permission_grants: HashSet<String> = grants
            .iter()
            .filter(|(kind, _)| kind == GRANT_KIND_HOST_PERMISSION)
            .map(|(_, id)| id.clone())
            .collect();
        let authorized = manifest
            .permissions
            .iter()
            .all(|permission| capability_grants.contains(permission))
            && manifest
                .host_permissions
                .iter()
                .all(|permission| host_permission_grants.contains(&permission.id))
            && manifest.event_contracts.exports.iter().all(|contract| {
                grants
                    .iter()
                    .any(|(kind, id)| kind == GRANT_KIND_EVENT_PUBLISH && id == &contract.id)
            })
            && manifest.event_contracts.consumes.iter().all(|contract| {
                grants.iter().any(|(kind, id)| {
                    kind == GRANT_KIND_EVENT_SUBSCRIBE
                        && id == &event_contract_grant_id(&contract.provider, &contract.contract)
                })
            });
        if !authorized {
            return Ok(None);
        }
        Ok(Some(ExtensionRuntimeInstallation {
            extension_id: row.extension_id,
            installed_release_id: row.installed_release_id,
            configuration: row.configuration,
            manifest,
            capability_grants,
            host_permission_grants,
            host_permission_destinations,
            dev_server_revision: row.dev_server_revision,
        }))
    }

    /// Every export destination of the enabled, authorized installations.
    pub async fn enabled_export_destinations(
        &self,
    ) -> Result<Vec<ExportDestinationDescriptor>, RepositoryError> {
        // Cached per extensions generation like the client contributions;
        // the deployment policy is applied to the cached list on every read.
        let destinations = match self.generations() {
            Some(generations) => self
                .cache
                .fetch(
                    CacheKey::new(
                        "export_destinations",
                        &[&self.workspace_id(), &generations.extensions_generation],
                    ),
                    &[],
                    Policy::Generation,
                    || self.unfiltered_export_destinations(),
                )
                .await?
                .as_ref()
                .clone(),
            None => self.unfiltered_export_destinations().await?,
        };
        Ok(destinations
            .into_iter()
            .filter(|(release, destination)| {
                extension_policy::allows(&destination.extension_id, *release)
            })
            .map(|(_, destination)| destination)
            .collect())
    }

    /// Every enabled, authorized installation's export destinations with its
    /// installed release, before the deployment policy is applied.
    pub(super) async fn unfiltered_export_destinations(
        &self,
    ) -> Result<Vec<(Uuid, ExportDestinationDescriptor)>, RepositoryError> {
        let mut destinations = Vec::new();
        for row in self.runtime_installation_rows(None).await? {
            let Some(installation) = self.listed_runtime_installation(row).await? else {
                continue;
            };
            for export in installation
                .manifest
                .server
                .iter()
                .flat_map(|server| server.exports.iter())
            {
                destinations.push((
                    installation.installed_release_id,
                    ExportDestinationDescriptor {
                        extension_id: installation.extension_id.clone(),
                        extension_name: installation.manifest.name.clone(),
                        export_id: export.id.clone(),
                        title: export.title.clone(),
                        connection_kind: export.connection.clone(),
                        preview: export.preview_command.is_some()
                            && installation.capability_grants.contains("client.commands"),
                        resync_operation: export.resync_operation.clone(),
                        reconcile_operation: export.reconcile_operation.clone(),
                    },
                ));
            }
        }
        Ok(destinations)
    }
}
