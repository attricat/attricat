//! Building, persisting and reading solution pack plans.

use super::*;

/// Reads a staged or existing object and checks it against its recorded
/// length and SHA-256. A missing or altered object fails integrity; an
/// unreachable store is unavailable.
pub(super) async fn verify_stored_object(
    object_store: &dyn ObjectStore,
    key: &str,
    byte_size: i64,
    sha256: &str,
) -> Result<(), RepositoryError> {
    let size = usize::try_from(byte_size)
        .map_err(|_| RepositoryError::SolutionPackAssetObjectIntegrityFailed)?;
    let stored = get_object_for_integrity(object_store, key, size)
        .await
        .map_err(|error| match error {
            ObjectStoreError::Unavailable
            | ObjectStoreError::UntrustedCertificate
            | ObjectStoreError::TimedOut(_)
            | ObjectStoreError::Operation(_) => {
                RepositoryError::SolutionPackAssetStorageUnavailable
            }
            ObjectStoreError::NotFound => RepositoryError::SolutionPackAssetObjectIntegrityFailed,
        })?;
    if object_matches(&stored, size, sha256) {
        Ok(())
    } else {
        Err(RepositoryError::SolutionPackAssetObjectIntegrityFailed)
    }
}

pub(super) fn installed_extension_snapshot(
    installed: InstalledExtensionRow,
) -> (String, InstalledExtensionSnapshot) {
    // Historical/synthetic requirement-only rows may not have a decodable
    // manifest. They can still satisfy the pre-existing version/configuration
    // requirement contract, but cannot prove a contribution declaration.
    let manifest = serde_json::from_value::<Manifest>(installed.manifest).ok();
    let contributions = manifest
        .as_ref()
        .map(|manifest| manifest_contributions(&installed.extension_id, manifest))
        .unwrap_or_default();
    let contribution_views = manifest
        .as_ref()
        .map(|manifest| manifest_contribution_views(&installed.extension_id, manifest))
        .unwrap_or_default();
    let policy_compatible =
        extension_policy::allows(&installed.extension_id, installed.installed_release_id);
    (
        installed.extension_id,
        InstalledExtensionSnapshot {
            installed_release_id: installed.installed_release_id,
            version: installed.version,
            state: installed.state,
            configuration: installed.configuration,
            policy_compatible,
            contributions,
            contribution_views,
            pending_install: false,
        },
    )
}

/// Planning view of an official release the plan would install.
pub(super) fn pending_extension_snapshot(
    release: &ResolvedExtensionRelease,
) -> InstalledExtensionSnapshot {
    InstalledExtensionSnapshot {
        installed_release_id: release.installed_release_id,
        version: release.manifest.version.clone(),
        state: ExtensionState::Disabled,
        configuration: release.configuration.clone(),
        policy_compatible: extension_policy::allows(
            &release.extension_id,
            release.installed_release_id,
        ),
        contributions: manifest_contributions(&release.extension_id, &release.manifest),
        contribution_views: manifest_contribution_views(&release.extension_id, &release.manifest),
        pending_install: true,
    }
}

/// Stable contribution keys mapped to the blueprint view each declares.
pub(super) fn manifest_contribution_views(
    extension_id: &str,
    manifest: &Manifest,
) -> std::collections::BTreeMap<String, Option<String>> {
    manifest
        .ui
        .iter()
        .map(|contribution| {
            (
                format!("{extension_id}:{}", contribution.id),
                contribution.view.map(|view| view.as_str().to_owned()),
            )
        })
        .collect()
}

/// Stable contribution keys mapped to their manifest-declared outlets.
pub(super) fn manifest_contributions(
    extension_id: &str,
    manifest: &Manifest,
) -> std::collections::BTreeMap<String, String> {
    manifest
        .ui
        .iter()
        .filter_map(|contribution| {
            contribution.outlet.as_ref().map(|outlet| {
                let outlet = serde_json::to_value(outlet)
                    .expect("UI outlet serialization cannot fail")
                    .as_str()
                    .expect("UI outlet serializes as a string")
                    .to_owned();
                (format!("{extension_id}:{}", contribution.id), outlet)
            })
        })
        .collect()
}

/// Pack contexts a sample record sets values in.
pub(super) fn sample_record_contexts(record: &SampleRecord) -> std::collections::BTreeSet<&str> {
    record
        .facts
        .iter()
        .filter_map(|fact| fact.context.as_deref())
        .chain(
            record
                .relationships
                .iter()
                .filter_map(|relationship| relationship.context.as_deref()),
        )
        .chain(
            record
                .files
                .iter()
                .filter_map(|value| value.context.as_deref()),
        )
        .collect()
}

pub(super) fn canonical_sample_input(
    pack: &ValidatedSolutionPack,
    record: &SampleRecord,
) -> (Value, String) {
    let explicit_attributes = explicit_fact_attribute_codes(record);
    let effective_defaults = pack
        .blueprint(&record.blueprint)
        .expect("validated blueprint exists")
        .effective_attributes()
        .iter()
        .filter_map(|attribute| {
            attribute
                .default_value
                .as_ref()
                .filter(|_| !explicit_attributes.contains(attribute.code.as_str()))
                .map(|value| serde_json::json!({"attribute":attribute.code,"value":value}))
        })
        .collect::<Vec<_>>();
    let canonical_input =
        serde_json::json!({"record":record,"effective_defaults":effective_defaults});
    let digest = canonical_json_sha256(&canonical_input).expect("sample record serializes");
    (canonical_input, digest)
}

