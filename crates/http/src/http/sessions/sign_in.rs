//! Password sign-in: the password, then a two-step code when the account has
//! one, then the workspace when the sign-in named none and the account has
//! several. A sign-in ticket carries the proven steps between requests.
//!
//! Failed passwords are throttled so that guessing stops without letting a
//! stranger lock someone out. A browser that signed in to an account before
//! holds a device cookie and spends a budget of its own for that account.
//! Every other browser shares the account's budget and its client address's.

use super::responses::SessionResponse;
use crate::http::openapi::JsonResponse;
use attricat_domain::states::SessionAuthMethod;
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use super::{
    AppState, LoginRequest, digest_login_key, issue_session, password, responses::session_response,
};
use crate::{
    account::{SessionDigest, SessionSecret},
    http::{
        auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, cookie_value},
        error::ApiError,
        extractors::ApiJson,
        sign_in_metrics::SignInOutcome,
    },
    repository::{
        AccountWorkspace, NewSignInTicket, RepositoryError, SignInTicket, TicketTwoStep,
        WorkspaceSwitch,
    },
};

/// The cookie that marks a browser that has signed in before.
const DEVICE_COOKIE: &str = "attricat_device";
/// How long a browser that signed in stays recognized without signing in again.
const SIGN_IN_DEVICE_LIFETIME: Duration = Duration::days(180);
/// How long the steps after the password may take.
const SIGN_IN_TICKET_LIFETIME_MINUTES: i64 = 10;

/// The address of the client, as the trusted reverse proxy reports it.
/// Without a configured header the API cannot tell clients apart.
pub(in crate::http) fn client_address<'a>(
    state: &AppState,
    headers: &'a HeaderMap,
) -> Option<&'a str> {
    state
        .client_ip_header
        .as_ref()
        .and_then(|header| headers.get(header))
        .and_then(|value| value.to_str().ok())
        // A proxy appends the address it saw; earlier entries are the client's claims.
        .and_then(|value| value.rsplit(',').next())
        .map(str::trim)
        .filter(|client| !client.is_empty())
}

/// A rate-limit key built from several parts that cannot run together.
fn limit_key(parts: &[&[u8]]) -> SessionDigest {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_be_bytes());
        hasher.update(part);
    }
    SessionDigest::from_slice(&hasher.finalize()).expect("sha256 is 32 bytes")
}

/// The budget of wrong current passwords in a password change. It is the
/// account's own, so failed sign-ins by others cannot block a change.
pub(super) fn password_change_key(user_id: Uuid) -> SessionDigest {
    limit_key(&[b"password-change", user_id.as_bytes()])
}

/// The budget of wrong two-step codes of an account.
pub(in crate::http) fn two_step_key(user_id: Uuid) -> SessionDigest {
    limit_key(&[b"two-step", user_id.as_bytes()])
}

/// The device cookie a request carries, if any.
fn device_secret(headers: &HeaderMap) -> Option<SessionSecret> {
    let raw = cookie_value(
        headers
            .get(header::COOKIE)
            .and_then(|value| value.to_str().ok()),
        DEVICE_COOKIE,
    )?;
    SessionSecret::from_delivery_value(raw).ok()
}

fn device_cookie(value: &str, secure: bool) -> HeaderValue {
    let mut cookie = format!(
        "{DEVICE_COOKIE}={value}; Path=/; SameSite=Strict; HttpOnly; Max-Age={}",
        SIGN_IN_DEVICE_LIFETIME.num_seconds()
    );
    if secure {
        cookie.push_str("; Secure");
    }
    HeaderValue::from_str(&cookie).expect("base64url values make a valid cookie")
}

/// The attempt budgets one password attempt was counted against.
struct Throttle {
    /// Cleared when the password is right: only its owner's attempts count.
    cleared: SessionDigest,
    /// Refunded when the password is right, keeping other people's failures.
    refunded: Option<SessionDigest>,
}

