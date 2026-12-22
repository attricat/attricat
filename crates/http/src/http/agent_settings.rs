use axum::Json;
use chrono::{NaiveDate, Utc};
use serde::Deserialize;

use super::{
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiQuery},
};
use crate::repository::{AgentSettings, AgentUsageReport, parse_usage_month, usage_month_of};

pub(super) async fn configured(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<Json<AgentSettings>, ApiError> {
    Ok(Json(
        repository
            .configured_agent_settings(actor, workspace)
            .await?,
    ))
}

pub(super) async fn update(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiJson(input): ApiJson<AgentSettings>,
) -> Result<Json<AgentSettings>, ApiError> {
    Ok(Json(
        repository
            .update_agent_settings(actor, workspace, input)
            .await?,
    ))
}

/// The month a usage report covers.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UsageQuery {
    /// `YYYY-MM` in UTC; the current month when left out.
    month: Option<String>,
}

impl UsageQuery {
    pub(super) fn month(&self) -> Result<NaiveDate, ApiError> {
        match self.month.as_deref() {
            None => Ok(usage_month_of(Utc::now().date_naive())),
            Some(text) => parse_usage_month(text)
                .ok_or_else(|| ApiError::invalid_input("month must be written as YYYY-MM".into())),
        }
    }
}

/// The workspace's agent usage in a month, for whoever manages its agents.
pub(super) async fn usage(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiQuery(query): ApiQuery<UsageQuery>,
) -> Result<Json<AgentUsageReport>, ApiError> {
    let month = query.month()?;
    Ok(Json(
        repository
            .managed_agent_usage(actor, workspace, month)
            .await?,
    ))
}