pub(super) async fn workspace_planning_state(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<WorkspacePlanningState, RepositoryError> {
    let physical_codes = sqlx::query_scalar::<_, String>(
        "SELECT code FROM blueprints WHERE workspace_id = $1 AND code IS NOT NULL UNION SELECT code FROM attribute_contexts WHERE workspace_id = $1",
    )
    .bind(workspace_id)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    let (settings, catalog_epoch): (Value, i64) = sqlx::query_as(
        "SELECT settings, catalog_epoch FROM workspaces WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(workspace_id)
    .fetch_one(&mut **tx)
    .await?;
    let settings_object = settings.as_object();
    let navigation_value = settings_object
        .and_then(|settings| {
            settings.get(super::super::workspace_navigation::EXPLORE_NAVIGATION_SETTING)
        })
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let extension_layout = super::super::extensions::without_removed_outlets(
        settings_object
            .and_then(|settings| settings.get(super::super::extensions::EXTENSION_LAYOUT_SETTING))
            .cloned()
            .unwrap_or_else(empty_workspace_extension_layout),
    );
    let extension_layout_valid = settings_object.is_some()
        && super::super::extensions::validate_workspace_extension_layout(&extension_layout).is_ok();
    let (explore_navigation, explore_navigation_valid) = match settings_object.and_then(|_| {
        super::super::workspace_navigation::parse_stored_explore_navigation(navigation_value).ok()
    }) {
        Some(entries) => (
            entries
                .into_iter()
                .map(|entry| PlanningExploreNavigationEntry {
                    blueprint_code: entry.blueprint_code,
                    visible_to_role_codes: entry.visible_to_role_codes,
                    section: entry.section,
                })
                .collect(),
            true,
        ),
        None => (Vec::new(), false),
    };
    let role_codes = sqlx::query_scalar::<_, String>(
        "SELECT code FROM roles WHERE is_system OR workspace_id = $1 ORDER BY code",
    )
    .bind(workspace_id)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    let published_record_codes = sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT code FROM blueprints WHERE workspace_id = $1 AND kind = 'record' AND status = 'published' AND deleted_at IS NULL AND code IS NOT NULL ORDER BY code",
    )
    .bind(workspace_id)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    Ok(WorkspacePlanningState {
        physical_codes,
        explore_navigation,
        explore_navigation_valid,
        extension_layout,
        extension_layout_valid,
        role_codes,
        published_record_codes,
        catalog_epoch,
    })
}

/// The existing presentation assets a plan maps pack assets to, each
/// checked against its stored object.
pub(super) async fn existing_presentation_assets(
    tx: &mut Transaction<'_, Postgres>,
    object_store: &dyn ObjectStore,
    workspace_id: Uuid,
    requested: &[PresentationAssetMappingRequest],
) -> Result<std::collections::BTreeMap<String, ExistingPresentationAssetSnapshot>, RepositoryError>
{
    let mut existing_presentation_assets = std::collections::BTreeMap::new();
    for requested in requested {
        let existing = sqlx::query_as::<_, (Uuid, String, String, i64, String, String)>(
            "SELECT id,purpose,media_type,byte_size,sha256,object_key FROM presentation_assets WHERE workspace_id=$1 AND id=$2",
        )
        .bind(workspace_id)
        .bind(requested.id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| {
            RepositoryError::InvalidSolutionPackPlan(format!(
                "existing presentation asset '{}' was not found",
                requested.id
            ))
        })?;
        let expected_size = usize::try_from(existing.3).map_err(|_| {
            RepositoryError::InvalidSolutionPackPlan(
                "existing presentation asset size is invalid".into(),
            )
        })?;
        let object = get_object_for_integrity(object_store, &existing.5, expected_size)
            .await
            .map_err(|error| match error {
                ObjectStoreError::Unavailable
                | ObjectStoreError::UntrustedCertificate
                | ObjectStoreError::TimedOut(_)
                | ObjectStoreError::Operation(_) => {
                    RepositoryError::SolutionPackAssetStorageUnavailable
                }
                ObjectStoreError::NotFound => RepositoryError::InvalidSolutionPackPlan(format!(
                    "existing presentation asset '{}' object is missing",
                    requested.id
                )),
            })?;
        if !usize::try_from(existing.3).is_ok_and(|size| object_matches(&object, size, &existing.4))
        {
            return Err(RepositoryError::InvalidSolutionPackPlan(format!(
                "existing presentation asset '{}' object integrity failed",
                requested.id
            )));
        }
        existing_presentation_assets.insert(
            requested.key.clone(),
            ExistingPresentationAssetSnapshot {
                id: existing.0,
                purpose: existing.1,
                media_type: existing.2,
                byte_size: existing.3,
                sha256: existing.4,
            },
        );
    }
    Ok(existing_presentation_assets)
}

/// The installed extensions a pack requires, plus the official releases the
/// plan would install for the missing ones, and those releases.
pub(super) async fn planned_extension_snapshots<'r>(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    pack: &ValidatedSolutionPack,
    official_extensions: &'r [ResolvedExtensionRelease],
) -> Result<
    (
        std::collections::BTreeMap<String, InstalledExtensionSnapshot>,
        Vec<&'r ResolvedExtensionRelease>,
    ),
    RepositoryError,
> {
    // Extensions a blueprint view lists are read too, so the plan can warn
    // about a listed contribution that targets another view.
    let extension_ids = pack
        .manifest()
        .extensions
        .iter()
        .map(|requirement| requirement.id.clone())
        .chain(
            pack.manifest()
                .resources
                .blueprints
                .iter()
                .filter_map(|resource| pack.blueprint(&resource.key))
                .flat_map(|blueprint| {
                    blueprint.view_extensions().iter().filter_map(|(_, entry)| {
                        attricat_blueprint::view_extension_key(entry).map(|(id, _)| id.to_owned())
                    })
                }),
        )
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut installed_extensions: std::collections::BTreeMap<_, _> = if extension_ids.is_empty() {
        Default::default()
    } else {
        sqlx::query_as::<_, InstalledExtensionRow>(
            "SELECT i.extension_id, i.installed_release_id, r.version, i.state, i.configuration, r.manifest FROM extension_installations i JOIN installed_extension_releases r ON r.id = i.installed_release_id AND r.workspace_id = i.workspace_id WHERE i.workspace_id = $1 AND i.extension_id = ANY($2) ORDER BY i.extension_id",
        )
        .bind(workspace_id)
        .bind(&extension_ids)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(installed_extension_snapshot)
        .collect()
    };
    let official_extensions = official_extensions
        .iter()
        .filter(|release| !installed_extensions.contains_key(&release.extension_id))
        .collect::<Vec<_>>();
    for release in &official_extensions {
        installed_extensions.insert(
            release.extension_id.clone(),
            pending_extension_snapshot(release),
        );
    }
    Ok((installed_extensions, official_extensions))
}

