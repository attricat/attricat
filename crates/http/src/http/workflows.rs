use super::{
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
    lists::{OffsetQuery, Page, offset_page},
};
use crate::http::lists::List;
use crate::http::openapi::{Accepted, Created};
use crate::http::responses::StartedRun;
use crate::model::{CreateManualWorkflowRun, CreateWorkflow, Workflow};
use crate::repository::WorkflowRun;
use axum::Json;
use axum::response::NoContent;
use uuid::Uuid;

pub(super) async fn validate(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateWorkflow>,
) -> Result<Json<attricat_workflow::CompiledWorkflow>, ApiError> {
    Ok(Json(repo.validate_workflow(&input).await?))
}
pub(super) async fn list(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
) -> Result<List<Workflow>, ApiError> {
    Ok(List(repo.list_workflows().await?))
}
pub(super) async fn create(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateWorkflow>,
) -> Result<Created<Workflow>, ApiError> {
    Ok(Created(repo.create_workflow(input).await?))
}
pub(super) async fn get(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Workflow>, ApiError> {
    repo.get_workflow(id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("workflow"))
}
pub(super) async fn list_versions(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<List<Workflow>, ApiError> {
    Ok(List(repo.list_workflow_revisions(id).await?))
}
pub(super) async fn create_revision(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateWorkflow>,
) -> Result<Created<Workflow>, ApiError> {
    Ok(Created(repo.create_workflow_revision(id, input).await?))
}
pub(super) async fn get_version(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath((id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<Workflow>, ApiError> {
    repo.get_workflow_revision(id, version)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("workflow revision"))
}
pub(super) async fn publish(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath((id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<Workflow>, ApiError> {
    Ok(Json(repo.publish_workflow_revision(id, version).await?))
}
pub(super) async fn enable(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath((id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<Workflow>, ApiError> {
    Ok(Json(repo.enable_workflow_revision(id, version).await?))
}
pub(super) async fn run_now(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateManualWorkflowRun>,
) -> Result<Accepted<StartedRun>, ApiError> {
    let run_id = repo
        .create_manual_workflow_run(id, input.record_id, &input.idempotency_key)
        .await?;
    Ok(Accepted(StartedRun { id: run_id }))
}
pub(super) async fn disable(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Workflow>, ApiError> {
    Ok(Json(repo.disable_workflow(id).await?))
}

/// Diagnostics intentionally expose run state and trigger references, never the
/// internal domain-event payload snapshot.
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WorkflowRunsQuery")]
pub(super) struct RunsQuery {
    workflow_id: Option<Uuid>,
    /// How many items to return.
    limit: Option<i64>,
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
}
pub(super) async fn list_runs(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiQuery(query): ApiQuery<RunsQuery>,
) -> Result<Json<Page<WorkflowRun>>, ApiError> {
    let (limit, offset) = OffsetQuery::new(query.limit, query.cursor.clone()).bounds()?;
    let page_items = repo
        .workflow_runs_page(query.workflow_id, limit, offset)
        .await?;
    Ok(Json(offset_page(page_items, (limit, offset))))
}
pub(super) async fn run_summaries(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
) -> Result<List<crate::repository::WorkflowRunSummary>, ApiError> {
    Ok(List(repo.workflow_run_summaries().await?))
}
pub(super) async fn replay_run(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    if repo.replay_workflow_run(id).await? {
        Ok(NoContent)
    } else {
        Err(ApiError::not_found("terminal workflow run"))
    }
}

/// Per-target outcomes of `referencing_records_update` actions in one run.
pub(super) async fn list_run_targets(
    super::auth::ScopedRepository(repo): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<List<crate::repository::WorkflowRunTarget>, ApiError> {
    repo.workflow_run_targets(id)
        .await?
        .map(List)
        .ok_or_else(|| ApiError::not_found("workflow run"))
}
