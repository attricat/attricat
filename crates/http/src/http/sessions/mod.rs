use crate::repository::ErrorCode;
use attricat_domain::states::{PasswordSignIn, SessionAuthMethod};
use axum::{Extension, Json, extract::State, response::Response};
use chrono::{Duration, Utc};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::ApiJson,
    sign_in_metrics::SignInOutcome,
};
use crate::{
    account::{
        ActionTokenSecret, LifecycleActionPurpose, SessionDigest, SessionSecret, validate_password,
    },
    constants::SESSION_LIFETIME_HOURS,
    repository::{DiscoveredWorkspace, RepositoryError, STALE_PASSWORD_CREDENTIAL},
};

mod access;
mod password;
mod responses;
pub(super) use access::check_access;
pub(super) use password::hash_password;
use responses::{
    SessionResponse, clear_session_response, session_response, session_response_payload,
};
pub(super) use responses::{onboarding_session_response, session_redirect};

const PASSWORD_RESET_LIFETIME_MINUTES: i64 = 30;

#[derive(Deserialize)]
pub(super) struct LoginRequest {
    login_identifier: String,
    email: String,
    password: String,
    /// Accepts this invitation to the workspace while signing in to it.
    #[serde(default)]
    invitation_secret: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct DiscoveryRequest {
    login_identifier: String,
}

#[derive(Deserialize)]
pub(super) struct PasswordResetRequest {
    email: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PasswordChangeRequest {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize)]
pub(super) struct PasswordResetConfirmation {
    token: String,
    password: String,
}

/// Per-user display preferences. Every field is required so a request states
/// the full preference set; later preferences are added here.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreferencesRequest {
    time_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DisplayNameRequest {
    display_name: String,
}

const DISPLAY_NAME_MIN_CHARS: usize = 2;
const DISPLAY_NAME_MAX_CHARS: usize = 64;

#[derive(serde::Serialize)]
pub(super) struct DiscoveryOidc {
    display_name: String,
}

#[derive(serde::Serialize)]
pub(super) struct DiscoveryResponse {
    login_identifier: String,
    /// The workspace's display name, shown on its sign-in page.
    name: String,
    sign_in_methods: Vec<&'static str>,
    /// The workspace's enabled identity provider.
    oidc: Option<DiscoveryOidc>,
    /// Only owners may sign in with a password.
    password_restricted: bool,
}

/// Seeded accounts of a demo or development deployment, one per built-in
/// role and sharing one password. These values are deliberately public.
#[derive(Clone, Debug, serde::Serialize)]
pub struct SampleLogins {
    /// The deployment is a public demo with no other workspace.
    pub demo: bool,
    pub login_identifier: String,
    pub password: String,
    /// Ordered from least to most privileged.
    pub accounts: Vec<SampleAccount>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SampleAccount {
    pub role: String,
    pub email: String,
}

/// Returns `null` unless the deployment seeds sample accounts.
pub(super) async fn sample_logins(State(state): State<AppState>) -> Json<Option<SampleLogins>> {
    Json(state.sample_logins)
}

/// The workspace an identifier names. Only misses count: everyone in a
/// workspace shares its identifier, so counting hits would let a busy morning,
/// or anyone at all, block sign-in.
pub(super) async fn discover_workspace(
    state: &AppState,
    identifier: &str,
) -> Result<DiscoveredWorkspace, ApiError> {
    if let Some(workspace) = state.repository.discover_workspace(identifier).await? {
        return Ok(workspace);
    }
    let rate_key = digest_login_key(identifier);
    Err(
        if state
            .repository
            .reserve_workspace_discovery_attempt(&rate_key)
            .await?
        {
            ApiError::not_found("workspace")
        } else {
            ApiError::rate_limited()
        },
    )
}

pub(super) async fn discover(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<DiscoveryRequest>,
) -> Result<Json<DiscoveryResponse>, ApiError> {
    let identifier = request.login_identifier.trim().to_lowercase();
    let workspace = discover_workspace(&state, &identifier).await?;
    let options = state.repository.sign_in_options(workspace.id).await?;
    // A provider is unusable on a deployment without a callback.
    let provider = options.provider.filter(|_| state.oidc.is_some());
    let mut sign_in_methods = vec![SessionAuthMethod::LocalPassword.as_str()];
    if provider.is_some() {
        sign_in_methods.push(SessionAuthMethod::Oidc.as_str());
    }
    Ok(Json(DiscoveryResponse {
        login_identifier: workspace.login_identifier,
        name: workspace.name,
        sign_in_methods,
        oidc: provider.map(|display_name| DiscoveryOidc { display_name }),
        password_restricted: options.password_sign_in == PasswordSignIn::Owners,
    }))
}

/// Always returns 204 so callers cannot determine whether an address has a
/// resettable local credential. Opaque token values only cross the mail boundary.
pub(super) async fn request_password_reset(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<PasswordResetRequest>,
) -> Result<axum::http::StatusCode, ApiError> {
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    let email = request.email.trim().to_lowercase();
    let rate_key = digest_login_key(&email);
    if !state
        .repository
        .reserve_password_reset_attempt(&rate_key)
        .await?
    {
        return Ok(axum::http::StatusCode::NO_CONTENT);
    }
    let credential = state.repository.local_login_credential(&email).await?;
    let Some(credential) =
        credential.filter(|credential| credential.active && credential.email_verified)
    else {
        return Ok(axum::http::StatusCode::NO_CONTENT);
    };
    // The repository captures the user's current security and credential
    // versions when it stores the token.
    let secret = ActionTokenSecret::generate();
    state
        .repository
        .issue_lifecycle_token(
            Uuid::new_v4(),
            credential.user_id,
            LifecycleActionPurpose::PasswordReset.as_str(),
            secret.digest().as_ref(),
            Utc::now() + Duration::minutes(PASSWORD_RESET_LIFETIME_MINUTES),
        )
        .await?;
    let reset_url = super::members::action_url(
        &state.password_reset_url,
        &[("token", secret.expose_for_delivery())],
    )?;
    // Neither a delivery failure nor the time delivery takes may change the
    // response, since only real, verified accounts get this far.
    let mail_delivery = state.mail_delivery.clone();
    tokio::spawn(async move {
        if let Err(error) = mail_delivery
            .deliver_password_reset(&email, &reset_url)
            .await
        {
            tracing::error!(%error, "password reset email delivery failed");
        }
    });
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub(super) async fn confirm_password_reset(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<PasswordResetConfirmation>,
) -> Result<axum::http::StatusCode, ApiError> {
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    let secret = ActionTokenSecret::from_delivery_value(request.token)
        .map_err(|_| ApiError::password_reset_invalid())?;
    validate_password(&request.password).map_err(ApiError::password_policy)?;
    let password_hash = hash_password(request.password).await?;
    state
        .repository
        .consume_password_reset(&secret.digest(), &password_hash)
        .await
        .map_err(|error| match error {
            RepositoryError::NotFound(_) => ApiError::password_reset_invalid(),
            error => error.into(),
        })?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// `POST /auth/password`: changes the signed-in account's own password. The
/// caller proves the current one, and wrong guesses count toward the same
/// limit as sign-in, so a borrowed session cannot be used to guess it. Every
/// other browser session ends; this one is replaced so the caller stays
/// signed in. Personal API tokens keep working.
pub(super) async fn change_password(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(_): AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiJson(request): ApiJson<PasswordChangeRequest>,
) -> Result<Response, ApiError> {
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    if !state
        .repository
        .may_use_local_password(user_id, workspace_id)
        .await?
    {
        return Err(ApiError::password_not_available());
    }
    let email = state.repository.user_account(user_id).await?.email;
    let rate_key = digest_login_key(&email);
    if !state.repository.reserve_login_attempt(&rate_key).await? {
        return Err(ApiError::rate_limited());
    }
    let credential = state
        .repository
        .local_login_credential(&email)
        .await?
        .filter(|credential| credential.active && credential.user_id == user_id)
        .ok_or_else(ApiError::password_not_available)?;
    if !password::verify_password(
        Some(credential.password_hash.clone()),
        request.current_password.clone(),
    )
    .await?
    {
        return Err(ApiError::current_password_incorrect());
    }
    state.repository.clear_login_failures(&rate_key).await?;
    if request.new_password == request.current_password {
        return Err(ApiError::password_unchanged());
    }
    validate_password(&request.new_password).map_err(ApiError::password_policy)?;
    let password_hash = hash_password(request.new_password).await?;
    let (session, csrf, expires_at) = issue_session();
    state
        .repository
        .for_workspace(workspace_id)
        .audited_as_password_change(user_id)
        .change_local_password(
            &credential,
            workspace_id,
            &password_hash,
            Uuid::new_v4(),
            &session.digest(),
            &csrf.digest(),
            expires_at,
        )
        .await
        // Another change won the race, so the proven password is stale.
        .map_err(|error| match error {
            RepositoryError::NotFound(subject) if subject == STALE_PASSWORD_CREDENTIAL => {
                ApiError::current_password_incorrect()
            }
            // The membership or workspace went away during the change: the
            // answer authentication gives the next request.
            RepositoryError::NotFound(_) => ApiError::forbidden(),
            error => error.into(),
        })?;
    // The change is committed; how long the notice takes must not hold it up.
    let mail_delivery = state.mail_delivery.clone();
    tokio::spawn(async move {
        if let Err(error) = mail_delivery.deliver_password_changed(&email).await {
            tracing::error!(%error, "password changed notice delivery failed");
        }
    });
    session_response(
        &state,
        user_id,
        workspace_id,
        state
            .repository
            .workspace_login_identifier(workspace_id)
            .await?,
        &session,
        &csrf,
        state.session_cookie_secure,
        SESSION_LIFETIME_HOURS,
    )
    .await
}

pub(super) async fn login(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Response, ApiError> {
    let result = password_sign_in(&state, request).await;
    SignInOutcome::of(&result).count(SessionAuthMethod::LocalPassword);
    result
}

async fn password_sign_in(state: &AppState, request: LoginRequest) -> Result<Response, ApiError> {
    let identifier = request.login_identifier.trim().to_lowercase();
    let workspace = state
        .repository
        .discover_workspace(&identifier)
        .await?
        .ok_or_else(ApiError::invalid_credentials)?;
    let email = request.email.trim().to_lowercase();
    // Password credentials are global to the account. Including the selected
    // workspace lets an attacker multiply guesses by cycling public workspaces,
    // even workspaces the victim has never joined.
    let rate_key = digest_login_key(&email);
    if !state.repository.reserve_login_attempt(&rate_key).await? {
        return Err(ApiError::rate_limited());
    }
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
    state.repository.clear_login_failures(&rate_key).await?;
    // Issuing checks any password restriction, after the password itself so
    // that it reveals nothing to a stranger.
    let (session, csrf, expires_at) = issue_session();
    let repository = state
        .repository
        .for_workspace(workspace.id)
        .audited_as_sign_in(
            credential.user_id,
            SessionAuthMethod::LocalPassword.as_str(),
        );
    match request.invitation_secret {
        Some(secret) => {
            repository
                .accept_invitation_with_password(
                    Uuid::new_v4(),
                    &credential,
                    workspace.id,
                    &super::oidc::digest(&secret),
                    &session.digest(),
                    &csrf.digest(),
                    expires_at,
                )
                .await?
        }
        None => {
            repository
                .issue_login_session(
                    Uuid::new_v4(),
                    &credential,
                    workspace.id,
                    &session.digest(),
                    &csrf.digest(),
                    expires_at,
                )
                .await?
        }
    }
    session_response(
        state,
        credential.user_id,
        workspace.id,
        workspace.login_identifier,
        &session,
        &csrf,
        state.session_cookie_secure,
        SESSION_LIFETIME_HOURS,
    )
    .await
}

pub(super) async fn current_session(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<Json<SessionResponse>, ApiError> {
    let mut session = session_response_payload(&state, user_id, workspace_id).await?;
    if let Some(token_id) = token_id {
        let permissions = state
            .repository
            .personal_api_token_permissions(token_id)
            .await?;
        session.restrict_to_permissions(&permissions);
    }
    Ok(Json(session))
}

/// Display preferences and the name belong to the account, which every one of
/// its workspaces sees, so one workspace's sign-in cannot speak for the others.
async fn require_account_authority(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
    session: Option<Extension<AuthenticatedSession>>,
) -> Result<(), ApiError> {
    let session = session.map(|Extension(AuthenticatedSession(digest))| digest);
    if state
        .repository
        .may_change_account_data(user_id, workspace_id, session.as_ref())
        .await?
    {
        Ok(())
    } else {
        Err(RepositoryError::AccountChangeRefused.into())
    }
}

pub(super) async fn update_preferences(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: Option<Extension<AuthenticatedSession>>,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<PreferencesRequest>,
) -> Result<Json<SessionResponse>, ApiError> {
    require_account_authority(&state, user_id, workspace_id, session).await?;
    let time_zone = request
        .time_zone
        .map(|zone| validate_time_zone(&zone))
        .transpose()?;
    repository
        .update_user_preferences(user_id, time_zone.as_deref())
        .await?;
    current_session(
        State(state),
        AuthenticatedPrincipal(user_id, token_id),
        ActiveWorkspace(workspace_id),
    )
    .await
}

pub(super) async fn update_display_name(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: Option<Extension<AuthenticatedSession>>,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<DisplayNameRequest>,
) -> Result<Json<SessionResponse>, ApiError> {
    require_account_authority(&state, user_id, workspace_id, session).await?;
    validate_display_name(&request.display_name)?;
    repository
        .update_user_display_name(user_id, &request.display_name)
        .await?;
    current_session(
        State(state),
        AuthenticatedPrincipal(user_id, token_id),
        ActiveWorkspace(workspace_id),
    )
    .await
}

pub(super) async fn clear_display_name(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: Option<Extension<AuthenticatedSession>>,
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<SessionResponse>, ApiError> {
    require_account_authority(&state, user_id, workspace_id, session).await?;
    repository.clear_user_display_name(user_id).await?;
    current_session(
        State(state),
        AuthenticatedPrincipal(user_id, token_id),
        ActiveWorkspace(workspace_id),
    )
    .await
}

/// Display names are letters and digits in words separated by spaces, with no
/// leading or trailing space. Input is never trimmed, so the stored value is
/// exactly what the user submitted.
pub(super) fn validate_display_name(name: &str) -> Result<(), ApiError> {
    let length = name.chars().count();
    // One code covers every rule, since the UI states them together.
    let invalid = |message: &str| {
        ApiError::unprocessable(ErrorCode::InvalidDisplayName, message).with_details(
            serde_json::json!({ "min": DISPLAY_NAME_MIN_CHARS, "max": DISPLAY_NAME_MAX_CHARS }),
        )
    };
    if !(DISPLAY_NAME_MIN_CHARS..=DISPLAY_NAME_MAX_CHARS).contains(&length) {
        return Err(invalid(&format!(
            "display name must be {DISPLAY_NAME_MIN_CHARS} to {DISPLAY_NAME_MAX_CHARS} characters"
        )));
    }
    if !name.chars().all(|c| c.is_alphanumeric() || c == ' ') {
        return Err(invalid(
            "display name may contain only letters, digits, and spaces",
        ));
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Err(invalid("display name cannot start or end with a space"));
    }
    Ok(())
}

/// Accepts canonical IANA names (including `UTC`) and returns the
/// database's canonical spelling so equivalent inputs store identically.
fn validate_time_zone(zone: &str) -> Result<String, ApiError> {
    zone.parse::<chrono_tz::Tz>()
        .map(|zone| zone.name().to_owned())
        .map_err(|_| ApiError::invalid_input(format!("unknown IANA time zone: {zone}")))
}

pub(super) async fn logout(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(session): AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<Response, ApiError> {
    state
        .repository
        .for_workspace(workspace_id)
        .audited_as_sign_out(user_id)
        .revoke_browser_session(&session, workspace_id)
        .await?;
    Ok(clear_session_response(state.session_cookie_secure))
}

pub(super) async fn renew(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(previous): AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<Response, ApiError> {
    let (session, csrf, expires_at) = issue_session();
    state
        .repository
        .rotate_browser_session(
            &previous,
            Uuid::new_v4(),
            &session.digest(),
            &csrf.digest(),
            workspace_id,
            expires_at,
        )
        .await
        // The session passed authorization, so it reached its maximum age:
        // the client must sign in again, as for an expired session.
        .map_err(|error| match error {
            RepositoryError::NotFound(_) => ApiError::unauthenticated(),
            error => error.into(),
        })?;
    session_response(
        &state,
        user_id,
        workspace_id,
        state
            .repository
            .workspace_login_identifier(workspace_id)
            .await?,
        &session,
        &csrf,
        state.session_cookie_secure,
        SESSION_LIFETIME_HOURS,
    )
    .await
}

pub(super) fn issue_session() -> (SessionSecret, SessionSecret, chrono::DateTime<Utc>) {
    (
        SessionSecret::generate(),
        SessionSecret::generate(),
        Utc::now() + Duration::hours(SESSION_LIFETIME_HOURS),
    )
}

pub(super) fn digest_login_key(value: &str) -> SessionDigest {
    SessionDigest::from_slice(&Sha256::digest(value.as_bytes())).expect("sha256 is 32 bytes")
}

#[cfg(test)]
mod tests {
    use super::{validate_display_name, validate_time_zone};

    #[test]
    fn display_name_validation_accepts_letters_digits_and_inner_spaces() {
        for valid in [
            "Al",
            "Ada Lovelace",
            "R2 D2",
            "Łukasz Żółć",
            "x  y",
            &"a".repeat(64),
        ] {
            assert!(validate_display_name(valid).is_ok(), "{valid:?}");
        }
        for invalid in [
            "",
            "A",
            " Ada",
            "Ada ",
            "  ",
            "Ada\tLovelace",
            "Ada\nLovelace",
            "Ada-Lovelace",
            "ada@example.test",
            "Ada_",
            &"a".repeat(65),
        ] {
            assert!(validate_display_name(invalid).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn time_zone_validation_accepts_iana_names_and_rejects_others() {
        assert_eq!(
            validate_time_zone("Europe/Warsaw").unwrap(),
            "Europe/Warsaw"
        );
        assert_eq!(validate_time_zone("UTC").unwrap(), "UTC");
        for invalid in ["", "Mars/Olympus", "+02:00", "europe warsaw"] {
            assert!(validate_time_zone(invalid).is_err(), "{invalid}");
        }
    }
}
