use axum::{
    Json,
    http::{HeaderValue, header::SET_COOKIE},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use uuid::Uuid;

use super::{ApiError, AppState, SessionSecret};
use crate::constants::{CSRF_COOKIE, SECONDS_PER_HOUR, SESSION_COOKIE, SESSION_LIFETIME_HOURS};
use attricat_domain::permissions::Permission;

#[derive(Serialize, schemars::JsonSchema)]
pub(in crate::http) struct SessionResponse {
    pub(super) user_id: Uuid,
    pub(super) display_name: Option<String>,
    pub(super) email: String,
    /// Preferred IANA time zone for rendering instants; `None` follows the
    /// client's zone. Stored instants remain UTC.
    pub(super) time_zone: Option<String>,
    /// Preferred interface language; `None` follows the installation
    /// default, then the browser.
    pub(super) language: Option<String>,
    /// Preferred color mode, `light` or `dark`; `None` follows the device.
    pub(super) color_mode: Option<String>,
    /// Preferred BCP 47 locale for formatting numbers; `None` follows the
    /// interface language. Stored and returned numbers stay plain.
    pub(super) format_locale: Option<String>,
    /// The caller's avatar in this workspace, including one still processing.
    pub(super) avatar: Option<crate::repository::OwnAvatar>,
    /// The workspace resolved by the server and bound to this session.
    pub(super) workspace_id: Uuid,
    /// The human-facing identifier for the session-bound workspace.
    pub(super) login_identifier: String,
    /// The session-bound workspace's display name.
    pub(super) workspace_name: String,
    /// The account has a password it may change here, so the profile offers
    /// it. False in demo mode, for single sign-on only accounts, and for
    /// non-owners where the workspace keeps passwords for owners.
    pub(super) password_change_available: bool,
    pub(super) capabilities: SessionCapabilities,
    /// Whether this deployment has an agent provider. Without one, nothing
    /// can run an agent, whatever the caller's permissions.
    pub(super) agents_configured: bool,
    /// Whether the operator lets this workspace use agents. When `false`,
    /// agent routes answer `agents_disabled` and the web app hides agents.
    pub(super) agents_enabled: bool,
    /// The workspace requires two-step login and this browser session has
    /// not passed it: it may only set two-step login up or prove it.
    pub(super) two_step_pending: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(in crate::http) struct OnboardingSessionResponse {
    #[serde(flatten)]
    session: SessionResponse,
    membership_id: Uuid,
}

/// Declares the session's capability flags, each reporting the workspace-wide
/// permission beside it, so the flags, the permissions read for them and a
/// token's restriction of them cannot drift apart.
macro_rules! session_capabilities {
    ($($(#[$doc:meta])* $flag:ident => $permission:ident,)+) => {
        #[derive(Serialize, schemars::JsonSchema)]
        pub(super) struct SessionCapabilities {
            $($(#[$doc])* $flag: bool,)+
        }

        /// Workspace-wide permissions reported as session capability flags.
        const CAPABILITY_PERMISSIONS: &[Permission] = &[$(Permission::$permission),+];

        impl SessionCapabilities {
            /// The flags of the permissions `holds` accepts.
            fn of(holds: impl Fn(Permission) -> bool) -> Self {
                Self {
                    $($flag: holds(Permission::$permission),)+
                }
            }

            /// Clears the flags of the permissions `permits` refuses.
            fn restrict(&mut self, permits: impl Fn(Permission) -> bool) {
                $(self.$flag &= permits(Permission::$permission);)+
            }
        }
    };
}

session_capabilities! {
    audit_read => AuditRead,
    data_health_read => DataHealthRead,
    members_manage => MembersManage,
    roles_manage => RolesManage,
    roles_grant => RolesGrant,
    tokens_manage => TokensManage,
    workspace_navigation_manage => WorkspaceNavigationManage,
    tag_colors_manage => TagColorsManage,
    usage_read => UsageRead,
    agents_manage => AgentsManage,
    workspace_manage => WorkspaceManage,
    extensions_read => ExtensionsRead,
    extensions_manage => ExtensionsManage,
    solution_packs_manage => SolutionPacksManage,
    workflows_read => WorkflowsRead,
    workflows_manage => WorkflowsManage,
    rules_read => RulesRead,
    rules_manage => RulesManage,
    records_publish => RecordsPublish,
    records_unlock => RecordsUnlock,
    records_delete => RecordsDelete,
    blueprints_write => BlueprintsWrite,
    records_write => RecordsWrite,
    /// Workspace-wide read access, which an export preview needs.
    records_read => RecordsRead,
    blueprints_publish => BlueprintsPublish,
    contexts_write => ContextsWrite,
    agents_run => AgentsRun,
}

impl SessionResponse {
    /// Limits the capabilities to those an API token's own permissions allow.
    pub(super) fn restrict_to_permissions(&mut self, permissions: &[String]) {
        self.capabilities
            .restrict(|permission| permissions.iter().any(|value| value == permission.as_str()));
    }
}

/// The session's description, with the cookies that carry a new session.
pub(super) async fn session_response(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
    login_identifier: String,
    session: &SessionSecret,
    csrf: &SessionSecret,
) -> Result<Response, ApiError> {
    let mut payload = session_response_payload_with_identifier(
        state,
        user_id,
        workspace_id,
        std::future::ready(Ok(login_identifier)),
    )
    .await?;
    payload.two_step_pending = state
        .repository
        .session_two_step_pending(&session.digest())
        .await?;
    let mut response = Json(payload).into_response();
    append_session_cookies(&mut response, session, csrf, state.session_cookie_secure);
    Ok(response)
}

pub(crate) async fn onboarding_session_response(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
    membership_id: Uuid,
    session: &SessionSecret,
    csrf: &SessionSecret,
) -> Result<Response, ApiError> {
    let mut response = Json(OnboardingSessionResponse {
        session: session_response_payload(state, user_id, workspace_id).await?,
        membership_id,
    })
    .into_response();
    append_session_cookies(&mut response, session, csrf, state.session_cookie_secure);
    Ok(response)
}

pub(super) async fn session_response_payload(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
) -> Result<SessionResponse, ApiError> {
    let login_identifier = async {
        Ok(state
            .repository
            .workspace_login_identifier(workspace_id)
            .await?)
    };
    session_response_payload_with_identifier(state, user_id, workspace_id, login_identifier).await
}

async fn session_response_payload_with_identifier(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
    login_identifier: impl Future<Output = Result<String, ApiError>>,
) -> Result<SessionResponse, ApiError> {
    // These reads are independent; run them concurrently.
    let (
        login_identifier,
        workspace_name,
        password_change_available,
        account,
        avatar,
        mut capabilities,
        demo,
        controls,
    ) = tokio::try_join!(
        login_identifier,
        async { Ok(state.repository.workspace_name(workspace_id).await?) },
        password_change_available(state, user_id, workspace_id),
        async { Ok(state.repository.user_account(user_id).await?) },
        async { Ok(state.repository.own_avatar(user_id, workspace_id).await?) },
        session_capabilities(state, user_id, workspace_id),
        super::super::demo::is_demo_workspace(state, workspace_id),
        async {
            state
                .repository
                .operator_workspace_controls(workspace_id)
                .await?
                .ok_or_else(|| ApiError::not_found("workspace"))
        },
    )?;
    // Nobody runs an agent while the operator has agents off, so the web app
    // hides every place that starts one.
    if !controls.agents_enabled {
        capabilities.restrict(|permission| permission != Permission::AgentsRun);
    }
    // A demo workspace installs no solutions, so the web app hides them.
    if demo {
        capabilities.restrict(|permission| permission != Permission::SolutionPacksManage);
    }
    Ok(SessionResponse {
        user_id,
        display_name: account.display_name,
        email: account.email,
        time_zone: account.time_zone,
        language: account.language,
        color_mode: account.color_mode,
        format_locale: account.format_locale,
        avatar,
        workspace_id,
        login_identifier,
        workspace_name,
        password_change_available,
        capabilities,
        agents_configured: state.agent_provider.is_some(),
        agents_enabled: controls.agents_enabled,
        two_step_pending: false,
    })
}

async fn password_change_available(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(
        !super::super::demo::restricts_account(state, user_id, workspace_id).await?
            && state
                .repository
                .may_use_local_password(user_id, workspace_id)
                .await?,
    )
}

async fn session_capabilities(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
) -> Result<SessionCapabilities, ApiError> {
    // One query for every flag; this runs on each login, renewal, and
    // session read.
    let granted = state
        .repository
        .workspace_permissions(user_id, workspace_id, CAPABILITY_PERMISSIONS)
        .await?;
    Ok(SessionCapabilities::of(|permission| {
        granted.contains(permission.as_str())
    }))
}

/// Sends the browser to `location` with a new session's cookies, for a sign-in
/// that finishes in a redirect.
pub(in crate::http) fn session_redirect(
    location: &str,
    session: &SessionSecret,
    csrf: &SessionSecret,
    secure: bool,
) -> Result<Response, ApiError> {
    let mut response = crate::http::conditional::see_other(location)?;
    append_session_cookies(&mut response, session, csrf, secure);
    Ok(response)
}

pub(super) fn clear_session_response(secure: bool) -> Response {
    let mut response = axum::http::StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .append(SET_COOKIE, cookie(SESSION_COOKIE, "", true, secure, 0));
    response
        .headers_mut()
        .append(SET_COOKIE, cookie(CSRF_COOKIE, "", false, secure, 0));
    response
}

fn append_session_cookies(
    response: &mut Response,
    session: &SessionSecret,
    csrf: &SessionSecret,
    secure: bool,
) {
    response.headers_mut().append(
        SET_COOKIE,
        cookie(
            SESSION_COOKIE,
            session.expose_for_delivery(),
            true,
            secure,
            SESSION_LIFETIME_HOURS,
        ),
    );
    response.headers_mut().append(
        SET_COOKIE,
        cookie(
            CSRF_COOKIE,
            csrf.expose_for_delivery(),
            false,
            secure,
            SESSION_LIFETIME_HOURS,
        ),
    );
}

fn cookie(
    name: &str,
    value: &str,
    http_only: bool,
    secure: bool,
    lifetime_hours: i64,
) -> HeaderValue {
    let mut value = format!(
        "{name}={value}; Path=/; SameSite=Lax; Max-Age={}",
        lifetime_hours * SECONDS_PER_HOUR
    );
    if http_only {
        value.push_str("; HttpOnly");
    }
    if secure {
        value.push_str("; Secure");
    }
    HeaderValue::from_str(&value).expect("base64url session cookie is a valid header")
}
