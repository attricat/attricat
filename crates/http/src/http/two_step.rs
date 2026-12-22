//! Two-step login as the signed-in person manages it, and the requirement a
//! workspace's owners set. Codes are checked against a budget of the
//! account's own, so a borrowed session cannot be used to guess them.

use axum::response::NoContent;
use axum::{Extension, Json, extract::State};
use serde::{Deserialize, Serialize};

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::ApiJson,
    sessions::{require_account_authority, two_step_key, verify_current_password},
};
use crate::repository::{TwoStepRequirement, TwoStepStatus, two_step_available};

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct StatusResponse {
    /// The deployment can offer two-step login.
    available: bool,
    #[serde(flatten)]
    status: TwoStepStatus,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct EnrolmentResponse {
    /// The secret in base32, for typing into an authenticator app.
    secret: String,
    /// The `otpauth://` URI a QR code carries.
    otpauth_uri: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct RecoveryCodesResponse {
    /// Shown once; only digests are kept.
    recovery_codes: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CodeRequest {
    code: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DisableRequest {
    code: String,
    /// The account's password, when it has one.
    #[serde(default)]
    password: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RequirementRequest {
    required: bool,
}

/// Runs `verify` against the account's budget of two-step codes: a wrong
/// code spends one, a right one is refunded.
async fn with_code_budget<T>(
    state: &AppState,
    user_id: uuid::Uuid,
    verify: impl Future<Output = Result<T, crate::repository::RepositoryError>>,
) -> Result<T, ApiError> {
    let key = two_step_key(user_id);
    if !state.repository.reserve_two_step_attempt(&key).await? {
        return Err(ApiError::rate_limited());
    }
    let result = verify.await;
    if result.is_ok() {
        state.repository.refund_login_attempt(&key).await?;
    } else {
        tracing::info!(%user_id, "two-step code rejected");
    }
    Ok(result?)
}

/// Two-step login changes the whole account, which every one of its
/// workspaces relies on, so only a browser session with account authority
/// may change it, never a token.
async fn require_session_authority(
    state: &AppState,
    user_id: uuid::Uuid,
    workspace_id: uuid::Uuid,
    session: &AuthenticatedSession,
) -> Result<(), ApiError> {
    super::demo::refuse_demo_account(state, user_id, workspace_id).await?;
    require_account_authority(
        state,
        user_id,
        workspace_id,
        Some(Extension(session.clone())),
    )
    .await
}

/// `GET /auth/two-step`
pub(super) async fn status(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<Json<StatusResponse>, ApiError> {
    let demo = super::demo::restricts_account(&state, user_id, workspace_id).await?;
    Ok(Json(StatusResponse {
        available: two_step_available() && !demo,
        status: state.repository.two_step_status(user_id).await?,
    }))
}

/// `POST /auth/two-step/totp`: a new authenticator secret to confirm.
pub(super) async fn begin_totp(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: AuthenticatedSession,
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<EnrolmentResponse>, ApiError> {
    require_session_authority(&state, user_id, workspace_id, &session).await?;
    let enrolment = repository.begin_totp_enrolment(user_id).await?;
    Ok(Json(EnrolmentResponse {
        secret: enrolment.secret,
        otpauth_uri: enrolment.uri,
    }))
}

/// `POST /auth/two-step/totp/confirm`: turns two-step login on.
pub(super) async fn confirm_totp(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: AuthenticatedSession,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<CodeRequest>,
) -> Result<Json<RecoveryCodesResponse>, ApiError> {
    require_session_authority(&state, user_id, workspace_id, &session).await?;
    let recovery_codes = with_code_budget(
        &state,
        user_id,
        repository.confirm_totp_enrolment(user_id, &request.code, Some(&session.0)),
    )
    .await?;
    Ok(Json(RecoveryCodesResponse { recovery_codes }))
}

/// `POST /auth/two-step/recovery-codes`: replaces the recovery codes.
pub(super) async fn regenerate_recovery_codes(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: AuthenticatedSession,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<CodeRequest>,
) -> Result<Json<RecoveryCodesResponse>, ApiError> {
    require_session_authority(&state, user_id, workspace_id, &session).await?;
    let recovery_codes = with_code_budget(
        &state,
        user_id,
        repository.regenerate_recovery_codes(user_id, &request.code),
    )
    .await?;
    Ok(Json(RecoveryCodesResponse { recovery_codes }))
}

/// `POST /auth/two-step/disable`: turns two-step login off. The account's
/// password, when it has one, and a code are both needed.
pub(super) async fn disable(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: AuthenticatedSession,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<DisableRequest>,
) -> Result<NoContent, ApiError> {
    require_session_authority(&state, user_id, workspace_id, &session).await?;
    verify_current_password(&state, user_id, request.password).await?;
    with_code_budget(
        &state,
        user_id,
        repository.disable_two_step(user_id, &request.code),
    )
    .await?;
    Ok(NoContent)
}

/// `POST /auth/two-step/verify`: proves a code for this session, which a
/// workspace that requires two-step login holds back until then.
pub(super) async fn verify_session(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: AuthenticatedSession,
    ApiJson(request): ApiJson<CodeRequest>,
) -> Result<Json<super::sessions::SessionResponse>, ApiError> {
    with_code_budget(
        &state,
        user_id,
        state
            .repository
            .verify_session_two_step(&session.0, user_id, &request.code),
    )
    .await?;
    super::sessions::current_session(
        State(state),
        AuthenticatedPrincipal(user_id, token_id),
        ActiveWorkspace(workspace_id),
        Some(Extension(session)),
    )
    .await
}

/// `GET /workspace/two-step-requirement`
pub(super) async fn requirement(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<TwoStepRequirement>, ApiError> {
    Ok(Json(repository.two_step_requirement().await?))
}

/// `PUT /workspace/two-step-requirement`: owners only.
pub(super) async fn set_requirement(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<RequirementRequest>,
) -> Result<Json<TwoStepRequirement>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    if request.required && !two_step_available() {
        return Err(crate::repository::RepositoryError::TwoStepUnavailable.into());
    }
    Ok(Json(
        repository
            .set_two_step_requirement(user_id, request.required)
            .await?,
    ))
}