impl Throttle {
    /// Counts an attempt, or refuses it when a budget it draws on is spent.
    async fn reserve(state: &AppState, headers: &HeaderMap, email: &str) -> Result<Self, ApiError> {
        if let Some(device) = device_secret(headers).map(|secret| secret.digest())
            && state
                .repository
                .is_known_sign_in_device(&device, email)
                .await?
        {
            let cleared = limit_key(&[b"device", device.as_ref(), email.as_bytes()]);
            if !state.repository.reserve_login_attempt(&cleared).await? {
                return Err(ApiError::rate_limited());
            }
            return Ok(Self {
                cleared,
                refunded: None,
            });
        }
        let refunded = client_address(state, headers)
            .map(|client| limit_key(&[b"login-client", client.as_bytes()]));
        if let Some(client) = &refunded
            && !state
                .repository
                .reserve_client_login_attempt(client)
                .await?
        {
            return Err(ApiError::rate_limited());
        }
        // Password credentials are global to the account. Including the
        // selected workspace would let an attacker multiply guesses by
        // cycling public workspaces, even ones the victim never joined.
        let cleared = digest_login_key(email);
        if !state.repository.reserve_login_attempt(&cleared).await? {
            return Err(ApiError::rate_limited());
        }
        Ok(Self { cleared, refunded })
    }

    async fn succeeded(self, state: &AppState) -> Result<(), ApiError> {
        state.repository.clear_login_failures(&self.cleared).await?;
        if let Some(refunded) = &self.refunded {
            state.repository.refund_login_attempt(refunded).await?;
        }
        Ok(())
    }
}

/// A workspace the signed-in account may choose.
#[derive(Serialize, schemars::JsonSchema)]
pub(in crate::http) struct WorkspaceChoice {
    id: Uuid,
    name: String,
    login_identifier: String,
    /// Whether the account may use its password there; otherwise it signs
    /// in through the workspace's provider.
    password_allowed: bool,
    oidc: Option<super::DiscoveryOidc>,
}

fn workspace_choice(state: &AppState, workspace: AccountWorkspace) -> WorkspaceChoice {
    WorkspaceChoice {
        id: workspace.id,
        name: workspace.name,
        login_identifier: workspace.login_identifier,
        password_allowed: workspace.password_allowed,
        // A provider is unusable on a deployment without a callback.
        oidc: workspace
            .provider
            .filter(|_| state.oidc.is_some() && !state.demo_mode)
            .map(|display_name| super::DiscoveryOidc { display_name }),
    }
}

/// What a sign-in request answers: the session it started, or the step it
/// still needs. Only the API description uses this type.
#[derive(schemars::JsonSchema)]
#[schemars(untagged)]
#[allow(dead_code)]
pub(in crate::http) enum SignInResponse {
    Session(Box<super::responses::SessionResponse>),
    Pending(PendingStep),
}

/// A sign-in that needs another step before it has a session.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(tag = "sign_in_step", rename_all = "snake_case")]
pub(in crate::http) enum PendingStep {
    /// Send a two-step code to `POST /auth/login/two-step`.
    TwoStep {
        ticket: String,
        expires_at: DateTime<Utc>,
    },
    /// Send one of `workspaces` to `POST /auth/login/workspace`.
    ChooseWorkspace {
        ticket: String,
        expires_at: DateTime<Utc>,
        workspaces: Vec<WorkspaceChoice>,
    },
}

