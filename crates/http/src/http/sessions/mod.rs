use crate::http::openapi::EmptyResponse;
use crate::http::openapi::JsonResponse;
use crate::repository::ErrorCode;
use attricat_domain::states::{PasswordSignIn, SessionAuthMethod};
use axum::response::NoContent;
use axum::{Extension, Json, extract::State};
use chrono::{Duration, Utc};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiQuery},
};
use crate::{
    account::{
        ActionTokenSecret, LifecycleActionPurpose, SessionDigest, SessionSecret, validate_password,
    },
    constants::SESSION_LIFETIME_HOURS,
    repository::{
        AccountErasureActor, DiscoveredWorkspace, RepositoryError, STALE_PASSWORD_CREDENTIAL,
    },
};

mod access;
mod password;
mod preferences;
mod responses;
mod sign_in;
pub(super) use access::check_access;
pub(super) use password::hash_password;
pub(super) use preferences::{update_preferences, validate_format_locale, validate_time_zone};
pub(in crate::http) use responses::{OnboardingSessionResponse, SessionResponse};
use responses::{clear_session_response, session_response, session_response_payload};
pub(super) use responses::{onboarding_session_response, session_redirect};
pub(super) use sign_in::{
    account_workspaces, client_address, login, login_two_step, login_workspace, switch_workspace,
    two_step_key,
};