/// The latest published revision of a blueprint code, with the canonical
/// definition hash used to compare it with a pack definition.
pub(super) async fn latest_published_blueprint(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    code: &str,
) -> Result<Option<ExistingBlueprintSnapshot>, RepositoryError> {
    let Some(existing) = sqlx::query_as::<_, (Uuid, String, i64, String, String, String)>(
        "SELECT id,code,version,kind,definition_hash,definition FROM blueprints WHERE workspace_id=$1 AND code=$2 AND status='published' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1",
    )
    .bind(workspace_id)
    .bind(code)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    let compiled = crate::blueprint_resolver::compile_definition(tx, workspace_id, &existing.5)
        .await
        .map_err(|error| {
            RepositoryError::InvalidSolutionPackPlan(format!(
                "existing blueprint '{code}' is not valid: {error}"
            ))
        })?;
    if compiled.code != existing.1
        || compiled.kind.as_str() != existing.3
        || compiled.raw_definition_hash != existing.4
    {
        return Err(RepositoryError::InvalidSolutionPackPlan(format!(
            "existing blueprint '{code}' does not match its stored definition evidence"
        )));
    }
    let canonical_definition_hash = attricat_blueprint::canonical_definition_hash(&existing.5)
        .ok_or_else(|| {
            RepositoryError::InvalidSolutionPackPlan(format!(
                "existing blueprint '{code}' cannot be canonicalized"
            ))
        })?;
    Ok(Some(ExistingBlueprintSnapshot {
        id: existing.0,
        code: existing.1,
        version: existing.2,
        kind: existing.3,
        canonical_definition_hash,
        definition_hash: existing.4,
    }))
}

pub(super) async fn existing_publication_channel(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    context_id: Uuid,
) -> Result<Option<ExistingPublicationChannel>, RepositoryError> {
    Ok(sqlx::query_as::<_, (bool, Vec<String>, bool)>(
        "SELECT enabled,required_rule_codes,require_valid_record FROM publication_channels WHERE workspace_id=$1 AND context_id=$2",
    )
    .bind(workspace_id)
    .bind(context_id)
    .fetch_optional(&mut **tx)
    .await?
    .map(
        |(enabled, required_rule_codes, require_valid_record)| ExistingPublicationChannel {
            enabled,
            required_rule_codes,
            require_valid_record,
        },
    ))
}

/// Workspace contexts selected by id or by code, with their channels.
pub(super) async fn existing_contexts(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    ids: &[Uuid],
    codes: &[&str],
) -> Result<Vec<ExistingContextSnapshot>, RepositoryError> {
    Ok(sqlx::query_as::<_, ExistingContextRow>(
        "SELECT c.id,c.code,p.enabled AS channel_enabled,p.required_rule_codes,p.require_valid_record FROM attribute_contexts c LEFT JOIN publication_channels p ON p.workspace_id=c.workspace_id AND p.context_id=c.id WHERE c.workspace_id=$1 AND (c.id=ANY($2) OR c.code=ANY($3))",
    )
    .bind(workspace_id)
    .bind(ids)
    .bind(codes)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .map(ExistingContextRow::into_snapshot)
    .collect())
}

pub(super) fn materialize_plan(
    identity: (Uuid, Uuid),
    pack: &ValidatedSolutionPack,
    prefix: &str,
    // How the blueprints are published and whether samples are included.
    choices: (BlueprintPublication, bool),
    timestamps: (DateTime<Utc>, DateTime<Utc>),
    source: SolutionPackPlanSource<'_>,
    draft: &SolutionPackPlanDraft,
) -> SolutionPackPlan {
    let (id, workspace_id) = identity;
    let (publication, include_sample_data) = choices;
    let (created_at, expires_at) = timestamps;
    let manifest = pack.manifest();
    let mappings = draft
        .mappings
        .iter()
        .enumerate()
        .map(|(position, mapping)| SolutionPackPlanMapping {
            position: position as i64,
            resource_kind: mapping.resource_kind,
            logical_key: mapping.logical_key.clone(),
            target_id: mapping.target_id,
            target_code: mapping.target_code.clone(),
            target_version: mapping.target_version,
            mapping_kind: mapping.mapping_kind,
            snapshot: (mapping.mapping_kind == MappingKind::Existing)
                .then(|| mapping.snapshot.clone()),
        })
        .collect();
    let actions = draft
        .actions
        .iter()
        .enumerate()
        .map(|(position, action)| SolutionPackPlanAction {
            position: position as i64,
            resource_kind: action.resource_kind,
            logical_key: action.logical_key.clone(),
            action: action.action,
            reason_code: action.reason_code.to_owned(),
            summary: action.summary.clone(),
            preconditions: action.preconditions.clone(),
        })
        .collect::<Vec<_>>();
    let conflicts = conflict_summaries(&actions);
    let extension_requirements = draft
        .extension_requirements
        .iter()
        .enumerate()
        .map(
            |(position, requirement)| SolutionPackPlanExtensionRequirement {
                position: position as i64,
                logical_key: requirement.logical_key.clone(),
                extension_id: requirement.extension_id.clone(),
                version_requirement: requirement.version_requirement.clone(),
                required: requirement.required,
                configuration_template_path: requirement.configuration_template_path.clone(),
                configuration_template_sha256: requirement.configuration_template_sha256.clone(),
                status: requirement.status,
                reason_code: requirement.reason_code.to_owned(),
                installed_release_id: requirement.installed_release_id,
                installed_version: requirement.installed_version.clone(),
                installed_state: requirement
                    .installed_state
                    .map(|state| state.as_str().to_owned()),
                configuration_matches: requirement.configuration_matches,
                install: None,
            },
        )
        .collect();
    SolutionPackPlan {
        id,
        workspace_id,
        source_kind: source.kind().as_str().to_owned(),
        source_metadata: source.metadata(),
        archive_sha256: pack.archive_sha256().to_owned(),
        manifest_version: i64::from(manifest.manifest_version),
        pack_id: manifest.id.clone(),
        pack_name: manifest.name.clone(),
        pack_version: manifest.version.clone(),
        pack_description: manifest.description.clone(),
        host_api: manifest.attricat.host_api.clone(),
        prefix: prefix.to_owned(),
        blueprint_publication: publication,
        ready: draft.ready,
        sample_data_selected: include_sample_data,
        sample_declaration_sha256: include_sample_data.then(|| {
            pack.sample_data()
                .expect("selected sample exists")
                .canonical_sha256
                .clone()
        }),
        sample_record_count: if include_sample_data {
            pack.sample_data()
                .expect("selected sample exists")
                .declaration
                .records
                .len() as i32
        } else {
            0
        },
        sample_automation_warning: include_sample_data
            .then(|| crate::solution_pack_sample_data::SAMPLE_AUTOMATION_WARNING.to_owned()),
        readme_markdown: pack.guidance().readme_markdown.clone(),
        release_notes_markdown: pack.guidance().release_notes_markdown.clone(),
        setup_checklist: pack.guidance().setup_checklist.as_ref().map(|checklist| {
            serde_json::to_value(checklist).expect("validated checklist serializes")
        }),
        created_at,
        expires_at,
        mappings,
        actions,
        conflicts,
        extension_requirements,
        checks: pack
            .checks()
            .iter()
            .enumerate()
            .map(|(position, check)| SolutionPackCheckSummary {
                position: position as i64,
                key: check.key.clone(),
                title: check.title.clone(),
                predicate_type: check.predicate.predicate_type().to_owned(),
            })
            .collect(),
    }
}