/// A ticket's secret, as the client holds it.
struct Ticket {
    secret: SessionSecret,
    expires_at: DateTime<Utc>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::http) struct TwoStepRequest {
    ticket: String,
    code: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::http) struct ChooseWorkspaceRequest {
    ticket: String,
    workspace_id: Uuid,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::http) struct SwitchWorkspaceRequest {
    workspace_id: Uuid,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(in crate::http) struct AccountWorkspaceEntry {
    #[serde(flatten)]
    workspace: WorkspaceChoice,
    /// The session's workspace.
    current: bool,
    /// `POST /auth/workspaces/switch` can move this session there; other
    /// workspaces need a sign-in of their own.
    switchable: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(in crate::http) struct AccountWorkspaces {
    workspaces: Vec<AccountWorkspaceEntry>,
}

fn ticket_digest(value: String) -> Result<SessionDigest, ApiError> {
    SessionSecret::from_delivery_value(value)
        .map(|secret| secret.digest())
        .map_err(|_| ApiError::sign_in_expired())
}

pub(in crate::http) async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<JsonResponse<SignInResponse>, ApiError> {
    let result = password_step(&state, &headers, request).await;
    SignInOutcome::of(&result).count(SessionAuthMethod::LocalPassword);
    result.map(JsonResponse::new)
}

async fn password_step(
    state: &AppState,
    headers: &HeaderMap,
    request: LoginRequest,
) -> Result<Response, ApiError> {
    // A sign-in may name its workspace; an unknown one fails like a wrong
    // password, before any budget is spent.
    let named = match request.login_identifier.as_deref() {
        Some(identifier) => Some(
            state
                .repository
                .discover_workspace(&identifier.trim().to_lowercase())
                .await?
                .ok_or_else(ApiError::invalid_credentials)?
                .id,
        ),
        None => None,
    };
    let email = request.email.trim().to_lowercase();
    let throttle = Throttle::reserve(state, headers, &email).await?;
    let credential = state
        .repository
        .local_login_credential(&email)
        .await?
        .filter(|credential| credential.active);
    let hash = credential
        .as_ref()
        .map(|credential| credential.password_hash.clone());
    let (true, Some(credential)) = (
        password::verify_password(hash, request.password).await?,
        credential,
    ) else {
        return Err(ApiError::invalid_credentials());
    };
    throttle.succeeded(state).await?;
    // Only someone who knows the password learns anything below.
    let invitation_digest = request
        .invitation_secret
        .as_deref()
        .map(crate::http::oidc::digest);
    let named = match &invitation_digest {
        Some(invitation_digest) => {
            let (invited, _) = state
                .repository
                .invitation_login_identifier(invitation_digest)
                .await?
                .ok_or(RepositoryError::InvitationInvalid)?;
            if named.is_some_and(|named| named != invited) {
                return Err(RepositoryError::InvitationInvalid.into());
            }
            Some(invited)
        }
        None => named,
    };
    let two_step_required = state
        .repository
        .two_step_enabled(credential.user_id)
        .await?;
    let ticket = Ticket {
        secret: SessionSecret::generate(),
        expires_at: Utc::now() + Duration::minutes(SIGN_IN_TICKET_LIFETIME_MINUTES),
    };
    let digest = ticket.secret.digest();
    state
        .repository
        .create_sign_in_ticket(&NewSignInTicket {
            id: Uuid::new_v4(),
            digest: &digest,
            credential: &credential,
            workspace_id: named,
            invitation_digest: invitation_digest.as_deref(),
            two_step_required,
            expires_at: ticket.expires_at,
        })
        .await?;
    if two_step_required {
        return Ok(Json(PendingStep::TwoStep {
            ticket: ticket.secret.expose_for_delivery().to_owned(),
            expires_at: ticket.expires_at,
        })
        .into_response());
    }
    let ticket_state = state
        .repository
        .sign_in_ticket(&digest)
        .await?
        .ok_or_else(ApiError::sign_in_expired)?;
    after_authentication(state, headers, ticket, ticket_state).await
}

/// Signs in once every step is done: to the named workspace, or the only
/// one the account can use its password in. Otherwise asks for a choice.
async fn after_authentication(
    state: &AppState,
    headers: &HeaderMap,
    ticket: Ticket,
    ticket_state: SignInTicket,
) -> Result<Response, ApiError> {
    let digest = ticket.secret.digest();
    if let Some(workspace_id) = ticket_state.workspace_id {
        return complete(state, headers, &digest, &ticket_state, workspace_id).await;
    }
    let workspaces = state
        .repository
        .account_workspaces(ticket_state.user_id)
        .await?;
    match workspaces.as_slice() {
        [] => Err(RepositoryError::NoActiveWorkspace.into()),
        [only] if only.password_allowed => {
            complete(state, headers, &digest, &ticket_state, only.id).await
        }
        _ => Ok(Json(PendingStep::ChooseWorkspace {
            ticket: ticket.secret.expose_for_delivery().to_owned(),
            expires_at: ticket.expires_at,
            workspaces: workspaces
                .into_iter()
                .map(|workspace| workspace_choice(state, workspace))
                .collect(),
        })
        .into_response()),
    }
}

/// Spends the ticket on a session and remembers this browser.
async fn complete(
    state: &AppState,
    headers: &HeaderMap,
    digest: &SessionDigest,
    ticket: &SignInTicket,
    workspace_id: Uuid,
) -> Result<Response, ApiError> {
    let (session, csrf, expires_at) = issue_session();
    let ticket = state
        .repository
        .for_workspace(workspace_id)
        .audited_as_password_sign_in(ticket.user_id, ticket.two_step_method)
        .complete_sign_in_ticket(
            digest,
            workspace_id,
            Uuid::new_v4(),
            &session.digest(),
            &csrf.digest(),
            expires_at,
        )
        .await
        .map_err(|error| match error {
            RepositoryError::NotFound(crate::repository::SIGN_IN_TICKET) => {
                ApiError::sign_in_expired()
            }
            // A workspace the account does not belong to is answered like
            // one that does not exist.
            RepositoryError::NotFound(_) => ApiError::not_found("workspace"),
            error => error.into(),
        })?;
    let mut response = session_response(
        state,
        ticket.user_id,
        workspace_id,
        state
            .repository
            .workspace_login_identifier(workspace_id)
            .await?,
        &session,
        &csrf,
    )
    .await?;
    let device = device_secret(headers).unwrap_or_else(SessionSecret::generate);
    state
        .repository
        .remember_sign_in_device(
            &device.digest(),
            ticket.user_id,
            Utc::now() + SIGN_IN_DEVICE_LIFETIME,
        )
        .await?;
    response.headers_mut().append(
        header::SET_COOKIE,
        device_cookie(device.expose_for_delivery(), state.session_cookie_secure),
    );
    Ok(response)
}

/// `POST /auth/login/two-step`, public: the second step of a sign-in.
pub(in crate::http) async fn login_two_step(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<TwoStepRequest>,
) -> Result<JsonResponse<SignInResponse>, ApiError> {
    let result = two_step_step(&state, &headers, request).await;
    SignInOutcome::of(&result).count(SessionAuthMethod::LocalPassword);
    result.map(JsonResponse::new)
}

async fn two_step_step(
    state: &AppState,
    headers: &HeaderMap,
    request: TwoStepRequest,
) -> Result<Response, ApiError> {
    let secret = SessionSecret::from_delivery_value(request.ticket)
        .map_err(|_| ApiError::sign_in_expired())?;
    let digest = secret.digest();
    let ticket_state = state
        .repository
        .sign_in_ticket(&digest)
        .await?
        .filter(|ticket| ticket.two_step_required && ticket.two_step_method.is_none())
        .ok_or_else(ApiError::sign_in_expired)?;
    let user_key = two_step_key(ticket_state.user_id);
    if !state.repository.reserve_two_step_attempt(&user_key).await? {
        return Err(ApiError::rate_limited());
    }
    match state
        .repository
        .verify_sign_in_ticket_two_step(&digest, &request.code)
        .await?
    {
        TicketTwoStep::Verified(_) => {}
        TicketTwoStep::Invalid => {
            tracing::info!(user_id = %ticket_state.user_id, "two-step code rejected at sign-in");
            return Err(RepositoryError::TwoStepCodeInvalid.into());
        }
        TicketTwoStep::Exhausted => {
            tracing::info!(user_id = %ticket_state.user_id, "sign-in ended after too many two-step codes");
            return Err(ApiError::sign_in_expired());
        }
    };
    state.repository.refund_login_attempt(&user_key).await?;
    let ticket_state = state
        .repository
        .sign_in_ticket(&digest)
        .await?
        .ok_or_else(ApiError::sign_in_expired)?;
    let ticket = Ticket {
        secret,
        expires_at: ticket_state.expires_at,
    };
    after_authentication(state, headers, ticket, ticket_state).await
}

/// `POST /auth/login/workspace`, public: the workspace a sign-in that passed
/// every other step enters.
pub(in crate::http) async fn login_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ChooseWorkspaceRequest>,
) -> Result<JsonResponse<SignInResponse>, ApiError> {
    let result = async {
        let digest = ticket_digest(request.ticket)?;
        let ticket = state
            .repository
            .sign_in_ticket(&digest)
            .await?
            .filter(SignInTicket::authenticated)
            .ok_or_else(ApiError::sign_in_expired)?;
        complete(&state, &headers, &digest, &ticket, request.workspace_id).await
    }
    .await;
    SignInOutcome::of(&result).count(SessionAuthMethod::LocalPassword);
    result.map(JsonResponse::new)
}

/// `GET /auth/workspaces`: the signed-in account's workspaces, for switching.
pub(in crate::http) async fn account_workspaces(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(session): AuthenticatedSession,
    ActiveWorkspace(current): ActiveWorkspace,
) -> Result<Json<AccountWorkspaces>, ApiError> {
    let password_session = state
        .repository
        .browser_session_auth_method(&session)
        .await?
        == Some(SessionAuthMethod::LocalPassword);
    let workspaces = state.repository.account_workspaces(user_id).await?;
    Ok(Json(AccountWorkspaces {
        workspaces: workspaces
            .into_iter()
            .map(|workspace| {
                let current = workspace.id == current;
                AccountWorkspaceEntry {
                    switchable: !current && password_session && workspace.password_allowed,
                    current,
                    workspace: workspace_choice(&state, workspace),
                }
            })
            .collect(),
    }))
}

/// `POST /auth/workspaces/switch`: replaces the browser session by one in
/// another of the account's workspaces.
pub(in crate::http) async fn switch_workspace(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(previous): AuthenticatedSession,
    ApiJson(request): ApiJson<SwitchWorkspaceRequest>,
) -> Result<JsonResponse<SessionResponse>, ApiError> {
    let (session, csrf, expires_at) = issue_session();
    state
        .repository
        .for_workspace(request.workspace_id)
        .audited_as_workspace_switch(user_id)
        .switch_browser_session(&WorkspaceSwitch {
            previous: &previous,
            target_workspace_id: request.workspace_id,
            id: Uuid::new_v4(),
            session: &session.digest(),
            csrf: &csrf.digest(),
            expires_at,
        })
        .await
        .map_err(|error| match error {
            RepositoryError::NotFound(_) => ApiError::not_found("workspace"),
            error => error.into(),
        })?;
    session_response(
        &state,
        user_id,
        request.workspace_id,
        state
            .repository
            .workspace_login_identifier(request.workspace_id)
            .await?,
        &session,
        &csrf,
    )
    .await
    .map(JsonResponse::new)
}

#[cfg(test)]
mod tests {
    use super::limit_key;

    #[test]
    fn limit_key_parts_cannot_run_together() {
        assert_ne!(
            limit_key(&[b"device", b"ab", b"c"]).as_ref(),
            limit_key(&[b"device", b"a", b"bc"]).as_ref()
        );
        assert_eq!(
            limit_key(&[b"x", b"y"]).as_ref(),
            limit_key(&[b"x", b"y"]).as_ref()
        );
    }
}