const PASSWORD_RESET_LIFETIME_MINUTES: i64 = 30;

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct LoginRequest {
    /// Names the workspace to sign in to. Without it the account's
    /// workspaces are offered once the password, and any second step, is
    /// proven.
    #[serde(default)]
    login_identifier: Option<String>,
    email: String,
    password: String,
    /// Accepts this invitation to the workspace while signing in to it.
    #[serde(default)]
    invitation_secret: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct DiscoveryRequest {
    login_identifier: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct PasswordResetRequest {
    email: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PasswordChangeRequest {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AccountDeletionRequest {
    /// Required when the account has a password it may use here.
    #[serde(default)]
    current_password: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PasswordResetInspection {
    token: String,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct PasswordResetAccount {
    email: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct PasswordResetConfirmation {
    token: String,
    password: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DisplayNameRequest {
    display_name: String,
}

const DISPLAY_NAME_MIN_CHARS: usize = 2;
const DISPLAY_NAME_MAX_CHARS: usize = 64;

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct DiscoveryOidc {
    pub(super) display_name: String,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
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

/// Seeded accounts of a demo or development deployment, or of a demo
/// workspace, one per built-in role and sharing one password. These values
/// are deliberately public.
#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct SampleLogins {
    /// The workspace is a public demo: visitors share these accounts, so the
    /// sign-in page starts at the editor and offers no password reset.
    pub demo: bool,
    pub login_identifier: String,
    pub password: String,
    /// Ordered from least to most privileged.
    pub accounts: Vec<SampleAccount>,
}

#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct SampleAccount {
    pub role: String,
    pub email: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SampleLoginsQuery {
    /// The sign-in page's workspace.
    #[serde(default)]
    login_identifier: Option<String>,
}

/// Without an identifier, the deployment's sample accounts, or `null` unless
/// it seeds them. With one, the sample accounts of that workspace: the
/// deployment's when it names the bootstrap workspace, a demo workspace's
/// that the operator gave some, and otherwise `null`, also for an identifier
/// nobody uses, so the answer does not tell which workspaces exist.
pub(super) async fn sample_logins(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<SampleLoginsQuery>,
) -> Result<Json<Option<SampleLogins>>, ApiError> {
    let Some(identifier) = query.login_identifier else {
        return Ok(Json(state.sample_logins));
    };
    let identifier = identifier.trim().to_lowercase();
    if let Some(samples) = state
        .sample_logins
        .as_ref()
        .filter(|samples| samples.login_identifier == identifier)
    {
        return Ok(Json(Some(samples.clone())));
    }
    Ok(Json(
        state
            .repository
            .demo_sample_logins(&identifier)
            .await?
            .map(|logins| SampleLogins {
                demo: true,
                login_identifier: logins.login_identifier,
                password: logins.password,
                accounts: logins
                    .accounts
                    .into_iter()
                    .map(|account| SampleAccount {
                        role: account.role,
                        email: account.email,
                    })
                    .collect(),
            }),
    ))
}

/// The workspace an identifier names. Only misses count: everyone in a
/// workspace shares its identifier, so counting hits would let a busy morning,
/// or anyone at all, block sign-in.
pub(super) async fn discover_workspace(
    state: &AppState,
    identifier: &str,
) -> Result<DiscoveredWorkspace, ApiError> {
    if let Some(workspace) = state.repository.discover_workspace(identifier).await? {
        if workspace.suspended {
            return Err(ApiError::workspace_suspended());
        }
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
    // A provider is unusable on a deployment without a callback, and a demo
    // offers none.
    let demo = super::demo::is_demo_workspace(&state, workspace.id).await?;
    let provider = options.provider.filter(|_| state.oidc.is_some() && !demo);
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
) -> Result<NoContent, ApiError> {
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
        return Ok(NoContent);
    }
    let credential = state.repository.local_login_credential(&email).await?;
    let Some(credential) =
        credential.filter(|credential| credential.active && credential.email_verified)
    else {
        return Ok(NoContent);
    };
    // A demo account's password may be public, and its address may not be
    // anyone's mailbox: no link is sent, and the answer stays the same.
    if state.repository.is_demo_account(credential.user_id).await? {
        return Ok(NoContent);
    }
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
    Ok(NoContent)
}

async fn refuse_demo_account_email(state: &AppState, email: &str) -> Result<(), ApiError> {
    if state.repository.is_demo_account_email(email).await? {
        return Err(ApiError::disabled_in_demo());
    }
    Ok(())
}

/// `POST /auth/password-reset/inspect`: the email of the account a reset
/// link would change, without consuming it, so the reset form can name the
/// login a password manager should update. Only the link's holder, who can
/// already reset that password, learns the address. A link that is not
/// usable gets the same error the confirmation would.
pub(super) async fn inspect_password_reset(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<PasswordResetInspection>,
) -> Result<Json<PasswordResetAccount>, ApiError> {
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    let secret = ActionTokenSecret::from_delivery_value(request.token)
        .map_err(|_| ApiError::password_reset_invalid())?;
    let email = state
        .repository
        .password_reset_email(&secret.digest())
        .await?
        .ok_or_else(ApiError::password_reset_invalid)?;
    refuse_demo_account_email(&state, &email).await?;
    Ok(Json(PasswordResetAccount { email }))
}

pub(super) async fn confirm_password_reset(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<PasswordResetConfirmation>,
) -> Result<NoContent, ApiError> {
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    let secret = ActionTokenSecret::from_delivery_value(request.token)
        .map_err(|_| ApiError::password_reset_invalid())?;
    // A link issued before the account became a demo account is refused too.
    if let Some(email) = state
        .repository
        .password_reset_email(&secret.digest())
        .await?
    {
        refuse_demo_account_email(&state, &email).await?;
    }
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
    Ok(NoContent)
}

/// `POST /auth/password`: changes the signed-in account's own password. The
/// caller proves the current one, and wrong guesses count toward a limit of
/// the account's own, so a borrowed session cannot be used to guess it and
/// strangers failing to sign in cannot block it. Every
/// other browser session ends; this one is replaced so the caller stays
/// signed in. Personal API tokens keep working.
pub(super) async fn change_password(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(previous_session): AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiJson(request): ApiJson<PasswordChangeRequest>,
) -> Result<JsonResponse<SessionResponse>, ApiError> {
    super::demo::refuse_demo_account(&state, user_id, workspace_id).await?;
    if !state
        .repository
        .may_use_local_password(user_id, workspace_id)
        .await?
    {
        return Err(ApiError::password_not_available());
    }
    let email = state.repository.user_account(user_id).await?.email;
    let rate_key = sign_in::password_change_key(user_id);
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
            &previous_session,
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
    )
    .await
    .map(JsonResponse::new)
}

/// Proves the account's current password, when it has one it may use, for a
/// change that must not rest on the session alone. Wrong guesses spend the
/// budget of password changes.
pub(in crate::http) async fn verify_current_password(
    state: &AppState,
    user_id: Uuid,
    password: Option<String>,
) -> Result<(), ApiError> {
    let email = state.repository.user_account(user_id).await?.email;
    let Some(credential) = state
        .repository
        .local_login_credential(&email)
        .await?
        .filter(|credential| credential.active && credential.user_id == user_id)
    else {
        return Ok(());
    };
    let rate_key = sign_in::password_change_key(user_id);
    if !state.repository.reserve_login_attempt(&rate_key).await? {
        return Err(ApiError::rate_limited());
    }
    let Some(password) = password else {
        return Err(ApiError::current_password_incorrect());
    };
    if !password::verify_password(Some(credential.password_hash), password).await? {
        return Err(ApiError::current_password_incorrect());
    }
    state.repository.clear_login_failures(&rate_key).await?;
    Ok(())
}

pub(super) async fn current_session(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    browser_session: Option<Extension<AuthenticatedSession>>,
) -> Result<Json<SessionResponse>, ApiError> {
    let mut session = session_response_payload(&state, user_id, workspace_id).await?;
    if let Some(Extension(AuthenticatedSession(digest))) = browser_session {
        session.two_step_pending = state.repository.session_two_step_pending(&digest).await?;
    }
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
pub(in crate::http) async fn require_account_authority(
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
        None,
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
        None,
    )
    .await
}

/// `POST /auth/account/delete`: erases the signed-in person's own account,
/// in every workspace. Only a browser session may ask, under the rule for
/// every account-wide change, and an account with a password proves it
/// again, so a borrowed session cannot delete it. The account's sessions
/// end with it, this one included.
pub(super) async fn delete_account(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    session: AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiJson(request): ApiJson<AccountDeletionRequest>,
) -> Result<EmptyResponse, ApiError> {
    super::demo::refuse_demo_account(&state, user_id, workspace_id).await?;
    require_account_authority(&state, user_id, workspace_id, Some(Extension(session))).await?;
    if state
        .repository
        .may_use_local_password(user_id, workspace_id)
        .await?
    {
        verify_current_password(&state, user_id, request.current_password).await?;
    }
    state
        .repository
        .erase_account(user_id, AccountErasureActor::Account)
        .await?;
    Ok(EmptyResponse(clear_session_response(
        state.session_cookie_secure,
    )))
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

pub(super) async fn logout(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(session): AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<EmptyResponse, ApiError> {
    state
        .repository
        .for_workspace(workspace_id)
        .audited_as_sign_out(user_id)
        .revoke_browser_session(&session, workspace_id)
        .await?;
    Ok(EmptyResponse(clear_session_response(
        state.session_cookie_secure,
    )))
}

pub(super) async fn renew(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    AuthenticatedSession(previous): AuthenticatedSession,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<JsonResponse<SessionResponse>, ApiError> {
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
    )
    .await
    .map(JsonResponse::new)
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
    use super::validate_display_name;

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
}