pub(super) fn conflict_summaries(
    actions: &[SolutionPackPlanAction],
) -> Vec<SolutionPackPlanConflict> {
    actions
        .iter()
        .filter(|action| {
            matches!(
                action.action,
                PlanActionKind::Conflict | PlanActionKind::Blocked
            )
        })
        .map(|action| SolutionPackPlanConflict {
            position: action.position,
            resource_kind: action.resource_kind,
            logical_key: action.logical_key.clone(),
            action: action.action,
            reason_code: action.reason_code.clone(),
        })
        .collect()
}

pub(super) async fn insert_plan_rows(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
    draft: &SolutionPackPlanDraft,
) -> Result<(), RepositoryError> {
    for (position, mapping) in draft.mappings.iter().enumerate() {
        sqlx::query("INSERT INTO solution_pack_plan_mappings (plan_id, workspace_id, position, resource_kind, logical_key, target_id, target_code, target_version, mapping_kind, snapshot) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(position as i64)
            .bind(mapping.resource_kind.as_str())
            .bind(&mapping.logical_key)
            .bind(mapping.target_id)
            .bind(&mapping.target_code)
            .bind(mapping.target_version)
            .bind(mapping.mapping_kind.as_str())
            .bind(&mapping.snapshot)
            .execute(&mut **tx)
            .await?;
    }
    for (position, action) in draft.actions.iter().enumerate() {
        sqlx::query("INSERT INTO solution_pack_plan_actions (plan_id, workspace_id, position, resource_kind, logical_key, action, reason_code, summary, normalized_payload, preconditions) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(position as i64)
            .bind(action.resource_kind.as_str())
            .bind(&action.logical_key)
            .bind(action.action.as_str())
            .bind(action.reason_code)
            .bind(&action.summary)
            .bind(&action.normalized_payload)
            .bind(&action.preconditions)
            .execute(&mut **tx)
            .await?;
    }
    for (position, requirement) in draft.extension_requirements.iter().enumerate() {
        sqlx::query("INSERT INTO solution_pack_plan_extension_requirements (plan_id, workspace_id, position, logical_key, extension_id, version_requirement, required, configuration_template_path, configuration_template_sha256, status, reason_code, installed_release_id, installed_version, installed_state, configuration_matches, evaluation_template) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(position as i64)
            .bind(&requirement.logical_key)
            .bind(&requirement.extension_id)
            .bind(&requirement.version_requirement)
            .bind(requirement.required)
            .bind(&requirement.configuration_template_path)
            .bind(&requirement.configuration_template_sha256)
            .bind(requirement.status.as_str())
            .bind(requirement.reason_code)
            .bind(requirement.installed_release_id)
            .bind(&requirement.installed_version)
            .bind(requirement.installed_state.map(ExtensionState::as_str))
            .bind(requirement.configuration_matches)
            .bind(&requirement.evaluation_template)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// The reviewable summary of an official release a plan installs.
pub(super) fn extension_install_summary(release: &ResolvedExtensionRelease) -> Value {
    serde_json::json!({
        "version": release.manifest.version,
        "repository": release.release.source,
        "tag_name": release.release.tag_name,
        "grants": extension_install_grants(release),
    })
}

pub(super) fn extension_install_grants(release: &ResolvedExtensionRelease) -> Value {
    super::super::required_extension_grants(&release.manifest)
        .into_iter()
        .map(|(kind, id)| serde_json::json!({"kind": kind, "id": id}))
        .collect()
}

/// Pins the official release of every requirement the plan installs, in the
/// dependency order apply installs them.
pub(super) async fn insert_extension_installs(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
    draft: &SolutionPackPlanDraft,
    official_extensions: &[&ResolvedExtensionRelease],
) -> Result<(), RepositoryError> {
    let mut position = 0_i64;
    for release in official_extensions {
        let Some(requirement) = draft
            .extension_requirements
            .iter()
            .find(|requirement| requirement.extension_id == release.extension_id)
            .filter(|requirement| requirement.status == RequirementStatus::Install)
        else {
            continue;
        };
        // The template resolved against this plan's blueprint mappings.
        release
            .manifest
            .validate_configuration(&requirement.evaluation_template)
            .map_err(|error| {
                RepositoryError::InvalidSolutionPackPlan(format!(
                    "extension requirement '{}' configuration template is not a valid configuration: {error}",
                    requirement.logical_key
                ))
            })?;
        sqlx::query("INSERT INTO solution_pack_plan_extension_releases (plan_id,workspace_id,position,logical_key,extension_id,version,installed_release_id,repository,release_id,tag_name,asset_id,asset_name,download_url,archive_sha256,manifest_sha256,configuration,required_grants) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(position)
            .bind(&requirement.logical_key)
            .bind(&release.extension_id)
            .bind(&release.manifest.version)
            .bind(release.installed_release_id)
            .bind(&release.release.source)
            .bind(release.release.release_id as i64)
            .bind(&release.release.tag_name)
            .bind(release.release.asset.id as i64)
            .bind(&release.release.asset.name)
            .bind(&release.release.asset.download_url)
            .bind(&release.archive_sha256)
            .bind(&release.manifest_sha256)
            .bind(&requirement.evaluation_template)
            .bind(extension_install_grants(release))
            .execute(&mut **tx)
            .await?;
        position += 1;
    }
    Ok(())
}

/// Stores the digest of a plan's persisted evidence once its rows are written.
pub(super) async fn seal_plan_resource_evidence(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
) -> Result<(), RepositoryError> {
    let evidence_sha256 = plan_resource_evidence_sha256(tx, workspace_id, plan_id).await?;
    sqlx::query(
        "UPDATE solution_pack_plans SET resource_evidence_sha256=$3 WHERE workspace_id=$1 AND id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .bind(evidence_sha256)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Digest of every persisted plan row apply trusts: the header, mappings,
/// private actions, staged asset objects, extension requirements and pinned
/// releases, and the selected sample evidence and staged sample files. Every
/// section is always present, empty when the plan has none.
pub(super) async fn plan_resource_evidence_sha256(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
) -> Result<String, RepositoryError> {
    let header: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('plan_id',id,'workspace_id',workspace_id,'archive_sha256',archive_sha256,'pack_id',pack_id,'pack_version',pack_version,'prefix',prefix,'blueprint_publication',blueprint_publication,'ready',ready,'sample_data_selected',sample_data_selected,'sample_declaration_sha256',sample_declaration_sha256,'sample_record_count',sample_record_count,'sample_automation_warning',sample_automation_warning) FROM solution_pack_plans WHERE workspace_id=$1 AND id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_one(&mut **tx)
    .await?;
    let mappings = sqlx::query_as::<_, PlanEvidenceMapping>(
        AssertSqlSafe(format!("SELECT {PLAN_MAPPING_COLUMNS},snapshot FROM solution_pack_plan_mappings WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position")),
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(&mut **tx)
    .await?;
    let actions = sqlx::query_as::<_, PlanEvidenceAction>(
        "SELECT position,resource_kind,logical_key,action,reason_code,summary,normalized_payload,preconditions FROM solution_pack_plan_actions WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(&mut **tx)
    .await?;
    let asset_objects = sqlx::query_as::<_, PlanEvidenceAssetObject>(
        "SELECT logical_key,target_id,object_key,media_type,byte_size,sha256 FROM solution_pack_plan_asset_objects WHERE workspace_id=$1 AND plan_id=$2 ORDER BY logical_key",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(&mut **tx)
    .await?;
    let extension_requirements = sqlx::query_as::<_, PlanEvidenceExtensionRequirement>(
        "SELECT position,logical_key,extension_id,version_requirement,required,configuration_template_path,configuration_template_sha256,status,reason_code,installed_release_id,installed_version,installed_state,configuration_matches,evaluation_template FROM solution_pack_plan_extension_requirements WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(&mut **tx)
    .await?;
    let installs = sqlx::query_as::<_, PlanEvidenceExtensionInstall>(
        "SELECT position,logical_key,extension_id,version,installed_release_id,repository,release_id,tag_name,asset_id,asset_name,download_url,archive_sha256,manifest_sha256,configuration,required_grants FROM solution_pack_plan_extension_releases WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(&mut **tx)
    .await?;
    let sample_records: Value = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_object('position',position,'logical_key',logical_key,'target_id',target_id,'blueprint_logical_key',blueprint_logical_key,'blueprint_id',blueprint_id,'blueprint_version',blueprint_version,'canonical_declaration_sha256',canonical_declaration_sha256,'scalar_count',scalar_count,'relationship_target_count',relationship_target_count) ORDER BY position),'[]'::jsonb) FROM solution_pack_plan_sample_evidence WHERE workspace_id=$1 AND plan_id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_one(&mut **tx)
    .await?;
    let sample_files: Value = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_object('path',path,'file_id',file_id,'object_key',object_key,'filename',filename,'media_type',media_type,'byte_size',byte_size,'sha256',sha256) ORDER BY path),'[]'::jsonb) FROM solution_pack_plan_sample_files WHERE workspace_id=$1 AND plan_id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_one(&mut **tx)
    .await?;
    canonical_json_sha256(&(
        header,
        mappings,
        actions,
        asset_objects,
        extension_requirements,
        installs,
        sample_records,
        sample_files,
    ))
    .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))
}

pub(super) async fn insert_plan_checks(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
    checks: &[SolutionPackCheckDefinition],
) -> Result<(), RepositoryError> {
    for (position, check) in checks.iter().enumerate() {
        sqlx::query("INSERT INTO solution_pack_plan_check_definitions (plan_id,workspace_id,position,check_key,title,predicate) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(position as i64)
            .bind(&check.key)
            .bind(&check.title)
            .bind(serde_json::to_value(&check.predicate).map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

pub(super) async fn load_plan_check_summaries(
    pool: &sqlx::PgPool,
    workspace_id: Uuid,
    plan_id: Uuid,
) -> Result<Vec<SolutionPackCheckSummary>, RepositoryError> {
    let rows = sqlx::query_as::<_, (i64, String, String, Value)>(
        "SELECT position,check_key,title,predicate FROM solution_pack_plan_check_definitions WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(position, key, title, predicate)| {
            let predicate: SolutionPackCheckPredicate =
                serde_json::from_value(predicate).map_err(|_| {
                    RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted check predicate".into(),
                    )
                })?;
            Ok(SolutionPackCheckSummary {
                position,
                key,
                title,
                predicate_type: predicate.predicate_type().to_owned(),
            })
        })
        .collect()
}

impl AttricatRepository {
    /// Collects workspace facts for seed resources and resolves prerequisite
    /// seeds. A reused blueprint is offered to the planner exactly like an
    /// explicit mapping, so only an exact definition match is reused.
    pub(super) async fn seed_workspace_snapshot(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        pack: &ValidatedSolutionPack,
        prefix: &str,
        context_mappings: &[ContextMappingRequest],
        existing_blueprints: &mut std::collections::BTreeMap<String, ExistingBlueprintSnapshot>,
    ) -> Result<SeedWorkspaceSnapshot, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut seed = SeedWorkspaceSnapshot::default();
        let requested_codes = context_mappings
            .iter()
            .map(|requested| requested.code.as_str())
            .collect::<Vec<_>>();
        let mut found = existing_contexts(tx, workspace_id, &[], &requested_codes)
            .await?
            .into_iter()
            .map(|context| (context.code.clone(), context))
            .collect::<std::collections::HashMap<_, _>>();
        for requested in context_mappings {
            let context = found.remove(&requested.code).ok_or_else(|| {
                RepositoryError::InvalidSolutionPackPlan(format!(
                    "existing context '{}' was not found",
                    requested.code
                ))
            })?;
            seed.existing_contexts
                .insert(requested.key.clone(), context);
        }
        // A code the planner would reject cannot name an existing resource.
        let codes = |resources: &[crate::solution_packs::SolutionPackResource]| {
            resources
                .iter()
                .filter_map(|resource| physical_code(prefix, &resource.key).ok())
                .collect::<Vec<_>>()
        };
        seed.rule_codes = sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT code FROM rules WHERE workspace_id=$1 AND code=ANY($2)",
        )
        .bind(workspace_id)
        .bind(codes(&pack.manifest().resources.rules))
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
        seed.workflow_codes = sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT code FROM workflows WHERE workspace_id=$1 AND code=ANY($2)",
        )
        .bind(workspace_id)
        .bind(codes(&pack.manifest().resources.workflows))
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();

        for prerequisite in &pack.manifest().prerequisites {
            let requirement = prerequisite_version_req(prerequisite);
            let candidates = sqlx::query_as::<_, (Uuid, String)>(
                "SELECT id,pack_version FROM solution_pack_applications WHERE workspace_id=$1 AND pack_id=$2 AND state='completed' ORDER BY completed_at DESC,id",
            )
            .bind(workspace_id)
            .bind(&prerequisite.id)
            .fetch_all(&mut **tx)
            .await?;
            let selected = candidates
                .iter()
                .filter_map(|(id, version)| {
                    semver::Version::parse(version)
                        .ok()
                        .filter(|parsed| requirement.matches(parsed))
                        .map(|parsed| (parsed, *id, version.clone()))
                })
                .max_by(|left, right| left.0.cmp_precedence(&right.0));
            let resolution = match selected {
                Some((_, application_id, pack_version)) => PrerequisiteResolution::Satisfied {
                    application_id,
                    pack_version,
                },
                None if candidates.is_empty() => PrerequisiteResolution::Missing,
                None => {
                    let mut versions = candidates
                        .into_iter()
                        .map(|(_, version)| version)
                        .collect::<Vec<_>>();
                    versions.sort();
                    versions.dedup();
                    PrerequisiteResolution::Incompatible { versions }
                }
            };
            if let PrerequisiteResolution::Satisfied { application_id, .. } = &resolution {
                for (resource, reuse) in reused_blueprints(pack)
                    .filter(|(_, reuse)| reuse.prerequisite == prerequisite.key)
                {
                    // The prerequisite's own record of the blueprint it created
                    // or reused under that logical key.
                    let installed = sqlx::query_as::<_, (Uuid, String)>(
                        "SELECT target_id,target_code FROM solution_pack_application_steps WHERE workspace_id=$1 AND application_id=$2 AND resource_kind='blueprint' AND logical_key=$3 AND state='completed'",
                    )
                    .bind(workspace_id)
                    .bind(application_id)
                    .bind(&reuse.blueprint)
                    .fetch_optional(&mut **tx)
                    .await?;
                    let Some((target_id, target_code)) = installed else {
                        continue;
                    };
                    if let Some(existing) =
                        latest_published_blueprint(tx, workspace_id, &target_code).await?
                        && existing.id == target_id
                    {
                        existing_blueprints.insert(resource.key.clone(), existing);
                    }
                }
            }
            seed.prerequisites
                .insert(prerequisite.key.clone(), resolution);
        }
        Ok(seed)
    }

    pub async fn create_solution_pack_plan(
        &self,
        pack: &ValidatedSolutionPack,
        request: CreateSolutionPackPlanRequest<'_>,
        object_store: &dyn ObjectStore,
    ) -> Result<SolutionPackPlan, RepositoryError> {
        let CreateSolutionPackPlanRequest {
            prefix,
            publication,
            blueprint_mappings: requested_mappings,
            asset_mappings: requested_asset_mappings,
            context_mappings: requested_context_mappings,
            include_sample_data,
            official_extensions,
            source,
        } = request;
        if include_sample_data && pack.sample_data().is_none() {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "--include-sample-data was supplied but the pack has no sample-data resource"
                    .into(),
            ));
        }
        if include_sample_data && publication != BlueprintPublication::Publish {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "sample data requires --blueprint-publication publish".into(),
            ));
        }
        self.reconcile_solution_pack_asset_cleanup(object_store)
            .await?;
        self.cleanup_solution_pack_sample_staging().await?;
        validate_blueprint_mapping_requests(pack, requested_mappings)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
        validate_presentation_asset_mapping_requests(pack, requested_asset_mappings)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
        validate_context_mapping_requests(pack, requested_context_mappings)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
        let workspace_id = self.workspace_id.0;
        // Bundled sample files reach object storage before the plan transaction,
        // each under an ordinary upload intent, so no transaction stays open
        // during object I/O and an abandoned upload is reaped.
        let staged_sample_files = if include_sample_data {
            self.stage_solution_pack_sample_files(pack, object_store)
                .await?
        } else {
            Vec::new()
        };
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&mut *tx)
            .await?;
        let WorkspacePlanningState {
            physical_codes,
            explore_navigation,
            explore_navigation_valid,
            extension_layout,
            extension_layout_valid,
            role_codes,
            published_record_codes,
            catalog_epoch,
        } = workspace_planning_state(&mut tx, workspace_id).await?;
        let mut existing_blueprints = std::collections::BTreeMap::new();
        for requested in requested_mappings {
            let existing = latest_published_blueprint(&mut tx, workspace_id, &requested.code)
                .await?
                .ok_or_else(|| {
                    RepositoryError::InvalidSolutionPackPlan(format!(
                        "existing published blueprint '{}' was not found",
                        requested.code
                    ))
                })?;
            existing_blueprints.insert(requested.key.clone(), existing);
        }
        let existing_presentation_assets = existing_presentation_assets(
            &mut tx,
            object_store,
            workspace_id,
            requested_asset_mappings,
        )
        .await?;
        // An extension installed since resolution is evaluated as installed.
        let (installed_extensions, official_extensions) =
            planned_extension_snapshots(&mut tx, workspace_id, pack, official_extensions).await?;
        let seed = self
            .seed_workspace_snapshot(
                &mut tx,
                pack,
                prefix,
                requested_context_mappings,
                &mut existing_blueprints,
            )
            .await?;
        let mut draft = build_solution_pack_plan(
            pack,
            prefix,
            publication,
            &PlanningWorkspaceSnapshot {
                workspace_id,
                catalog_epoch,
                physical_codes,
                existing_blueprints,
                existing_presentation_assets,
                installed_extensions,
                explore_navigation,
                explore_navigation_valid,
                extension_layout,
                extension_layout_valid,
                role_codes,
                published_record_codes,
                seed,
            },
        )
        .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
        draft.ready = draft.is_applicable();

        if include_sample_data {
            let sample = pack.sample_data().expect("selected sample exists");
            for record_index in &sample.target_first_order {
                let record = &sample.declaration.records[*record_index];
                let blueprint_mapping = draft
                    .mappings
                    .iter()
                    .find(|mapping| mapping.logical_key == record.blueprint)
                    .ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(format!(
                            "sample record '{}' blueprint mapping is missing",
                            record.key
                        ))
                    })?;
                let blueprint_action = draft
                    .actions
                    .iter()
                    .find(|action| action.logical_key == record.blueprint)
                    .ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(format!(
                            "sample record '{}' blueprint action is missing",
                            record.key
                        ))
                    })?;
                let blueprint_version = blueprint_mapping.target_version.ok_or_else(|| {
                    RepositoryError::InvalidSolutionPackPlan(format!(
                        "sample record '{}' requires an exact blueprint revision",
                        record.key
                    ))
                })?;
                if !blueprint_action.action.provides_target() {
                    return Err(RepositoryError::InvalidSolutionPackPlan(format!(
                        "sample record '{}' requires a published mapped or created blueprint",
                        record.key
                    )));
                }
                for context in sample_record_contexts(record) {
                    if !draft.actions.iter().any(|action| {
                        action.resource_kind == PlanResourceKind::Context
                            && action.logical_key == context
                            && action.action.provides_target()
                    }) {
                        return Err(RepositoryError::InvalidSolutionPackPlan(format!(
                            "sample record '{}' requires context '{context}' to be created or mapped",
                            record.key
                        )));
                    }
                }
                let (_, current_digest) = canonical_sample_input(pack, record);
                draft.mappings.push(PlannedMapping {
                    resource_kind: PlanResourceKind::SampleRecord,
                    logical_key: record.key.clone(),
                    target_id: Uuid::new_v4(),
                    target_code: "sample_record".to_owned(),
                    target_version: None,
                    mapping_kind: MappingKind::Create,
                    snapshot: serde_json::json!({"blueprint_id":blueprint_mapping.target_id,"blueprint_version":blueprint_version,"canonical_declaration_sha256":current_digest}),
                });
                draft.actions.push(PlannedAction {
                    resource_kind: PlanResourceKind::SampleRecord,
                    logical_key: record.key.clone(),
                    action: PlanActionKind::Create,
                    reason_code: "sample_selected",
                    summary: serde_json::json!({"blueprint":record.blueprint,"scalar_count":record.facts.len(),"relationship_target_count":record.relationships.iter().map(|relationship| relationship.targets.len()).sum::<usize>(),"warning":crate::solution_pack_sample_data::SAMPLE_AUTOMATION_WARNING}),
                    normalized_payload: Some(serde_json::json!({"private_staging":true})),
                    preconditions: serde_json::json!([{"kind":"target_absent","resource_kind":"sample_record","code":"sample_record"}]),
                });
            }
        }
        let id = Uuid::new_v4();
        let created_at = Utc::now();
        let expires_at = created_at + Duration::hours(SOLUTION_PACK_PLAN_EXPIRY_HOURS);
        let actor_user_id = self
            .audit_context
            .as_ref()
            .and_then(|context| context.actor_user_id);
        let actor_token_id = self
            .audit_context
            .as_ref()
            .and_then(|context| context.actor_token_id);
        let manifest = pack.manifest();
        let asset_creates = draft
            .mappings
            .iter()
            .filter(|mapping| {
                mapping.resource_kind == PlanResourceKind::PresentationAsset
                    && mapping.mapping_kind == MappingKind::Create
                    && draft.actions.iter().any(|action| {
                        action.logical_key == mapping.logical_key
                            && action.action == PlanActionKind::Create
                    })
            })
            .collect::<Vec<_>>();
        let initial_ready = draft.ready && asset_creates.is_empty();
        let mut plan = materialize_plan(
            (id, workspace_id),
            pack,
            prefix,
            (publication, include_sample_data),
            (created_at, expires_at),
            source,
            &draft,
        );
        for requirement in &mut plan.extension_requirements {
            if requirement.status == RequirementStatus::Install {
                requirement.install = official_extensions
                    .iter()
                    .find(|release| release.extension_id == requirement.extension_id)
                    .map(|release| extension_install_summary(release));
            }
        }
        let response_size = serde_json::to_vec(&plan)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?
            .len();
        if response_size > MAX_SOLUTION_PACK_PLAN_RESPONSE_BYTES {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "solution-pack plan summary exceeds the size limit".to_owned(),
            ));
        }
        sqlx::query(
            "INSERT INTO solution_pack_plans (id, workspace_id, actor_user_id, actor_token_id, source_kind, source_metadata, archive_sha256, manifest_version, pack_id, pack_name, pack_version, pack_description, host_api, prefix, blueprint_publication, ready, created_at, expires_at, readme_markdown, release_notes_markdown, setup_checklist, sample_data_selected, sample_declaration_sha256, sample_record_count, sample_automation_warning) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25)",
        )
        .bind(id)
        .bind(workspace_id)
        .bind(actor_user_id)
        .bind(actor_token_id)
        .bind(source.kind().as_str())
        .bind(source.metadata())
        .bind(pack.archive_sha256())
        .bind(i64::from(manifest.manifest_version))
        .bind(&manifest.id)
        .bind(&manifest.name)
        .bind(&manifest.version)
        .bind(&manifest.description)
        .bind(&manifest.attricat.host_api)
        .bind(prefix)
        .bind(publication.as_str())
        .bind(initial_ready)
        .bind(created_at)
        .bind(expires_at)
        .bind(&pack.guidance().readme_markdown)
        .bind(&pack.guidance().release_notes_markdown)
        .bind(
            pack.guidance()
                .setup_checklist
                .as_ref()
                .map(serde_json::to_value)
                .transpose()
                .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?,
        )
        .bind(include_sample_data)
        .bind(include_sample_data.then(|| pack.sample_data().expect("selected sample exists").canonical_sha256.clone()))
        .bind(if include_sample_data { pack.sample_data().expect("selected sample exists").declaration.records.len() as i32 } else { 0 })
        .bind(include_sample_data.then_some(crate::solution_pack_sample_data::SAMPLE_AUTOMATION_WARNING))
        .execute(&mut *tx)
        .await?;
        if include_sample_data {
            insert_plan_sample_staging(
                &mut tx,
                workspace_id,
                id,
                pack,
                &draft,
                &staged_sample_files,
                expires_at,
            )
            .await?;
        }
        insert_plan_rows(&mut tx, workspace_id, id, &draft).await?;
        insert_extension_installs(&mut tx, workspace_id, id, &draft, &official_extensions).await?;
        if !asset_creates.is_empty() {
            let assets: Vec<_> = asset_creates
                .iter()
                .map(|mapping| {
                    (
                        mapping,
                        pack.presentation_asset(&mapping.logical_key)
                            .expect("create asset was validated"),
                    )
                })
                .collect();
            sqlx::query("INSERT INTO solution_pack_plan_asset_objects (plan_id,workspace_id,logical_key,target_id,object_key,media_type,byte_size,sha256,state) SELECT $1,$2,a.logical_key,a.target_id,a.object_key,a.media_type,a.byte_size,a.sha256,'uploading' FROM unnest($3::text[],$4::uuid[],$5::text[],$6::text[],$7::bigint[],$8::text[]) WITH ORDINALITY AS a(logical_key,target_id,object_key,media_type,byte_size,sha256,position) ORDER BY a.position")
                .bind(id)
                .bind(workspace_id)
                .bind(assets.iter().map(|(mapping, _)| mapping.logical_key.as_str()).collect::<Vec<_>>())
                .bind(assets.iter().map(|(mapping, _)| mapping.target_id).collect::<Vec<_>>())
                .bind(
                    assets
                        .iter()
                        .map(|(mapping, _)| presentation_asset_object_key(workspace_id, id, mapping.target_id))
                        .collect::<Vec<_>>(),
                )
                .bind(assets.iter().map(|(_, asset)| asset.media_type.as_str()).collect::<Vec<_>>())
                .bind(assets.iter().map(|(_, asset)| asset.stored_bytes.len() as i64).collect::<Vec<_>>())
                .bind(assets.iter().map(|(_, asset)| asset.stored_sha256.as_str()).collect::<Vec<_>>())
                .execute(&mut *tx)
                .await?;
        }
        seal_plan_resource_evidence(&mut tx, workspace_id, id).await?;
        insert_plan_checks(&mut tx, workspace_id, id, pack.checks()).await?;
        let mut audit_repository = self.clone();
        if let Some(audit) = audit_repository.audit_context.as_mut() {
            audit.target = serde_json::json!({"type": "solution_pack_plan", "id": id});
        }
        audit_repository.write_audit_event(&mut tx).await?;
        tx.commit().await?;

        if !asset_creates.is_empty() {
            self.stage_plan_assets(object_store, pack, id, &asset_creates, draft.ready)
                .await?;
        }
        self.get_solution_pack_plan(id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack plan"))
    }

    pub async fn get_solution_pack_plan(
        &self,
        plan_id: Uuid,
    ) -> Result<Option<SolutionPackPlan>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let Some(mut plan) = sqlx::query_as::<_, SolutionPackPlan>(AssertSqlSafe(format!(
            "SELECT {PLAN_COLUMNS} FROM solution_pack_plans WHERE workspace_id = $1 AND id = $2"
        )))
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        plan.mappings = sqlx::query_as::<_, SolutionPackPlanMapping>(
            AssertSqlSafe(format!("SELECT {PLAN_MAPPING_COLUMNS}, CASE WHEN mapping_kind='existing' THEN snapshot END AS snapshot FROM solution_pack_plan_mappings WHERE workspace_id = $1 AND plan_id = $2 ORDER BY position")),
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&self.pool)
        .await?;
        plan.actions = sqlx::query_as::<_, SolutionPackPlanAction>(
            "SELECT position, resource_kind, logical_key, action, reason_code, summary, preconditions FROM solution_pack_plan_actions WHERE workspace_id = $1 AND plan_id = $2 ORDER BY position",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&self.pool)
        .await?;
        plan.conflicts = conflict_summaries(&plan.actions);
        plan.extension_requirements = sqlx::query_as::<_, SolutionPackPlanExtensionRequirement>(
            "SELECT r.position, r.logical_key, r.extension_id, r.version_requirement, r.required, r.configuration_template_path, r.configuration_template_sha256, r.status, r.reason_code, r.installed_release_id, r.installed_version, r.installed_state, r.configuration_matches, CASE WHEN i.plan_id IS NOT NULL THEN jsonb_build_object('version', i.version, 'repository', i.repository, 'tag_name', i.tag_name, 'grants', i.required_grants) END AS install FROM solution_pack_plan_extension_requirements r LEFT JOIN solution_pack_plan_extension_releases i ON i.plan_id = r.plan_id AND i.logical_key = r.logical_key WHERE r.workspace_id = $1 AND r.plan_id = $2 ORDER BY r.position",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&self.pool)
        .await?;
        plan.checks = load_plan_check_summaries(&self.pool, workspace_id, plan_id).await?;
        Ok(Some(plan))
    }
}
