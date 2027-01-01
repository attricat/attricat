//! Client contributions of enabled extensions and the workspace extension layout.

use super::*;

impl AttricatRepository {
    /// The blueprint revisions of live records, or `None` when any record
    /// is missing from the workspace.
    pub async fn record_blueprint_revisions(
        &self,
        record_ids: &[Uuid],
    ) -> Result<Option<BTreeSet<(Uuid, i64)>>, RepositoryError> {
        if record_ids.is_empty() {
            return Ok(Some(BTreeSet::new()));
        }
        let rows: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
            "SELECT id, blueprint_id, blueprint_version FROM records WHERE workspace_id = $1 AND id = ANY($2) AND deleted_at IS NULL",
        )
        .bind(self.workspace_id())
        .bind(record_ids)
        .fetch_all(&self.pool)
        .await?;
        let found = rows.iter().map(|(id, _, _)| *id).collect::<HashSet<_>>();
        if record_ids.iter().any(|id| !found.contains(id)) {
            return Ok(None);
        }
        Ok(Some(
            rows.into_iter()
                .map(|(_, blueprint_id, version)| (blueprint_id, version))
                .collect(),
        ))
    }

    /// The blueprint revision and system tags of each live record among
    /// `record_ids`, for judging which actions apply to them. Records
    /// missing from the workspace are left out.
    pub async fn record_action_targets(
        &self,
        record_ids: &[Uuid],
    ) -> Result<Vec<RecordActionTarget>, RepositoryError> {
        if record_ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(sqlx::query_as(
            "SELECT id AS record_id, blueprint_id, blueprint_version, system_tags FROM records WHERE workspace_id = $1 AND id = ANY($2) AND deleted_at IS NULL",
        )
        .bind(self.workspace_id())
        .bind(record_ids)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Whether every published record blueprint revision's `view` lists the
    /// contribution under `extensions`. A revision that is missing, not
    /// published or not a record blueprint lists nothing.
    pub async fn views_list_contribution(
        &self,
        revisions: &BTreeSet<(Uuid, i64)>,
        extension_id: &str,
        contribution_id: &str,
        declared: Option<ContributionView>,
        view: ContributionView,
    ) -> Result<bool, RepositoryError> {
        for (blueprint_id, version) in revisions {
            let views = sqlx::query_scalar::<_, Value>(
                "SELECT views FROM blueprints WHERE id = $1 AND version = $2 AND workspace_id = $3 AND kind = 'record' AND status = 'published' AND deleted_at IS NULL",
            )
            .bind(blueprint_id)
            .bind(version)
            .bind(self.workspace_id())
            .fetch_optional(&self.pool)
            .await?;
            let Some(views) = views else {
                return Ok(false);
            };
            let entries = super::super::blueprints::view_extensions(&views, view);
            if placement_position(&entries, extension_id, contribution_id, declared, view).is_none()
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Resolves the layout for one immutable published blueprint revision.
    /// Callers cannot provide a view definition directly.
    pub async fn client_extension_contributions_for_blueprint(
        &self,
        blueprint: Option<(Uuid, i64)>,
    ) -> Result<Vec<ClientExtensionContribution>, RepositoryError> {
        let contributions = self.enabled_client_extension_contributions().await?;
        self.apply_workspace_extension_layout(contributions, blueprint)
            .await
    }

    /// The decoded manifest of an installed release. Release rows never
    /// change, so manifests are cached by workspace and release ID. The
    /// loader reads committed data only.
    pub(crate) async fn cached_release_manifest(
        &self,
        release_id: Uuid,
    ) -> Result<Arc<Manifest>, RepositoryError> {
        self.cache
            .fetch(
                CacheKey::new("extension_manifest", &[&self.workspace_id(), &release_id]),
                &[],
                Policy::Immutable,
                || async {
                    let raw: Value = sqlx::query_scalar(
                        "SELECT manifest FROM installed_extension_releases WHERE id = $1 AND workspace_id = $2",
                    )
                    .bind(release_id)
                    .bind(self.workspace_id())
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or(RepositoryError::NotFound("installed extension release"))?;
                    serde_json::from_value::<Manifest>(raw).map_err(|_| {
                        RepositoryError::InvalidExtension(
                            "stored extension manifest is invalid".into(),
                        )
                    })
                },
            )
            .await
    }

    /// [`Self::cached_release_manifest`] read on the caller's connection, for
    /// a caller holding a transaction: it must not wait for a second pool
    /// connection. Releases are inserted by their own install transaction, so
    /// any release row visible here is committed and safe to cache.
    pub(crate) async fn cached_release_manifest_on(
        &self,
        connection: &mut sqlx::PgConnection,
        release_id: Uuid,
    ) -> Result<Arc<Manifest>, RepositoryError> {
        let key = CacheKey::new("extension_manifest", &[&self.workspace_id(), &release_id]);
        if let Some(manifest) = self.cache.get::<Manifest>(&key).await {
            return Ok(manifest);
        }
        let raw: Value = sqlx::query_scalar(
            "SELECT manifest FROM installed_extension_releases WHERE id = $1 AND workspace_id = $2",
        )
        .bind(release_id)
        .bind(self.workspace_id())
        .fetch_one(connection)
        .await?;
        let manifest = Arc::new(serde_json::from_value::<Manifest>(raw).map_err(|_| {
            RepositoryError::InvalidExtension("stored extension manifest is invalid".into())
        })?);
        self.cache
            .insert(key, manifest.clone(), &[], Policy::Immutable)
            .await;
        Ok(manifest)
    }

    /// Resolves enabled, policy-compatible manifest contributions without
    /// applying presentation visibility. Artifact and broker authorization and
    /// publication validation must not depend on a layout hiding a contribution.
    pub async fn enabled_client_extension_contributions(
        &self,
    ) -> Result<Vec<ClientExtensionContribution>, RepositoryError> {
        // Every change to installations, grants, configuration or the
        // workspace gate advances the extensions generation. The deployment
        // policy does not, so it is applied to the cached list on every read.
        let mut contributions = match self.generations() {
            Some(generations) => self
                .cache
                .fetch(
                    CacheKey::new(
                        "client_contributions",
                        &[&self.workspace_id(), &generations.extensions_generation],
                    ),
                    &[],
                    Policy::Generation,
                    || self.unfiltered_client_contributions_of(None),
                )
                .await?
                .as_ref()
                .clone(),
            None => self.unfiltered_client_contributions_of(None).await?,
        };
        contributions.retain(|contribution| {
            extension_policy::allows(
                &contribution.extension_id,
                contribution.installed_release_id,
            )
        });
        Ok(contributions)
    }

    /// Enabled installations' contributions, optionally of one extension only,
    /// before the deployment policy is applied.
    pub(super) async fn unfiltered_client_contributions_of(
        &self,
        extension_id: Option<&str>,
    ) -> Result<Vec<ClientExtensionContribution>, RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        self.unfiltered_client_contributions_on(&mut connection, extension_id)
            .await
    }

    pub(super) async fn unfiltered_client_contributions_on(
        &self,
        connection: &mut sqlx::PgConnection,
        extension_id: Option<&str>,
    ) -> Result<Vec<ClientExtensionContribution>, RepositoryError> {
        // Capability grants are aggregated in the same statement.
        let rows: Vec<ClientInstallationRow> = sqlx::query_as(
            concat!("SELECT i.extension_id, i.installed_release_id, i.configuration, ARRAY(SELECT g.grant_id FROM extension_grants g WHERE g.installation_id = i.id AND g.grant_kind = 'capability' ORDER BY g.grant_id) AS capabilities, d.revision AS dev_revision FROM extension_installations i JOIN workspaces w ON w.id = i.workspace_id LEFT JOIN extension_dev_artifacts d ON d.installed_release_id = i.installed_release_id WHERE i.workspace_id = $1 AND i.state = 'enabled' AND ", crate::repository::workspace_admits_installation!(), " AND ($2::text IS NULL OR i.extension_id = $2) ORDER BY i.extension_id"),
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .fetch_all(&mut *connection)
        .await?;
        let mut contributions = Vec::new();
        for ClientInstallationRow {
            extension_id,
            installed_release_id,
            configuration,
            capabilities,
            dev_revision,
        } in rows
        {
            let client_configuration = if capabilities
                .iter()
                .any(|capability| capability == "configuration.read")
            {
                configuration.clone()
            } else {
                json!({})
            };
            let manifest = match self
                .cached_release_manifest_on(&mut *connection, installed_release_id)
                .await
            {
                Ok(manifest) => manifest,
                // A defective release loses its own contributions, not everyone's.
                Err(RepositoryError::InvalidExtension(reason)) => {
                    tracing::warn!(extension = %extension_id, %reason, "skipping a defective extension installation");
                    continue;
                }
                Err(error) => return Err(error),
            };
            let extension_name = manifest.name.clone();
            let ui_kit = manifest
                .negotiated_ui_kit()
                .map(|version| version.to_string());
            for contribution in manifest.ui.iter().cloned() {
                // The configuration editor is drawn on the management page
                // in any installation state, never from the runtime list.
                if contribution.outlet == Some(UiOutlet::ExtensionConfiguration) {
                    continue;
                }
                let rendering = manifest.rendering_mode(&contribution);
                let operation_scope = manifest.invoked_operation_scope(&contribution);
                let native = rendering == Some(RenderingMode::Native);
                // A development build replaces only the native Worker.
                let dev_revision = dev_revision.clone().filter(|_| native);
                contributions.push(ClientExtensionContribution {
                    contribution_key: format!("{}:{}", extension_id, contribution.id),
                    display_order: 0,
                    navigation_group: None,
                    artifact_key: match &dev_revision {
                        Some(revision) => Some(dev_artifact_key(installed_release_id, revision)),
                        None => contribution
                            .artifact
                            .as_ref()
                            .map(|artifact| installed_artifact_key(installed_release_id, artifact)),
                    },
                    rendering,
                    ui_kit: ui_kit.clone().filter(|_| native),
                    dev_revision,
                    editor: contribution.editor,
                    extension_id: extension_id.clone(),
                    extension_name: extension_name.clone(),
                    installed_release_id,
                    configuration: client_configuration.clone(),
                    capabilities: capabilities.clone(),
                    id: contribution.id,
                    version: contribution.version,
                    kind: contribution.kind.clone(),
                    outlet: if matches!(contribution.kind, UiContributionKind::Navigation) {
                        Some(UiOutlet::Navigation)
                    } else {
                        contribution.outlet
                    },
                    view: contribution.view,
                    route: contribution.route,
                    title: contribution.title,
                    invoke: contribution.invoke,
                    when: contribution.when,
                    confirm: contribution.confirm,
                    accepts: contribution.accepts,
                    placement: contribution.placement,
                    operation_scope,
                    icon: contribution.icon,
                    translations: contribution.translations,
                    cell: contribution.cell,
                });
            }
        }
        Ok(contributions)
    }

    /// Applies the workspace-owned layout after all runtime safety gates. Layout
    /// entries are deliberately allowed to outlive an installation, so removing
    /// or disabling an extension cannot destroy an administrator's placement.
    pub(super) async fn apply_workspace_extension_layout(
        &self,
        mut contributions: Vec<ClientExtensionContribution>,
        blueprint: Option<(Uuid, i64)>,
    ) -> Result<Vec<ClientExtensionContribution>, RepositoryError> {
        let load_layout = || async {
            Ok::<Value, RepositoryError>(
                sqlx::query_scalar(
                    "SELECT COALESCE(settings->$2, '{}'::jsonb) FROM workspaces WHERE id = $1",
                )
                .bind(self.workspace_id())
                .bind(EXTENSION_LAYOUT_SETTING)
                .fetch_optional(&self.pool)
                .await?
                .unwrap_or_else(|| json!({})),
            )
        };
        // Layout writes advance the extensions generation.
        let layout: Value = match self.generations() {
            Some(generations) => self
                .cache
                .fetch(
                    CacheKey::new(
                        "extension_layout",
                        &[&self.workspace_id(), &generations.extensions_generation],
                    ),
                    &[],
                    Policy::Generation,
                    load_layout,
                )
                .await?
                .as_ref()
                .clone(),
            None => load_layout().await?,
        };
        let layout = if layout.get("outlets").is_some_and(Value::is_object) {
            layout
        } else {
            empty_workspace_extension_layout()
        };
        // A published record revision's views place record and Explorer
        // contributions: only those its view lists appear, in list order.
        // Without a revision every contribution is returned, for the native
        // runtime and the surfaces that are not about one blueprint.
        let placements = match blueprint {
            Some((blueprint_id, blueprint_version)) => {
                let views = sqlx::query_scalar::<_, Value>(
                    "SELECT views FROM blueprints WHERE id = $1 AND version = $2 AND workspace_id = $3 AND kind = 'record' AND status = 'published' AND deleted_at IS NULL",
                )
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id())
                .fetch_optional(&self.pool)
                .await?
                .unwrap_or(Value::Null);
                Some(ViewPlacements::of(&views))
            }
            None => None,
        };
        let outlets = layout.get("outlets").and_then(Value::as_object);
        let outlet_layout = |outlet: &UiOutlet| {
            outlets.and_then(|items| items.get(serde_json::to_value(outlet).ok()?.as_str()?))
        };
        contributions.retain(|contribution| {
            let Some(outlet) = contribution.outlet.as_ref() else {
                return true;
            };
            if let Some(view) = outlet.blueprint_view() {
                return contribution.placement == Some(ContributionPlacement::EveryBlueprint)
                    || placements.as_ref().is_none_or(|placements| {
                        placements.position(contribution, view).is_some()
                    });
            }
            let hidden = outlet_layout(outlet)
                .and_then(|item| item.get("hidden"))
                .and_then(Value::as_array);
            !hidden.is_some_and(|keys| {
                keys.iter()
                    .any(|key| key.as_str() == Some(&contribution.contribution_key))
            })
        });
        let position = |contribution: &ClientExtensionContribution| {
            let outlet = contribution.outlet.as_ref()?;
            match outlet.blueprint_view() {
                Some(view) => placements.as_ref()?.position(contribution, view),
                None => outlet_layout(outlet)
                    .and_then(|item| item.get("order"))
                    .and_then(Value::as_array)
                    .and_then(|keys| {
                        keys.iter()
                            .position(|key| key.as_str() == Some(&contribution.contribution_key))
                    }),
            }
        };
        contributions.sort_by(|left, right| {
            position(left)
                .is_none()
                .cmp(&position(right).is_none())
                .then_with(|| position(left).cmp(&position(right)))
                .then_with(|| left.extension_id.cmp(&right.extension_id))
                .then_with(|| left.id.cmp(&right.id))
        });
        for (display_order, contribution) in contributions.iter_mut().enumerate() {
            contribution.display_order = display_order as u32;
            if contribution.outlet == Some(UiOutlet::Navigation) {
                let promoted = outlets
                    .and_then(|items| items.get("navigation"))
                    .and_then(|item| item.get("promoted"))
                    .and_then(Value::as_array)
                    .is_some_and(|keys| {
                        keys.iter()
                            .any(|key| key.as_str() == Some(&contribution.contribution_key))
                    });
                contribution.navigation_group =
                    Some(if promoted { "promoted" } else { "grouped" }.to_owned());
            }
        }
        Ok(contributions)
    }

    pub async fn workspace_extension_layout(&self) -> Result<Value, RepositoryError> {
        Ok(without_removed_outlets(sqlx::query_scalar(
            "SELECT COALESCE(settings->$2, '{\"version\":1,\"outlets\":{}}'::jsonb) FROM workspaces WHERE id = $1",
        )
        .bind(self.workspace_id())
        .bind(EXTENSION_LAYOUT_SETTING)
        .fetch_optional(&self.pool)
        .await?
        .unwrap_or_else(empty_workspace_extension_layout)))
    }

    pub(super) async fn lock_workspace_settings_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
    ) -> Result<Value, RepositoryError> {
        let settings: Value = sqlx::query_scalar(
            "SELECT settings FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .fetch_one(&mut **transaction)
        .await?;
        if !settings.is_object() {
            return Err(RepositoryError::InvalidCode);
        }
        Ok(settings)
    }

    pub(crate) async fn lock_workspace_extension_layout_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
    ) -> Result<Value, RepositoryError> {
        let settings = self
            .lock_workspace_settings_in_transaction(transaction, workspace_id)
            .await?;
        let layout = without_removed_outlets(
            settings
                .get(EXTENSION_LAYOUT_SETTING)
                .cloned()
                .unwrap_or_else(empty_workspace_extension_layout),
        );
        validate_workspace_extension_layout(&layout)?;
        Ok(layout)
    }

    pub(crate) async fn write_workspace_extension_layout_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        layout: &Value,
    ) -> Result<(), RepositoryError> {
        validate_workspace_extension_layout(layout)?;
        let updated = sqlx::query("UPDATE workspaces SET settings = jsonb_set(settings, ARRAY[$3], $1::jsonb, true), extensions_generation = extensions_generation + 1, updated_at = clock_timestamp() WHERE id = $2 AND deleted_at IS NULL AND jsonb_typeof(settings) = 'object'")
            .bind(layout)
            .bind(workspace_id)
            .bind(EXTENSION_LAYOUT_SETTING)
            .execute(&mut **transaction)
            .await?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::InvalidCode);
        }
        Ok(())
    }

    pub async fn update_workspace_extension_layout(
        &self,
        layout: Value,
    ) -> Result<(), RepositoryError> {
        validate_workspace_extension_layout(&layout)?;
        let mut transaction = self.pool.begin().await?;
        self.lock_workspace_settings_in_transaction(&mut transaction, self.workspace_id())
            .await?;
        self.write_workspace_extension_layout_in_transaction(
            &mut transaction,
            self.workspace_id(),
            &layout,
        )
        .await?;
        // commit_mutation writes the audit row, so it must run on the
        // re-contextualized copy to produce exactly one event.
        self.with_workspace_audit_action(
            "workspace.extension_layout.set",
            json!({"type":"workspace", "id": self.workspace_id()}),
            json!({"extension_layout": layout}),
        )
        .commit_mutation(transaction)
        .await
    }

    /// An installation's configuration editor, in any installation state:
    /// the management page draws it before the extension is enabled and while
    /// its configuration is invalid. It holds no capabilities and no
    /// configuration (its context carries the draft), and is `None` when the
    /// release declares none or the deployment or workspace contains the
    /// extension.
    pub async fn extension_configuration_editor(
        &self,
        extension_id: &str,
    ) -> Result<Option<ClientExtensionContribution>, RepositoryError> {
        let row: Option<(Uuid, Option<String>)> = sqlx::query_as(
            concat!("SELECT i.installed_release_id, d.revision FROM extension_installations i JOIN workspaces w ON w.id = i.workspace_id LEFT JOIN extension_dev_artifacts d ON d.installed_release_id = i.installed_release_id WHERE i.workspace_id = $1 AND i.extension_id = $2 AND ", crate::repository::workspace_admits_installation!(), ""),
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((installed_release_id, dev_revision)) = row else {
            return Ok(None);
        };
        if !extension_policy::allows(extension_id, installed_release_id) {
            return Ok(None);
        }
        let manifest = self.cached_release_manifest(installed_release_id).await?;
        let Some(contribution) = manifest
            .ui
            .iter()
            .find(|item| item.outlet == Some(UiOutlet::ExtensionConfiguration))
            .cloned()
        else {
            return Ok(None);
        };
        let rendering = manifest.rendering_mode(&contribution);
        if rendering != Some(RenderingMode::Native) {
            return Ok(None);
        }
        Ok(Some(ClientExtensionContribution {
            contribution_key: format!("{extension_id}:{}", contribution.id),
            display_order: 0,
            navigation_group: None,
            artifact_key: match &dev_revision {
                Some(revision) => Some(dev_artifact_key(installed_release_id, revision)),
                None => contribution
                    .artifact
                    .as_ref()
                    .map(|artifact| installed_artifact_key(installed_release_id, artifact)),
            },
            rendering,
            ui_kit: manifest
                .negotiated_ui_kit()
                .map(|version| version.to_string()),
            dev_revision,
            editor: None,
            extension_id: extension_id.to_owned(),
            extension_name: manifest.name.clone(),
            installed_release_id,
            configuration: json!({}),
            capabilities: Vec::new(),
            id: contribution.id,
            version: contribution.version,
            kind: contribution.kind,
            outlet: contribution.outlet,
            view: None,
            route: None,
            title: contribution.title,
            invoke: None,
            when: None,
            confirm: None,
            accepts: Vec::new(),
            placement: None,
            operation_scope: None,
            icon: None,
            translations: contribution.translations,
            cell: None,
        }))
    }

    /// Resolves an artifact only through an enabled declared client UI
    /// contribution. Callers never receive the storage key directly.
    pub async fn client_extension_contribution(
        &self,
        extension_id: &str,
        contribution_id: &str,
    ) -> Result<ClientExtensionContribution, RepositoryError> {
        self.unfiltered_client_contributions_of(Some(extension_id))
            .await?
            .into_iter()
            .find(|contribution| {
                contribution.extension_id == extension_id
                    && contribution.id == contribution_id
                    && extension_policy::allows(extension_id, contribution.installed_release_id)
            })
            .ok_or(RepositoryError::NotFound("enabled extension contribution"))
    }
}
