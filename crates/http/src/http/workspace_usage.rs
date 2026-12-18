//! The workspace's usage against the limits the deployment operator sets,
//! for its administrators.

use axum::Json;

use super::{auth::ScopedRepository, error::ApiError};
use crate::repository::WorkspaceUsage;

pub(super) async fn get(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<WorkspaceUsage>, ApiError> {
    Ok(Json(repository.workspace_usage().await?))
}
