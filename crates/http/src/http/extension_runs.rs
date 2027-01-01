//! End-user extension runs and extension annotation management.
//!
//! These routes are deliberately separate from the operator management API.
//! A run is visible to its initiator while that user can still read every
//! selected record, and to workspace operators holding `extensions.manage`.
//! Requests with `scope=own` (all extension frame requests) see only the
//! caller's own runs.

use crate::http::lists::List;
use crate::http::openapi::Accepted;
use crate::http::openapi::FileResponse;
use axum::response::NoContent;
use axum::{Extension, Json, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{
    AppState, RequestTiming,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::{
    extensions::{
        ActionInvocation, CLIENT_FILES_UPLOAD_CAPABILITY, InteractiveScope,
        MAX_EXTENSION_IDENTIFIER_BYTES, UiOutlet, validate_schema,
    },
    model::SearchRecordsRequest,
    repository::{
        AttricatRepository, ExtensionAnnotationNamespace, ExtensionAnnotationPatch,
        ExtensionAnnotations, InteractiveRun, InteractiveRunArtifact, MAX_SEARCH_RUN_RECORDS,
        RepositoryError, StartInteractiveOperation,
    },
};
use attricat_domain::permissions::Permission;

/// The frame never supplies a workspace, actor or installation; the host
/// derives those from the session and the resolved contribution. The
/// selection comes from the host-owned outlet context captured by the parent.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StartInteractiveRequest {
    release_id: Uuid,
    operation_id: String,
    input: Value,
    idempotency_key: String,
    selection: SelectionRequest,
    /// A file the caller uploaded for this action, when the action accepts one.
    #[serde(default)]
    input_file_id: Option<Uuid>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SelectionRequest {
    blueprint_id: Uuid,
    blueprint_version: i64,
    context_id: Option<Uuid>,
    /// The selected records; empty for an operation that takes none.
    record_ids: Vec<Uuid>,
    /// The search whose results an operation of scope `search` runs on. The
    /// server runs it as the caller; it must name the selection's blueprint.
    #[serde(default)]
    search: Option<SearchRecordsRequest>,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct RunListQuery {
    extension_id: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct StartRunResponse {
    run_id: Uuid,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct RunDetailResponse {
    #[serde(flatten)]
    run: RunResponse,
    artifacts: Vec<InteractiveRunArtifact>,
}

/// Which runs a request may address. Extension frames send `scope=own`
/// through the browser broker: a frame acts for the signed-in user and never
/// sees another user's run, even when that user is an operator.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "InteractiveRunScope")]
pub(super) enum RunScope {
    /// The caller's own runs, and every run for `extensions.manage` holders.
    #[default]
    Visible,
    /// Only runs the caller initiated.
    Own,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct RunScopeQuery {
    #[serde(default)]
    scope: RunScope,
    /// The extension asking, whose frame may only act on its own runs.
    #[serde(default)]
    extension_id: Option<String>,
}

/// Resolves a run the caller may inspect. Other users' runs are reported as
/// missing rather than forbidden so run IDs cannot be probed.
async fn visible_run(
    state: &AppState,
    repository: &AttricatRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    run_id: Uuid,
    scope: RunScope,
) -> Result<InteractiveRun, ApiError> {
    let not_found = || ApiError::not_found("extension run");
    let run = repository
        .interactive_extension_run(run_id)
        .await?
        .ok_or_else(not_found)?;
    let initiator = run.actor_user_id == Some(principal.0);
    if initiator {
        // Frozen membership is not permission: the initiator must still be
        // able to read every member that may have contributed to the output.
        match repository
            .ensure_principal_may_read_run_selection(principal.actor(), run_id)
            .await
        {
            Ok(()) => return Ok(run),
            Err(RepositoryError::ActorNotAuthorized) => {}
            Err(error) => return Err(error.into()),
        }
    }
    if scope == RunScope::Own {
        return Err(if initiator {
            ApiError::forbidden()
        } else {
            not_found()
        });
    }
    // Operators keep access to every run, including their own after they
    // lose read access to a member.
    let operator = state
        .repository
        .principal_may(
            principal.actor(),
            workspace.0,
            Permission::ExtensionsManage,
            None,
            None,
        )
        .await?;
    match (operator, initiator) {
        (true, _) => Ok(run),
        (false, true) => Err(ApiError::forbidden()),
        (false, false) => Err(not_found()),
    }
}

/// A run with whether the signed-in user started it.
#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "InteractiveRunResponse")]
pub(super) struct RunResponse {
    #[serde(flatten)]
    run: InteractiveRun,
    initiated_by_me: bool,
}

impl RunResponse {
    fn new(run: InteractiveRun, principal: AuthenticatedPrincipal) -> Self {
        let initiated_by_me = run.actor_user_id == Some(principal.0);
        Self {
            run,
            initiated_by_me,
        }
    }
}

/// Starts an interactive operation from an action dialog, or from an action
/// that names that operation. An action's run uses the input its manifest
/// fixes, whatever the browser echoes back; a dialog chooses its own.
pub(super) async fn start(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    Extension(timing): Extension<RequestTiming>,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<StartInteractiveRequest>,
) -> Result<Accepted<StartRunResponse>, ApiError> {
    if input.operation_id.len() > MAX_EXTENSION_IDENTIFIER_BYTES {
        return Err(ApiError::invalid_input(
            "invalid extension operation request".into(),
        ));
    }
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await?;
    // The stored input, not the browser's copy of it: JSON numbers such as
    // 1.0 do not survive a round trip through JavaScript unchanged.
    let action_input = match &contribution.invoke {
        Some(ActionInvocation::Operation(operation)) if operation.id == input.operation_id => {
            Some(operation.input.clone())
        }
        _ => None,
    };
    let operation_action = action_input.is_some();
    let selection_surface = contribution.outlet == Some(UiOutlet::ActionDialog) || operation_action;
    if contribution.installed_release_id != input.release_id
        || !selection_surface
        || !contribution
            .capabilities
            .iter()
            .any(|capability| capability == "client.operations.start")
    {
        return Err(ApiError::forbidden());
    }
    super::extensions::ensure_action_may_write(
        &repository,
        principal.actor(),
        workspace,
        contribution.when.as_ref(),
        &input.selection.record_ids,
    )
    .await?;
    let installation = repository
        .runtime_extension_installation(&extension_id, input.release_id)
        .await?
        .ok_or_else(ApiError::forbidden)?;
    let placed = installation
        .manifest
        .ui
        .iter()
        .find(|item| item.id == contribution_id)
        .ok_or_else(ApiError::forbidden)?;
    super::extensions::ensure_contribution_placed(
        &repository,
        &installation.manifest,
        placed,
        Some((
            input.selection.blueprint_id,
            input.selection.blueprint_version,
        )),
        &input.selection.record_ids,
    )
    .await?;
    let operation = installation
        .manifest
        .server
        .as_ref()
        .and_then(|server| {
            server
                .operations
                .iter()
                .find(|operation| operation.id == input.operation_id)
        })
        .filter(|operation| operation.interactive.is_some())
        .ok_or_else(|| ApiError::not_found("interactive extension operation"))?;
    // The upload route has already bound the file to this user and extension.
    // An action that accepts a file always sends one; a dialog may.
    let accepts = if operation_action || input.input_file_id.is_some() {
        contribution.accepts.clone()
    } else {
        Vec::new()
    };
    if !accepts.is_empty()
        && !contribution
            .capabilities
            .iter()
            .any(|capability| capability == CLIENT_FILES_UPLOAD_CAPABILITY)
    {
        return Err(ApiError::forbidden());
    }
    let operation_input = action_input.unwrap_or(input.input);
    validate_schema(&operation.request_schema, &operation_input)
        .map_err(|error| ApiError::invalid_input(error.to_string()))?;
    let searches = operation
        .interactive
        .as_ref()
        .is_some_and(|interactive| interactive.scope == InteractiveScope::Search);
    let record_ids = match input.selection.search {
        Some(search) if searches && input.selection.record_ids.is_empty() => {
            super::record_reads::searched_record_ids(
                &state,
                repository.clone(),
                principal,
                ActiveWorkspace(workspace),
                &timing,
                search,
                MAX_SEARCH_RUN_RECORDS,
            )
            .await?
            .ok_or(RepositoryError::ExtensionRunSearchTooLarge {
                max: MAX_SEARCH_RUN_RECORDS,
            })?
        }
        None if !searches => input.selection.record_ids,
        _ => {
            return Err(ApiError::invalid_input(
                "a search operation takes a search and no records; other operations take no search"
                    .into(),
            ));
        }
    };
    let run_id = repository
        .start_interactive_extension_operation(StartInteractiveOperation {
            extension_id,
            contribution_id,
            expected_release_id: input.release_id,
            operation_id: input.operation_id,
            input: operation_input,
            idempotency_key: input.idempotency_key,
            record_ids,
            blueprint_id: input.selection.blueprint_id,
            blueprint_version: input.selection.blueprint_version,
            context_id: input.selection.context_id,
            actor: principal.actor(),
            accepts,
            input_file_id: input.input_file_id,
        })
        .await
        .map_err(|error| match error {
            RepositoryError::ActorNotAuthorized => ApiError::forbidden(),
            error => error.into(),
        })?;
    Ok(Accepted(StartRunResponse { run_id }))
}

/// The signed-in user's own recent interactive runs whose selection they can
/// still read in full.
pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    ApiQuery(query): ApiQuery<RunListQuery>,
) -> Result<List<RunResponse>, ApiError> {
    // The list holds only the caller's own runs, so it ignores `scope`.
    Ok(List(
        repository
            .interactive_extension_runs(principal.actor(), query.extension_id.as_deref())
            .await?
            .into_iter()
            .map(|run| RunResponse::new(run, principal))
            .collect(),
    ))
}

pub(super) async fn detail(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(run_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<RunScopeQuery>,
) -> Result<Json<RunDetailResponse>, ApiError> {
    let run = visible_run(
        &state,
        &repository,
        principal,
        workspace,
        run_id,
        query.scope,
    )
    .await?;
    let artifacts = repository.interactive_run_artifacts(run_id).await?;
    Ok(Json(RunDetailResponse {
        run: RunResponse::new(run, principal),
        artifacts,
    }))
}

pub(super) async fn cancel(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(run_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<RunScopeQuery>,
) -> Result<NoContent, ApiError> {
    // The initiator may always stop their own run: cancelling reveals nothing
    // about the selection, and a run continues for members still readable
    // after the initiator loses access to one of them.
    let own = repository
        .interactive_extension_run(run_id)
        .await?
        .filter(|run| run.actor_user_id == Some(principal.0));
    if let (Some(extension_id), Some(run)) = (&query.extension_id, &own)
        && run.extension_id != *extension_id
    {
        return Err(ApiError::not_found("extension run"));
    }
    let run = match own {
        Some(run) => run,
        None => {
            visible_run(
                &state,
                &repository,
                principal,
                workspace,
                run_id,
                query.scope,
            )
            .await?
        }
    };
    // The run may finish between the read and the cancellation.
    if run.can_cancel && repository.cancel_extension_operation(run_id).await? {
        Ok(NoContent)
    } else {
        Err(ApiError::conflict(
            "extension run can no longer be cancelled",
        ))
    }
}

const MAX_DOWNLOAD_FILENAME_CHARS: usize = 128;

/// Keeps a safe, ASCII filename from an extension-chosen output name.
fn download_filename(name: Option<&str>, artifact_id: Uuid) -> String {
    let cleaned: String = name
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .skip_while(|c| *c == '.')
        .take(MAX_DOWNLOAD_FILENAME_CHARS)
        .collect();
    if cleaned.is_empty() {
        format!("output-{artifact_id}")
    } else {
        cleaned
    }
}

pub(super) async fn download(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath((run_id, artifact_id)): ApiPath<(Uuid, Uuid)>,
    ApiQuery(query): ApiQuery<RunScopeQuery>,
) -> Result<FileResponse, ApiError> {
    visible_run(
        &state,
        &repository,
        principal,
        workspace,
        run_id,
        query.scope,
    )
    .await?;
    let name = repository
        .interactive_run_artifacts(run_id)
        .await?
        .into_iter()
        .find(|artifact| artifact.id == artifact_id)
        .ok_or_else(|| ApiError::not_found("completed extension output"))?
        .name;
    let artifact = repository
        .completed_extension_operation_artifact(run_id, artifact_id)
        .await?;
    let key = artifact
        .object_key
        .ok_or_else(|| ApiError::not_found("completed extension output"))?;
    let body = super::extensions::stored_object_body(
        &state,
        &key,
        "extension output storage is unavailable",
        "extension output could not be loaded",
    )
    .await?;
    super::extensions::sandboxed_download(
        body,
        &artifact.media_type,
        artifact.content_length,
        &format!(
            "attachment; filename=\"{}\"",
            download_filename(name.as_deref(), artifact_id)
        ),
        super::conditional::NO_STORE,
    )
    .map(FileResponse)
}

/// Operator inventory of an extension's annotation namespace.
pub(super) async fn annotation_namespace(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<Json<ExtensionAnnotationNamespace>, ApiError> {
    Ok(Json(
        repository
            .extension_annotation_namespace(&extension_id)
            .await?,
    ))
}

/// Explicitly adopts pre-existing annotations under an installed extension's
/// name. Data is preserved; nothing is renamed or deleted.
pub(super) async fn adopt_annotation_namespace(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<Json<ExtensionAnnotationNamespace>, ApiError> {
    Ok(Json(
        repository
            .adopt_extension_annotation_namespace(&extension_id)
            .await?,
    ))
}

/// Privileged operator repair or cleanup of one extension namespace on a
/// record. Requires `extensions.manage` plus `records.write` on the record.
pub(super) async fn repair_annotations(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath((extension_id, record_id)): ApiPath<(String, Uuid)>,
    ApiJson(patch): ApiJson<ExtensionAnnotationPatch>,
) -> Result<Json<ExtensionAnnotations>, ApiError> {
    principal
        .require_permission_on(
            &state.repository,
            workspace.0,
            Permission::RecordsWrite,
            Some(record_id),
        )
        .await?;
    Ok(Json(
        repository
            .repair_extension_annotations(&extension_id, record_id, patch)
            .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_filenames_are_safe_ascii() {
        let id = Uuid::nil();
        assert_eq!(download_filename(Some("report.pdf"), id), "report.pdf");
        assert_eq!(download_filename(Some("../\"evil\r\n.pdf"), id), "evil.pdf");
        assert_eq!(download_filename(None, id), format!("output-{id}"));
    }
}
