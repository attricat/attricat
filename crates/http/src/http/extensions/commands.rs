//! Calls from client contributions: commands, storage and frame failure reports.

use super::*;
use axum::response::NoContent;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct CommandRequest {
    release_id: Uuid,
    command_id: String,
    payload: Value,
    /// The invoking person's language, forwarded to 1.3 commands.
    #[serde(default)]
    locale: Option<String>,
    /// The BCP 47 locale the viewer's numbers are formatted in.
    format_locale: Option<String>,
    /// The IANA time zone the viewer's instants are shown in.
    time_zone: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(in super::super) enum StorageRequest {
    Get {
        key: String,
    },
    Set {
        key: String,
        value: Value,
        expected_revision: Option<i64>,
    },
    Delete {
        key: String,
        expected_revision: Option<i64>,
    },
    List {
        prefix: Option<String>,
        cursor: Option<String>,
        limit: Option<u32>,
    },
}

#[derive(Serialize, schemars::JsonSchema)]
pub(in super::super) struct StoragePageResponse {
    entries: Vec<ExtensionStorageEntry>,
    cursor: Option<String>,
}

/// One response shape per storage operation; `Deleted` serializes as `null`.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(in super::super) enum StorageResponse {
    Entry(Option<ExtensionStorageEntry>),
    Revision { revision: i64 },
    Deleted(()),
    Page(StoragePageResponse),
}

fn storage_error(error: ExtensionStorageError) -> ApiError {
    match error {
        ExtensionStorageError::Denied => ApiError::forbidden(),
        ExtensionStorageError::Conflict => ApiError::storage_conflict(),
        ExtensionStorageError::QuotaExceeded => ApiError::storage_quota_exceeded(),
        ExtensionStorageError::InvalidKey
        | ExtensionStorageError::InvalidValue
        | ExtensionStorageError::InvalidLimit => ApiError::invalid_input(error.to_string()),
        ExtensionStorageError::Database(_) | ExtensionStorageError::Audit(_) => {
            ApiError::internal("extension storage operation failed")
        }
    }
}

/// Resolves a manifest-declared command through the same enabled-release gate
/// as artifacts and storage. The command request is intentionally mediated;
/// components never receive browser credentials or a direct endpoint.
pub(in super::super) async fn command(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<CommandRequest>,
) -> Result<Json<Value>, ApiError> {
    if input.command_id.len() > MAX_EXTENSION_IDENTIFIER_BYTES {
        return Err(ApiError::invalid_input(
            "invalid extension command request".into(),
        ));
    }
    // The authorized runtime snapshot also carries the enabled release's
    // contributions and capability grants, so one read decides both gates.
    let Some(installation) = repository
        .runtime_extension_installation(&extension_id, input.release_id)
        .await?
    else {
        // Report what resolving the contribution alone reports: not found for
        // a missing contribution, otherwise forbidden.
        repository
            .client_extension_contribution(&extension_id, &contribution_id)
            .await?;
        return Err(ApiError::forbidden());
    };
    let contribution = installation
        .manifest
        .ui
        .iter()
        .find(|contribution| contribution.id == contribution_id)
        .ok_or(RepositoryError::NotFound("enabled extension contribution"))?;
    // Panels are read-only, except the export mapping editor: it exists to
    // edit destination mappings, and only operators reach it.
    let mapping_editor = contribution.outlet == Some(UiOutlet::ExportMapping);
    // A host-rendered action runs no code, so it calls only the command its
    // manifest names; the host sends that request on the user's behalf.
    let other_command = contribution.kind == UiContributionKind::Action
        && contribution.invoke != Some(ActionInvocation::Command(input.command_id.clone()));
    if (contribution.kind == UiContributionKind::Panel && !mapping_editor)
        || other_command
        || !installation.capability_grants.contains("client.commands")
    {
        return Err(ApiError::forbidden());
    }
    // Only a write-gated action's payload must name records; other commands
    // keep `record_ids` to their own request schema.
    let requires_write = contribution
        .when
        .as_ref()
        .is_some_and(|when| when.requires_write);
    if requires_write {
        ensure_action_may_write(
            &repository,
            principal.actor(),
            workspace.0,
            contribution.when.as_ref(),
            &command_record_ids(&input.payload)?,
        )
        .await?;
    }
    // A host-rendered action's payload is its action context, which names the
    // blueprint revision and records it was offered for.
    if contribution.kind == UiContributionKind::Action {
        ensure_contribution_placed(
            &repository,
            &installation.manifest,
            contribution,
            command_blueprint(&input.payload)?,
            &command_record_ids(&input.payload)?,
        )
        .await?;
    }
    if mapping_editor {
        principal
            .require_workspace_permission(
                &state.repository,
                workspace.0,
                Permission::ExtensionsManage,
            )
            .await?;
    }
    let command = installation
        .manifest
        .server
        .as_ref()
        .and_then(|server| {
            server
                .commands
                .iter()
                .find(|command| command.id == input.command_id)
        })
        .ok_or_else(|| ApiError::not_found("extension command"))?;
    validate_schema(&command.request_schema, &input.payload)
        .map_err(|error| ApiError::invalid_input(error.to_string()))?;
    let request = serde_json::to_string(&input.payload)
        .map_err(|_| ApiError::invalid_input("invalid extension command payload".into()))?;
    if request.len() > command.max_request_bytes as usize {
        return Err(ApiError::invalid_input(
            "extension command request exceeds its declared byte limit".into(),
        ));
    }
    let language = input.locale.unwrap_or_default();
    if !valid_locale(&language) {
        return Err(ApiError::invalid_input("locale is invalid".into()));
    }
    // The same rules as the account preferences these usually come from.
    let viewer = crate::extension_runtime::Viewer {
        language,
        format_locale: input
            .format_locale
            .as_deref()
            .map(validate_format_locale)
            .transpose()?
            .unwrap_or_default(),
        time_zone: input
            .time_zone
            .as_deref()
            .map(validate_time_zone)
            .transpose()?
            .unwrap_or_default(),
    };
    let response = match state
        .extension_runtime
        .invoke_command(
            &installation,
            repository.for_extension(&extension_id),
            crate::extension_runtime::ExtensionHook::Command,
            &command.handler,
            &request,
            &viewer,
            command.max_response_bytes,
        )
        .await
    {
        Ok(response) => response,
        Err(ExtensionRuntimeError::CommandRejected(mut rejection)) => {
            // The reason reaches whoever ran the command, so it must not
            // carry a secret the component read.
            rejection.message = repository
                .without_extension_secrets(&extension_id, &rejection.message)
                .await;
            // The code is returned too; one that carried a secret is replaced.
            if repository
                .without_extension_secrets(&extension_id, &rejection.code)
                .await
                != rejection.code
            {
                rejection.code = crate::extension_runtime::DEFAULT_REJECTION_CODE.into();
            }
            return Err(ApiError::extension_command_rejected(
                &extension_id,
                &rejection,
            ));
        }
        Err(error) => {
            tracing::warn!(extension = %extension_id, command = %command.id, %error, "extension command failed");
            return Err(ApiError::service_unavailable("extension command failed"));
        }
    };
    let response: Value = serde_json::from_str(&response)
        .map_err(|_| ApiError::service_unavailable("extension command returned invalid JSON"))?;
    validate_schema(&command.response_schema, &response)
        .map_err(|_| ApiError::service_unavailable("extension command returned invalid data"))?;
    Ok(Json(response))
}

