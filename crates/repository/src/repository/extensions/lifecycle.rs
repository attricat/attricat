//! Installing, configuring, granting, enabling, upgrading and removing extensions.

use super::*;

/// Share-locks an installation row on its own, so a disable, upgrade or
/// removal of it waits for the transaction. A locking read joined with the
/// installed release would, after waiting for an upgrade, recheck the new
/// row against the old release and find no installation.
async fn lock_installation_for_share(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    extension_id: &str,
) -> Result<(), RepositoryError> {
    sqlx::query("SELECT 1 FROM extension_installations WHERE workspace_id = $1 AND extension_id = $2 FOR SHARE")
        .bind(workspace_id)
        .bind(extension_id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

/// The lifecycle history details of a grant or revocation; an approved
/// private or configured destination is named with its kind.
fn grant_diagnostics(
    grant_id: &str,
    destination: Option<&str>,
    rule: Option<&HostPermission>,
) -> Value {
    let mut diagnostics = json!({"grant_id": grant_id});
    if let Some(destination) = destination {
        diagnostics["destination"] = json!(destination);
        diagnostics["private"] = json!(rule.is_some_and(|rule| rule.private_destinations));
        diagnostics["configured"] = json!(rule.is_some_and(|rule| rule.host_from.is_some()));
    }
    diagnostics
}

impl AttricatRepository {
    /// Persists an archive release whose extracted artifacts were already
    /// validated and uploaded by the application installer.
    pub async fn install_extension(
        &self,
        manifest: &Manifest,
        source: &str,
        installed_release_id: Uuid,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        self.validate_extension(manifest)?;
        self.validate_extension_source(source)?;
        let workspace_id = self.workspace_id();
        let mut transaction = self.pool.begin().await?;
        self.require_extension_allowed_on(&mut transaction, &manifest.attricat.id)
            .await?;
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM extension_installations WHERE workspace_id = $1 AND extension_id = $2 FOR UPDATE)")
            .bind(workspace_id).bind(&manifest.attricat.id).fetch_one(&mut *transaction).await?;
        if exists {
            return Err(RepositoryError::ExtensionAlreadyInstalled);
        }
        self.insert_installed_extension_release(
            &mut transaction,
            installed_release_id,
            manifest,
            source,
        )
        .await?;
        let installation_id = Uuid::new_v4();
        let configuration_version = manifest
            .configuration
            .as_ref()
            .map(|value| value.version as i32);
        let row = sqlx::query_as::<_, ExtensionInstallation>("INSERT INTO extension_installations (id, workspace_id, extension_id, installed_release_id, state, configuration, configuration_version) VALUES ($1, $2, $3, $4, 'disabled', '{}'::jsonb, $5) RETURNING id, workspace_id, extension_id, installed_release_id, state, configuration, configuration_version, created_at, updated_at")
            .bind(installation_id).bind(workspace_id).bind(&manifest.attricat.id).bind(installed_release_id).bind(configuration_version).fetch_one(&mut *transaction).await?;
        self.write_extension_lifecycle(
            &mut transaction,
            &row,
            "install",
            None,
            Some(ExtensionState::Disabled),
            source,
            json!({}),
        )
        .await?;
        self.commit_extension_mutation(transaction, "install", &row.extension_id)
            .await?;
        Ok(row)
    }

    pub async fn configure_extension(
        &self,
        extension_id: &str,
        configuration: Value,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        let manifest = self
            .installed_release_manifest(&mut transaction, current.installed_release_id)
            .await?;
        manifest
            .validate_configuration(&configuration)
            .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
        let version = manifest
            .configuration
            .as_ref()
            .map(|item| item.version as i32);
        let row = sqlx::query_as::<_, ExtensionInstallation>("UPDATE extension_installations SET configuration = $2, configuration_version = $3, updated_at = clock_timestamp() WHERE id = $1 AND workspace_id = $4 RETURNING id, workspace_id, extension_id, installed_release_id, state, configuration, configuration_version, created_at, updated_at")
            .bind(current.id).bind(configuration).bind(version).bind(self.workspace_id()).fetch_one(&mut *transaction).await?;
        self.write_extension_lifecycle(
            &mut transaction,
            &row,
            "configure",
            Some(current.state),
            Some(row.state),
            "configuration",
            json!({}),
        )
        .await?;
        self.commit_extension_mutation(transaction, "configure", &row.extension_id)
            .await?;
        Ok(row)
    }

    /// Grants either a requested capability or a declared host-permission rule.
    /// Optional and required entries use the same durable grant representation;
    /// enablement only requires the required subset.
    pub async fn grant_extension(
        &self,
        extension_id: &str,
        grant_kind: &str,
        grant_id: &str,
    ) -> Result<(), RepositoryError> {
        self.grant_extension_destination(extension_id, grant_kind, grant_id, None)
            .await
    }

    /// Grants like [`Self::grant_extension`], approving `destination` for a
    /// host permission that targets a private network or takes its host
    /// from configuration. It must be exactly the `host:port` the rule and
    /// the current configuration resolve to; granting again with a new one
    /// replaces the approval.
    pub async fn grant_extension_destination(
        &self,
        extension_id: &str,
        grant_kind: &str,
        grant_id: &str,
        destination: Option<&str>,
    ) -> Result<(), RepositoryError> {
        if !matches!(
            grant_kind,
            GRANT_KIND_CAPABILITY
                | GRANT_KIND_HOST_PERMISSION
                | GRANT_KIND_EVENT_PUBLISH
                | GRANT_KIND_EVENT_SUBSCRIBE
        ) {
            return Err(RepositoryError::InvalidExtension(
                "grant kind must be capability, host_permission, event_publish, or event_subscribe"
                    .into(),
            ));
        }
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        let manifest = self
            .installed_release_manifest(&mut transaction, current.installed_release_id)
            .await?;
        let declared = match grant_kind {
            GRANT_KIND_CAPABILITY => manifest
                .permissions
                .iter()
                .chain(&manifest.optional_permissions)
                .any(|item| item == grant_id),
            GRANT_KIND_HOST_PERMISSION => manifest
                .host_permissions
                .iter()
                .chain(&manifest.optional_host_permissions)
                .any(|item| item.id == grant_id),
            GRANT_KIND_EVENT_PUBLISH => manifest
                .event_contracts
                .exports
                .iter()
                .any(|item| item.id == grant_id),
            GRANT_KIND_EVENT_SUBSCRIBE => manifest
                .event_contracts
                .consumes
                .iter()
                .any(|item| event_contract_grant_id(&item.provider, &item.contract) == grant_id),
            _ => false,
        };
        if !declared {
            return Err(RepositoryError::InvalidExtension(format!(
                "'{grant_id}' is not declared by this release"
            )));
        }
        let rule = (grant_kind == GRANT_KIND_HOST_PERMISSION)
            .then(|| manifest.host_permission(grant_id))
            .flatten();
        match rule.filter(|rule| rule.needs_approval()) {
            Some(rule) => {
                let expected = rule.destination(&current.configuration).ok().flatten();
                if expected.is_none() || destination != expected.as_deref() {
                    return Err(RepositoryError::ExtensionDestinationMismatch {
                        host_permission_id: grant_id.to_owned(),
                        destination: expected,
                    });
                }
            }
            None if destination.is_some() => {
                return Err(RepositoryError::InvalidExtension(format!(
                    "'{grant_id}' takes no destination approval"
                )));
            }
            None => {}
        }
        sqlx::query("INSERT INTO extension_grants (id, installation_id, grant_kind, grant_id, destination) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (installation_id, grant_kind, grant_id) DO UPDATE SET destination = EXCLUDED.destination, granted_at = CASE WHEN extension_grants.destination IS DISTINCT FROM EXCLUDED.destination THEN clock_timestamp() ELSE extension_grants.granted_at END")
            .bind(Uuid::new_v4()).bind(current.id).bind(grant_kind).bind(grant_id).bind(destination).execute(&mut *transaction).await?;
        let diagnostics = grant_diagnostics(grant_id, destination, rule);
        self.write_extension_lifecycle(
            &mut transaction,
            &current,
            "grant",
            Some(current.state),
            Some(current.state),
            grant_kind,
            diagnostics,
        )
        .await?;
        self.commit_extension_mutation(transaction, "grant", &current.extension_id)
            .await
    }

    pub async fn revoke_extension_grant(
        &self,
        extension_id: &str,
        grant_kind: &str,
        grant_id: &str,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        let manifest = self
            .installed_release_manifest(&mut transaction, current.installed_release_id)
            .await?;
        let required = match grant_kind {
            GRANT_KIND_CAPABILITY => manifest.permissions.iter().any(|item| item == grant_id),
            GRANT_KIND_HOST_PERMISSION => manifest
                .host_permissions
                .iter()
                .any(|item| item.id == grant_id),
            GRANT_KIND_EVENT_PUBLISH => manifest
                .event_contracts
                .exports
                .iter()
                .any(|item| item.id == grant_id),
            GRANT_KIND_EVENT_SUBSCRIBE => manifest
                .event_contracts
                .consumes
                .iter()
                .any(|item| event_contract_grant_id(&item.provider, &item.contract) == grant_id),
            _ => {
                return Err(RepositoryError::InvalidExtension(
                    "invalid grant kind".into(),
                ));
            }
        };
        if current.state == ExtensionState::Enabled && required {
            return Err(RepositoryError::InvalidExtensionTransition(
                "disable an extension before revoking a required grant",
            ));
        }
        let revoked: Option<Option<String>> = sqlx::query_scalar("DELETE FROM extension_grants WHERE installation_id = $1 AND grant_kind = $2 AND grant_id = $3 RETURNING destination")
            .bind(current.id).bind(grant_kind).bind(grant_id).fetch_optional(&mut *transaction).await?;
        // Revoking an approved private or configured destination names it.
        let diagnostics = grant_diagnostics(
            grant_id,
            revoked.flatten().as_deref(),
            manifest.host_permission(grant_id),
        );
        // Links need every grant they were issued under; once one is
        // revoked they end, so granting it again never revives them.
        if grant_kind == GRANT_KIND_CAPABILITY
            && super::super::PUBLIC_FILE_LINK_GRANTS.contains(&grant_id)
        {
            self.revoke_extension_file_links(&mut transaction, &current.extension_id)
                .await?;
        }
        self.write_extension_lifecycle(
            &mut transaction,
            &current,
            "revoke",
            Some(current.state),
            Some(current.state),
            grant_kind,
            diagnostics,
        )
        .await?;
        self.commit_extension_mutation(transaction, "revoke", &current.extension_id)
            .await
    }

    pub async fn enable_extension(
        &self,
        extension_id: &str,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        let workspace_id = self.workspace_id();
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        self.require_extension_allowed_on(&mut transaction, extension_id)
            .await?;
        // Dependencies are checked and share-locked in this transaction, so
        // one cannot be disabled, upgraded or removed before it commits.
        self.dependencies_enabled(
            &mut transaction,
            workspace_id,
            extension_id,
            &mut HashSet::new(),
        )
        .await?;
        if current.state == ExtensionState::Quarantined {
            let manifest = self
                .installed_release_manifest(&mut transaction, current.installed_release_id)
                .await?;
            self.validate_extension(&manifest)?;
            manifest
                .validate_configuration(&current.configuration)
                .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
        }
        if current.state == ExtensionState::Enabled {
            return Err(RepositoryError::InvalidExtensionTransition(
                "an extension is already enabled",
            ));
        }
        self.required_grants_present(&mut transaction, &current)
            .await?;
        let row = self
            .update_extension_state(&mut transaction, &current, ExtensionState::Enabled)
            .await?;
        self.write_extension_lifecycle(
            &mut transaction,
            &row,
            "enable",
            Some(current.state),
            Some(ExtensionState::Enabled),
            "lifecycle",
            json!({}),
        )
        .await?;
        self.commit_extension_mutation(transaction, "enable", &row.extension_id)
            .await?;
        Ok(row)
    }

    pub async fn disable_extension(
        &self,
        extension_id: &str,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        self.transition_extension(extension_id, ExtensionState::Disabled, "disable")
            .await
    }

    /// Quarantine is legal from either installed state and blocks all future
    /// runtime policy checks until explicit remediation.
    pub async fn quarantine_extension(
        &self,
        extension_id: &str,
        diagnostic_code: &str,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        if diagnostic_code.is_empty()
            || diagnostic_code.len() > MAX_QUARANTINE_DIAGNOSTIC_CODE_BYTES
        {
            return Err(RepositoryError::InvalidExtension(
                "quarantine diagnostic code is invalid".into(),
            ));
        }
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        if current.state == ExtensionState::Quarantined {
            return Err(RepositoryError::InvalidExtensionTransition(
                "an extension is already quarantined",
            ));
        }
        let row = self
            .update_extension_state(&mut transaction, &current, ExtensionState::Quarantined)
            .await?;
        self.revoke_extension_file_links(&mut transaction, &current.extension_id)
            .await?;
        self.write_extension_lifecycle(
            &mut transaction,
            &row,
            "quarantine",
            Some(current.state),
            Some(ExtensionState::Quarantined),
            "runtime",
            json!({"code": diagnostic_code}),
        )
        .await?;
        self.commit_extension_mutation(transaction, "quarantine", &row.extension_id)
            .await?;
        Ok(row)
    }

    /// Persists an already extracted and validated replacement archive release.
    pub async fn upgrade_extension(
        &self,
        manifest: &Manifest,
        source: &str,
        installed_release_id: Uuid,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        self.validate_extension(manifest)?;
        self.validate_extension_source(source)?;
        let mut transaction = self.pool.begin().await?;
        let current = self
            .lock_extension(&mut transaction, &manifest.attricat.id)
            .await?;
        self.require_extension_allowed_on(&mut transaction, &current.extension_id)
            .await?;
        self.ensure_no_enabled_dependents(&mut transaction, &current.extension_id)
            .await?;
        // Upgrading is how a release this version can't read gets replaced, so
        // that isn't an error. Nothing then says what its grants allowed, so
        // none of them carry over.
        let prior_manifest = match self
            .installed_release_manifest(&mut transaction, current.installed_release_id)
            .await
        {
            Ok(manifest) => Some(manifest),
            Err(RepositoryError::InvalidExtension(_)) => None,
            Err(error) => return Err(error),
        };
        let prior_version: String = sqlx::query_scalar(
            "SELECT version FROM installed_extension_releases WHERE id = $1 AND workspace_id = $2",
        )
        .bind(current.installed_release_id)
        .bind(self.workspace_id())
        .fetch_one(&mut *transaction)
        .await?;
        let prior_version = Version::parse(&prior_version).map_err(|_| {
            RepositoryError::InvalidExtension("stored extension version is invalid".into())
        })?;
        let next_version = Version::parse(&manifest.version).map_err(|_| {
            RepositoryError::InvalidExtension("extension version is invalid".into())
        })?;
        if next_version <= prior_version {
            return Err(RepositoryError::InvalidExtension(
                "upgrade version must be greater than the installed release".into(),
            ));
        }
        self.insert_installed_extension_release(
            &mut transaction,
            installed_release_id,
            manifest,
            source,
        )
        .await?;
        let grants: Vec<(String, String)> = sqlx::query_as(
            "SELECT grant_kind, grant_id FROM extension_grants WHERE installation_id = $1",
        )
        .bind(current.id)
        .fetch_all(&mut *transaction)
        .await?;
        let kept = prior_manifest.as_ref().map_or_else(Vec::new, |prior| {
            grants_surviving_upgrade(prior, manifest, grants.clone())
        });
        let dropped: Vec<_> = grants
            .into_iter()
            .filter(|grant| !kept.contains(grant))
            .collect();
        for (kind, id) in &dropped {
            sqlx::query("DELETE FROM extension_grants WHERE installation_id = $1 AND grant_kind = $2 AND grant_id = $3")
                .bind(current.id).bind(kind).bind(id).execute(&mut *transaction).await?;
        }
        let configuration_fits = manifest.configuration.as_ref().is_none_or(|_| {
            manifest
                .validate_configuration(&current.configuration)
                .is_ok()
        });
        let configuration = if configuration_fits && manifest.configuration.is_some() {
            current.configuration.clone()
        } else {
            json!({})
        };
        let all_granted = required_extension_grants(manifest)
            .into_iter()
            .all(|(kind, id)| kept.iter().any(|(k, i)| k == kind && *i == id));
        // An enabled extension stays enabled only when the operator has
        // nothing new to review.
        let state = match current.state {
            ExtensionState::Enabled
                if !configuration_fits
                    || !all_granted
                    || !prior_manifest
                        .as_ref()
                        .is_some_and(|prior| same_extension_requirements(prior, manifest)) =>
            {
                ExtensionState::Disabled
            }
            state => state,
        };
        let row = sqlx::query_as::<_, ExtensionInstallation>("UPDATE extension_installations SET installed_release_id = $2, state = $3, configuration = $4, configuration_version = $5, updated_at = clock_timestamp() WHERE id = $1 AND workspace_id = $6 RETURNING id, workspace_id, extension_id, installed_release_id, state, configuration, configuration_version, created_at, updated_at")
            .bind(current.id).bind(installed_release_id).bind(state.as_str()).bind(&configuration).bind(manifest.configuration.as_ref().map(|item| item.version as i32)).bind(self.workspace_id()).fetch_one(&mut *transaction).await?;
        // A link lives only while its extension is enabled with the grants it
        // was issued under; once lost, re-enabling never revives it.
        let links_stay = state == ExtensionState::Enabled
            && super::super::PUBLIC_FILE_LINK_GRANTS.iter().all(|grant| {
                kept.iter()
                    .any(|(kind, id)| kind == GRANT_KIND_CAPABILITY && id == grant)
            });
        if !links_stay {
            self.revoke_extension_file_links(&mut transaction, &current.extension_id)
                .await?;
        }
        // Values of the same scoped configuration version follow the release.
        if let Some(scoped) = &manifest.scoped_configuration {
            sqlx::query("UPDATE extension_scoped_configuration SET installed_release_id = $4 WHERE workspace_id = $1 AND extension_id = $2 AND installed_release_id = $3 AND configuration_version = $5")
                .bind(self.workspace_id()).bind(&current.extension_id).bind(current.installed_release_id).bind(installed_release_id).bind(scoped.version as i32)
                .execute(&mut *transaction).await?;
        }
        self.repin_extension_operation_schedules(
            &mut transaction,
            &current.extension_id,
            current.installed_release_id,
            installed_release_id,
            manifest,
        )
        .await?;
        self.cancel_extension_operations_of_release(
            &mut transaction,
            &current.extension_id,
            current.installed_release_id,
        )
        .await?;
        self.write_extension_lifecycle(
            &mut transaction,
            &row,
            "upgrade",
            Some(current.state),
            Some(row.state),
            source,
            json!({
                "prior_installed_release_id": current.installed_release_id,
                "configuration_kept": configuration_fits,
                "dropped_grants": dropped
                    .iter()
                    .map(|(kind, id)| format!("{kind}:{id}"))
                    .collect::<Vec<_>>(),
            }),
        )
        .await?;
        self.commit_extension_mutation(transaction, "upgrade", &row.extension_id)
            .await?;
        Ok(row)
    }

    pub async fn remove_extension(&self, extension_id: &str) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        self.ensure_no_enabled_dependents(&mut transaction, &current.extension_id)
            .await?;
        self.write_extension_lifecycle(
            &mut transaction,
            &current,
            "remove",
            Some(current.state),
            None,
            "lifecycle",
            json!({}),
        )
        .await?;
        // Its pinned release can never come back, so its runs could only wait.
        self.cancel_extension_operations_of_release(
            &mut transaction,
            &current.extension_id,
            current.installed_release_id,
        )
        .await?;
        sqlx::query("DELETE FROM extension_installations WHERE id = $1 AND workspace_id = $2")
            .bind(current.id)
            .bind(self.workspace_id())
            .execute(&mut *transaction)
            .await?;
        self.revoke_extension_file_links(&mut transaction, &current.extension_id)
            .await?;
        // Credentials, secrets, operator budgets, handler outcomes, retry keys, webhook
        // endpoints and kept webhook payloads go with the installation, so a
        // later install of the same ID starts without them. Export mappings stay: they only name destination IDs.
        for table in [
            "extension_connections",
            "extension_secrets",
            "extension_host_permission_budgets",
            "extension_handler_attempts",
            "extension_export_retry_requests",
            "extension_webhook_endpoints",
            "extension_webhook_receipts",
        ] {
            sqlx::query(AssertSqlSafe(format!(
                "DELETE FROM {table} WHERE workspace_id = $1 AND extension_id = $2"
            )))
            .bind(self.workspace_id.0)
            .bind(&current.extension_id)
            .execute(&mut *transaction)
            .await?;
        }
        self.commit_extension_mutation(transaction, "remove", &current.extension_id)
            .await
    }

    pub async fn extension_lifecycle_history(
        &self,
        extension_id: &str,
    ) -> Result<Vec<ExtensionLifecycleRecord>, RepositoryError> {
        Ok(sqlx::query_as("SELECT r.id, r.workspace_id, r.installation_id, r.extension_id, r.installed_release_id, r.operation, r.prior_state, r.new_state, r.outcome, r.actor_user_id, u.display_name AS actor_display_name, u.email AS actor_email, r.actor_token_id, r.source, r.diagnostics, r.created_at FROM extension_lifecycle_records r LEFT JOIN users u ON u.id = r.actor_user_id WHERE r.workspace_id = $1 AND r.extension_id = $2 ORDER BY r.created_at, r.id")
            .bind(self.workspace_id()).bind(extension_id).fetch_all(&self.pool).await?)
    }

    /// A page of the extension's lifecycle records, newest first, from
    /// before the `before` position of a previous page.
    pub async fn extension_lifecycle_page(
        &self,
        extension_id: &str,
        before: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<ExtensionLifecycleRecord>, RepositoryError> {
        let (before_at, before_id) = before.unzip();
        Ok(sqlx::query_as("SELECT r.id, r.workspace_id, r.installation_id, r.extension_id, r.installed_release_id, r.operation, r.prior_state, r.new_state, r.outcome, r.actor_user_id, u.display_name AS actor_display_name, u.email AS actor_email, r.actor_token_id, r.source, r.diagnostics, r.created_at FROM extension_lifecycle_records r LEFT JOIN users u ON u.id = r.actor_user_id WHERE r.workspace_id = $1 AND r.extension_id = $2 AND ($3::timestamptz IS NULL OR (r.created_at, r.id) < ($3, $4)) ORDER BY r.created_at DESC, r.id DESC LIMIT $5")
            .bind(self.workspace_id()).bind(extension_id).bind(before_at).bind(before_id)
            .bind(limit.clamp(1, MAX_LIFECYCLE_PAGE))
            .fetch_all(&self.pool).await?)
    }

    pub(super) async fn transition_extension(
        &self,
        extension_id: &str,
        state: ExtensionState,
        operation: &str,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let current = self.lock_extension(&mut transaction, extension_id).await?;
        if state == ExtensionState::Disabled {
            self.ensure_no_enabled_dependents(&mut transaction, &current.extension_id)
                .await?;
        }
        if current.state == state {
            return Err(RepositoryError::InvalidExtensionTransition(
                "extension is already in the requested state",
            ));
        }
        // Re-enablement validates the installed release and configuration; disabling
        // remains available as a separate remediation step.
        if current.state == ExtensionState::Quarantined && state == ExtensionState::Disabled {
            let manifest = self
                .installed_release_manifest(&mut transaction, current.installed_release_id)
                .await?;
            self.validate_extension(&manifest)?;
            manifest
                .validate_configuration(&current.configuration)
                .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
        }
        let row = self
            .update_extension_state(&mut transaction, &current, state)
            .await?;
        if state == ExtensionState::Disabled {
            self.revoke_extension_file_links(&mut transaction, &current.extension_id)
                .await?;
        }
        self.write_extension_lifecycle(
            &mut transaction,
            &row,
            operation,
            Some(current.state),
            Some(state),
            "lifecycle",
            json!({}),
        )
        .await?;
        self.commit_extension_mutation(transaction, operation, &row.extension_id)
            .await?;
        Ok(row)
    }

    pub(super) async fn commit_extension_mutation(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        operation: &str,
        extension_id: &str,
    ) -> Result<(), RepositoryError> {
        self.ensure_task_fence(&mut transaction).await?;
        // Every installation, grant, configuration and lifecycle change
        // commits through here.
        advance_generation(
            &mut transaction,
            self.workspace_id(),
            Generation::Extensions,
        )
        .await?;
        self.with_system_audit_fallback(
            &format!("extension.{operation}"),
            json!({"type": "extension", "id": extension_id}),
            json!({"operation": operation}),
        )
        .write_audit_event(&mut transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub(super) fn validate_extension(&self, manifest: &Manifest) -> Result<(), RepositoryError> {
        manifest
            .validate(SUPPORTED_HOST_API)
            .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))
    }

    pub(super) fn validate_extension_source(&self, source: &str) -> Result<(), RepositoryError> {
        if source.trim().is_empty() || source.len() > MAX_EXTENSION_SOURCE_BYTES {
            return Err(RepositoryError::InvalidExtension(format!(
                "source must be non-empty and at most {MAX_EXTENSION_SOURCE_BYTES} bytes"
            )));
        }
        Ok(())
    }

    /// Prevent lifecycle changes that would leave another enabled installation
    /// with an unsatisfied declared dependency. The caller holds the
    /// dependency's own row, which enabling a dependent share-locks, so none
    /// can appear before the transaction ends. The dependents' rows are not
    /// locked: two changes at once could deadlock, and a locking read would
    /// miss one whose upgrade it waited for (see
    /// [`lock_installation_for_share`]).
    pub(super) async fn ensure_no_enabled_dependents(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        dependency_id: &str,
    ) -> Result<(), RepositoryError> {
        let rows: Vec<(String, Value)> = sqlx::query_as(
            "SELECT i.extension_id, r.manifest FROM extension_installations i JOIN installed_extension_releases r ON r.id = i.installed_release_id WHERE i.workspace_id = $1 AND i.state = 'enabled'",
        )
        .bind(self.workspace_id())
        .fetch_all(&mut **transaction)
        .await?;
        // Only the dependency fields are read, so an installation whose
        // manifest predates a manifest contract change can still be disabled
        // or removed.
        let names = |items: &Value, field: &str| {
            items
                .as_array()
                .into_iter()
                .flatten()
                .any(|item| item[field].as_str() == Some(dependency_id))
        };
        for (_extension_id, raw_manifest) in rows {
            if names(&raw_manifest["dependencies"], "id")
                || names(&raw_manifest["event_contracts"]["consumes"], "provider")
            {
                return Err(RepositoryError::InvalidExtensionTransition(
                    "disable dependent extensions before changing this dependency",
                ));
            }
        }
        Ok(())
    }

    pub(super) async fn lock_extension(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        extension_id: &str,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        sqlx::query_as("SELECT id, workspace_id, extension_id, installed_release_id, state, configuration, configuration_version, created_at, updated_at FROM extension_installations WHERE workspace_id = $1 AND extension_id = $2 FOR UPDATE")
            .bind(self.workspace_id()).bind(extension_id).fetch_optional(&mut **transaction).await?.ok_or(RepositoryError::NotFound("extension installation"))
    }

    pub(crate) async fn installed_release_manifest(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        installed_release_id: Uuid,
    ) -> Result<Manifest, RepositoryError> {
        let value: Value = sqlx::query_scalar(
            "SELECT manifest FROM installed_extension_releases WHERE id = $1 AND workspace_id = $2",
        )
        .bind(installed_release_id)
        .bind(self.workspace_id())
        .fetch_one(&mut **transaction)
        .await?;
        serde_json::from_value(value)
            .map_err(|_| RepositoryError::InvalidExtension("stored manifest is invalid".into()))
    }

    pub(super) async fn insert_installed_extension_release(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        installed_release_id: Uuid,
        manifest: &Manifest,
        source: &str,
    ) -> Result<(), RepositoryError> {
        let serialized = serde_json::to_value(manifest)
            .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
        let digest = extension_manifest_sha256(manifest)?;
        sqlx::query("INSERT INTO installed_extension_releases (id, workspace_id, extension_id, version, manifest, manifest_sha256, source) VALUES ($1, $2, $3, $4, $5, $6, $7)")
            .bind(installed_release_id).bind(self.workspace_id()).bind(&manifest.attricat.id).bind(&manifest.version).bind(serialized).bind(digest).bind(source).execute(&mut **transaction).await?;
        Ok(())
    }

    pub(super) async fn update_extension_state(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        current: &ExtensionInstallation,
        state: ExtensionState,
    ) -> Result<ExtensionInstallation, RepositoryError> {
        advance_generation(transaction, current.workspace_id, Generation::Extensions).await?;
        sqlx::query_as("UPDATE extension_installations SET state = $2, updated_at = clock_timestamp() WHERE id = $1 AND workspace_id = $3 RETURNING id, workspace_id, extension_id, installed_release_id, state, configuration, configuration_version, created_at, updated_at")
            .bind(current.id).bind(state.as_str()).bind(self.workspace_id()).fetch_one(&mut **transaction).await.map_err(Into::into)
    }

    // Lifecycle persistence mirrors the complete immutable transition record.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn write_extension_lifecycle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        installation: &ExtensionInstallation,
        operation: &str,
        prior_state: Option<ExtensionState>,
        new_state: Option<ExtensionState>,
        source: &str,
        diagnostics: Value,
    ) -> Result<(), RepositoryError> {
        let audit = self.audit_context.as_ref();
        sqlx::query("INSERT INTO extension_lifecycle_records (id, workspace_id, installation_id, extension_id, installed_release_id, operation, prior_state, new_state, outcome, actor_user_id, actor_token_id, request_id, correlation_id, source, diagnostics) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'success', $9, $10, $11, $12, $13, $14)")
            .bind(Uuid::new_v4()).bind(installation.workspace_id).bind(installation.id).bind(&installation.extension_id).bind(installation.installed_release_id).bind(operation).bind(prior_state.map(ExtensionState::as_str)).bind(new_state.map(ExtensionState::as_str)).bind(audit.and_then(|item| item.actor_user_id)).bind(audit.and_then(|item| item.actor_token_id)).bind(audit.map(|item| item.request_id).unwrap_or_else(Uuid::new_v4)).bind(audit.map(|item| item.correlation_id).unwrap_or_else(Uuid::new_v4)).bind(source).bind(diagnostics).execute(&mut **transaction).await?;
        Ok(())
    }

    pub(super) async fn required_grants_present(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        installation: &ExtensionInstallation,
    ) -> Result<(), RepositoryError> {
        let manifest = self
            .installed_release_manifest(transaction, installation.installed_release_id)
            .await?;
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT grant_kind, grant_id, destination FROM extension_grants WHERE installation_id = $1",
        )
        .bind(installation.id)
        .fetch_all(&mut **transaction)
        .await?;
        let approved: HashMap<&str, &str> = rows
            .iter()
            .filter(|(kind, _, _)| kind == GRANT_KIND_HOST_PERMISSION)
            .filter_map(|(_, id, destination)| Some((id.as_str(), destination.as_deref()?)))
            .collect();
        for id in &manifest.permissions {
            if !rows
                .iter()
                .any(|(kind, granted, _)| kind == GRANT_KIND_CAPABILITY && granted == id)
            {
                return Err(RepositoryError::InvalidExtension(format!(
                    "required capability '{id}' has not been granted"
                )));
            }
        }
        for permission in &manifest.host_permissions {
            if !rows.iter().any(|(kind, granted, _)| {
                kind == GRANT_KIND_HOST_PERMISSION && granted == &permission.id
            }) {
                return Err(RepositoryError::InvalidExtension(format!(
                    "required host permission '{}' has not been granted",
                    permission.id
                )));
            }
            if !destination_approved(
                permission,
                &installation.configuration,
                approved.get(permission.id.as_str()).copied(),
            ) {
                return Err(RepositoryError::ExtensionDestinationUnapproved {
                    host_permission_id: permission.id.clone(),
                    destination: permission
                        .destination(&installation.configuration)
                        .ok()
                        .flatten(),
                });
            }
        }
        for contract in &manifest.event_contracts.exports {
            if !rows.iter().any(|(kind, granted, _)| {
                kind == GRANT_KIND_EVENT_PUBLISH && granted == &contract.id
            }) {
                return Err(RepositoryError::InvalidExtension(format!(
                    "event publish grant '{}' has not been granted",
                    contract.id
                )));
            }
        }
        for contract in &manifest.event_contracts.consumes {
            let grant_id = event_contract_grant_id(&contract.provider, &contract.contract);
            if !rows.iter().any(|(kind, granted, _)| {
                kind == GRANT_KIND_EVENT_SUBSCRIBE && granted == &grant_id
            }) {
                return Err(RepositoryError::InvalidExtension(format!(
                    "event subscribe grant '{}' has not been granted",
                    grant_id
                )));
            }
        }
        manifest
            .validate_configuration(&installation.configuration)
            .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))
    }

    pub(super) async fn dependencies_enabled(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        extension_id: &str,
        visiting: &mut HashSet<String>,
    ) -> Result<(), RepositoryError> {
        if !visiting.insert(extension_id.to_owned()) {
            return Err(RepositoryError::InvalidExtension("dependency cycle".into()));
        }
        lock_installation_for_share(transaction, workspace_id, extension_id).await?;
        let row: Option<Uuid> = sqlx::query_scalar("SELECT installed_release_id FROM extension_installations WHERE workspace_id = $1 AND extension_id = $2").bind(workspace_id).bind(extension_id).fetch_optional(&mut **transaction).await?;
        let Some(installed_release_id) = row else {
            return Err(RepositoryError::NotFound("extension installation"));
        };
        let raw: Value = sqlx::query_scalar(
            "SELECT manifest FROM installed_extension_releases WHERE id = $1 AND workspace_id = $2",
        )
        .bind(installed_release_id)
        .bind(workspace_id)
        .fetch_one(&mut **transaction)
        .await?;
        let manifest: Manifest = serde_json::from_value(raw)
            .map_err(|_| RepositoryError::InvalidExtension("stored manifest is invalid".into()))?;
        for dependency in &manifest.dependencies {
            lock_installation_for_share(transaction, workspace_id, &dependency.id).await?;
            let dependency_row: Option<(String, String, Uuid)> = sqlx::query_as("SELECT i.state, r.version, i.installed_release_id FROM extension_installations i JOIN installed_extension_releases r ON r.id = i.installed_release_id WHERE i.workspace_id = $1 AND i.extension_id = $2").bind(workspace_id).bind(&dependency.id).fetch_optional(&mut **transaction).await?;
            let Some((dependency_state, version, _)) = dependency_row else {
                return Err(RepositoryError::InvalidExtension(format!(
                    "dependency '{}' is not installed",
                    dependency.id
                )));
            };
            let range = VersionReq::parse(&dependency.version).map_err(|_| {
                RepositoryError::InvalidExtension("stored dependency range is invalid".into())
            })?;
            let version = Version::parse(&version).map_err(|_| {
                RepositoryError::InvalidExtension("stored dependency version is invalid".into())
            })?;
            if dependency_state != ExtensionState::Enabled.as_str() || !range.matches(&version) {
                return Err(RepositoryError::InvalidExtension(format!(
                    "dependency '{}' is not enabled at a compatible version",
                    dependency.id
                )));
            }
            Box::pin(self.dependencies_enabled(
                transaction,
                workspace_id,
                &dependency.id,
                visiting,
            ))
            .await?;
        }
        for consumed in &manifest.event_contracts.consumes {
            lock_installation_for_share(transaction, workspace_id, &consumed.provider).await?;
            let provider: Option<(String, Value)> = sqlx::query_as("SELECT i.state, r.manifest FROM extension_installations i JOIN installed_extension_releases r ON r.id = i.installed_release_id WHERE i.workspace_id = $1 AND i.extension_id = $2")
                .bind(workspace_id).bind(&consumed.provider).fetch_optional(&mut **transaction).await?;
            let Some((state, raw_provider_manifest)) = provider else {
                return Err(RepositoryError::InvalidExtension(format!(
                    "event provider '{}' is not installed",
                    consumed.provider
                )));
            };
            let provider_manifest: Manifest = serde_json::from_value(raw_provider_manifest)
                .map_err(|_| {
                    RepositoryError::InvalidExtension("stored provider manifest is invalid".into())
                })?;
            let range = VersionReq::parse(&consumed.version).map_err(|_| {
                RepositoryError::InvalidExtension("stored event contract range is invalid".into())
            })?;
            let compatible_contract =
                provider_manifest
                    .event_contracts
                    .exports
                    .iter()
                    .find(|provided| {
                        provided.id == consumed.contract
                            && Version::parse(&provided.version)
                                .is_ok_and(|version| range.matches(&version))
                    });
            let compatible = compatible_contract.is_some_and(|provided| {
                manifest.server.as_ref().is_some_and(|server| {
                    server.event_handlers.iter().any(|handler| {
                        handler
                            .event_types
                            .iter()
                            .any(|event_type| event_type == &provided.event_type)
                    })
                })
            });
            if state != ExtensionState::Enabled.as_str() || !compatible {
                return Err(RepositoryError::InvalidExtension(format!(
                    "event contract '{}:{}' is not enabled at a compatible version",
                    consumed.provider, consumed.contract
                )));
            }
            Box::pin(self.dependencies_enabled(
                transaction,
                workspace_id,
                &consumed.provider,
                visiting,
            ))
            .await?;
        }
        visiting.remove(extension_id);
        Ok(())
    }
}