/// The records a host-rendered action's command names. An entry that is not a
/// record id is refused rather than skipped, so the write check covers every
/// record the extension receives.
fn command_record_ids(payload: &Value) -> Result<Vec<Uuid>, ApiError> {
    let invalid = || ApiError::invalid_input("record_ids must be a list of record ids".into());
    match payload.get("record_ids") {
        None => Ok(Vec::new()),
        Some(ids) => ids
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|id| {
                id.as_str()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(invalid)
            })
            .collect(),
    }
}

/// The blueprint revision an action context names, if it names one.
fn command_blueprint(payload: &Value) -> Result<Option<(Uuid, i64)>, ApiError> {
    let invalid = || {
        ApiError::invalid_input("blueprint_id and blueprint_version must name a revision".into())
    };
    match (
        payload.get("blueprint_id"),
        payload.get("blueprint_version"),
    ) {
        (None, None) => Ok(None),
        (Some(id), Some(version)) => Ok(Some((
            id.as_str()
                .and_then(|id| id.parse().ok())
                .ok_or_else(invalid)?,
            version.as_i64().ok_or_else(invalid)?,
        ))),
        _ => Err(invalid()),
    }
}

/// A record or Explorer contribution runs only for blueprint revisions whose
/// view lists it, as the runtime offers it; a dialog runs where one of the
/// actions that open it may. The revision the browser names and every
/// record's own revision must list it, so neither can be widened.
pub(in super::super) async fn ensure_contribution_placed(
    repository: &crate::repository::AttricatRepository,
    manifest: &Manifest,
    contribution: &UiContribution,
    blueprint: Option<(Uuid, i64)>,
    record_ids: &[Uuid],
) -> Result<(), ApiError> {
    let placed = if contribution.outlet == Some(UiOutlet::ActionDialog) {
        manifest
            .ui
            .iter()
            .filter(|action| {
                action.invoke == Some(ActionInvocation::Dialog(contribution.id.clone()))
            })
            .collect::<Vec<_>>()
    } else {
        vec![contribution]
    };
    let mut views = Vec::with_capacity(placed.len());
    for item in placed {
        match item.outlet.as_ref().and_then(UiOutlet::blueprint_view) {
            // Shared outlets, such as a field note's badge, are not placed by
            // a blueprint view.
            None => return Ok(()),
            Some(view) => views.push((item, view)),
        }
    }
    let mut revisions = repository
        .record_blueprint_revisions(record_ids)
        .await?
        .ok_or_else(ApiError::forbidden)?;
    revisions.extend(blueprint);
    if revisions.is_empty() {
        return Err(ApiError::forbidden());
    }
    for (item, view) in views {
        if repository
            .views_list_contribution(&revisions, &manifest.attricat.id, &item.id, item.view, view)
            .await?
        {
            return Ok(());
        }
    }
    Err(ApiError::forbidden())
}

/// An action whose `when.requires_write` is set runs only for records the
/// user may change; the condition the browser checks is also enforced here.
pub(in super::super) async fn ensure_action_may_write(
    repository: &crate::repository::AttricatRepository,
    actor: crate::repository::AuthorizationActor,
    workspace: Uuid,
    when: Option<&ActionCondition>,
    record_ids: &[Uuid],
) -> Result<(), ApiError> {
    if !when.is_some_and(|when| when.requires_write) {
        return Ok(());
    }
    let writable = repository
        .principal_record_ids(actor, workspace, Permission::RecordsWrite, record_ids)
        .await?;
    if record_ids.is_empty() || record_ids.iter().any(|id| !writable.contains(id)) {
        return Err(ApiError::forbidden());
    }
    Ok(())
}

/// The frame broker is the only client storage path. Resolving the contribution
/// on every request ties storage to an enabled current release, not IDs supplied
/// by the opaque-origin frame.
pub(in super::super) async fn storage(
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiPath((extension_id, contribution_id, release_id)): ApiPath<(String, String, Uuid)>,
    ApiJson(input): ApiJson<StorageRequest>,
) -> Result<Json<StorageResponse>, ApiError> {
    // Server components read this store when they write records, so changing
    // it takes the same authority as changing records directly.
    if matches!(
        input,
        StorageRequest::Set { .. } | StorageRequest::Delete { .. }
    ) {
        principal
            .require_workspace_permission(&repository, workspace, Permission::RecordsWrite)
            .await?;
    }
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await?;
    if contribution.installed_release_id != release_id
        || !contribution
            .capabilities
            .iter()
            .any(|capability| capability == "storage.extension")
    {
        return Err(ApiError::forbidden());
    }
    let response = match input {
        StorageRequest::Get { key } => StorageResponse::Entry(
            repository
                .extension_storage_get(&extension_id, release_id, &key)
                .await
                .map_err(storage_error)?,
        ),
        StorageRequest::Set {
            key,
            value,
            expected_revision,
        } => {
            let revision = repository
                .extension_storage_set(&extension_id, release_id, &key, value, expected_revision)
                .await
                .map_err(storage_error)?;
            StorageResponse::Revision { revision }
        }
        StorageRequest::Delete {
            key,
            expected_revision,
        } => {
            repository
                .extension_storage_delete(&extension_id, release_id, &key, expected_revision)
                .await
                .map_err(storage_error)?;
            StorageResponse::Deleted(())
        }
        StorageRequest::List {
            prefix,
            cursor,
            limit,
        } => {
            let page = repository
                .extension_storage_list(
                    &extension_id,
                    release_id,
                    prefix.as_deref(),
                    cursor.as_deref(),
                    limit.unwrap_or(DEFAULT_LIST_PAGE_SIZE),
                )
                .await
                .map_err(storage_error)?;
            StorageResponse::Page(StoragePageResponse {
                entries: page.entries,
                cursor: page.cursor,
            })
        }
    };
    Ok(Json(response))
}

/// Frame failures browsers report, by `extension`, `contribution` and `kind`.
pub const FRAME_FAILURES_METRIC: &str = "attricat_extension_frame_failures_total";

/// How an extension frame failed in the browser, the `kind` label of
/// [`FRAME_FAILURES_METRIC`].
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(in super::super) enum FrameFailureKind {
    /// The frame reported an error before it was ready.
    StartFailed,
    /// The frame reported an error that left it empty after it was ready.
    StoppedWorking,
}

impl FrameFailureKind {
    const fn label(self) -> &'static str {
        match self {
            Self::StartFailed => "start_failed",
            Self::StoppedWorking => "stopped_working",
        }
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct FrameFailureReport {
    kind: FrameFailureKind,
}

/// `POST /extensions/{extension_id}/{contribution_id}/frame-failures`: counts
/// a frame of an enabled contribution that failed in the viewer's browser.
/// Only enabled contributions are counted, which keeps the labels bounded;
/// any other is not found.
pub(in super::super) async fn frame_failure(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<FrameFailureReport>,
) -> Result<NoContent, ApiError> {
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await?;
    metrics::counter!(
        FRAME_FAILURES_METRIC,
        "extension" => contribution.extension_id,
        "contribution" => contribution.id,
        "kind" => input.kind.label()
    )
    .increment(1);
    Ok(NoContent)
}
