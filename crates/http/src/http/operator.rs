//! The deployment operator's API. It stands outside every workspace, so these
//! routes bypass member authorization and carry their own bearer check. They
//! do not exist unless the deployment configures an operator token.

use crate::http::lists::List;
use crate::http::openapi::{ACCEPTED, Accepted, CREATED, FileResponse, JsonResponse};
use aide::axum::{
    ApiRouter,
    routing::{delete, get, post, put},
};
use axum::response::IntoResponse as _;
use axum::response::NoContent;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::{
    AppState,
    agent_settings::UsageQuery,
    auth::bearer_credentials,
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
    identity_providers::{
        ProviderResponse, PutProviderRequest, UpdateProviderStateRequest, delete_provider,
        put_provider, read_provider, update_provider_state,
    },
    lists::{OffsetQuery, Page, offset_page},
    members::{deliver_invitation, deliverable_email, new_invitation_secrets},
    operator_solution_packs, workspace_exports,
};
use crate::{
    account::validate_password,
    repository::{
        AccountErasureActor, AgentUsageReport, AttricatRepository, ErasureWorkspace,
        NewOperatorWorkspace, OperatorWorkspace, OwnerInvitation, OwnerInvitationPolicy,
        RepositoryError, UsageLimits, WorkspaceControls, WorkspaceDeletion, WorkspaceExport,
        WorkspaceSampleLogins,
    },
};
use attricat_domain::states::WorkspaceState;

const OWNER_INVITATION_LIFETIME_DAYS: i64 = 7;
const WORKSPACE_NAME_MAX_CHARS: usize = 120;

/// The configured operator token. Only its digest stays in memory, and
/// comparing digests does not reveal the token's length.
#[derive(Clone)]
pub struct OperatorToken([u8; 32]);

impl OperatorToken {
    pub fn new(secret: &str) -> Self {
        Self(Sha256::digest(secret.as_bytes()).into())
    }

    pub(super) fn matches(&self, supplied: &str) -> bool {
        Sha256::digest(supplied.as_bytes())
            .as_slice()
            .ct_eq(&self.0)
            .into()
    }
}

/// The operator API, behind the operator token.
pub(super) fn routes(state: AppState) -> Router<AppState> {
    super::openapi::routes_without_description(documented_routes())
        .route_layer(middleware::from_fn_with_state(state, require_operator))
}

/// The operator routes without their token check, as the API description
/// reads them.
pub(super) fn documented_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route("/operator/workspaces", get(list_workspaces))
        .api_route(
            "/operator/workspaces/{workspace_id}",
            put(put_workspace)
                .get(get_workspace)
                .delete(delete_workspace),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/suspend",
            post(suspend_workspace),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/resume",
            post(resume_workspace),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/deletion",
            get(get_workspace_deletion),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/owner-invitation",
            post(replace_owner_invitation),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/agent-budget",
            get(get_agent_budget).put(put_agent_budget),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/agent-usage",
            get(get_agent_usage),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/controls",
            get(get_workspace_controls).put(put_workspace_controls),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/sample-accounts",
            get(get_sample_accounts)
                .put(put_sample_accounts)
                .delete(delete_sample_accounts),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/demo-reset",
            post(operator_solution_packs::reset_demo),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/members/{user_id}/two-step",
            delete(reset_member_two_step),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/sign-in-domains",
            get(get_sign_in_domains).put(put_sign_in_domains),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/usage-limits",
            put(put_usage_limits),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/billing-contact",
            put(put_billing_contact),
        )
        .api_route("/operator/accounts/erase", post(erase_account))
        .api_route(
            "/operator/solution-packs/catalog",
            get(operator_solution_packs::catalog),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/solution-pack-installs",
            post(operator_solution_packs::create_install),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/solution-pack-installs/{install_id}",
            get(operator_solution_packs::get_install),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/solution-pack-installs/{install_id}/abandon",
            post(operator_solution_packs::abandon_install),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/identity-provider",
            get(get_identity_provider)
                .put(put_identity_provider)
                .patch(patch_identity_provider)
                .delete(delete_identity_provider),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/exports",
            get(list_workspace_exports).post(start_workspace_export),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/exports/{workspace_export_id}",
            get(get_workspace_export),
        )
        .api_route(
            "/operator/workspaces/{workspace_id}/exports/{workspace_export_id}/download",
            get(download_workspace_export),
        )
}

async fn require_operator(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(token) = &state.operator_token else {
        return Err(ApiError::not_found("operator API"));
    };
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    if !bearer_credentials(request.headers()).is_some_and(|supplied| token.matches(supplied)) {
        return Err(ApiError::unauthenticated());
    }
    Ok(next.run(request).await)
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutWorkspaceRequest {
    name: String,
    login_identifier: String,
    owner_email: String,
    owner_display_name: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceOwnerInvitationRequest {
    owner_email: Option<String>,
    owner_display_name: Option<String>,
}

/// Creates a workspace, or finishes and confirms an earlier identical request.
/// Every step is safe to repeat, so a client retries with the same ID.
async fn put_workspace(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PutWorkspaceRequest>,
) -> Result<JsonResponse<OperatorWorkspace, CREATED>, ApiError> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > WORKSPACE_NAME_MAX_CHARS {
        return Err(ApiError::invalid_input(format!(
            "name must be 1 to {WORKSPACE_NAME_MAX_CHARS} characters"
        )));
    }
    let login_identifier = input.login_identifier.trim().to_lowercase();
    let owner_email = deliverable_email(&input.owner_email)?;
    let created = state
        .repository
        .create_operator_workspace(&NewOperatorWorkspace {
            id: workspace_id,
            name,
            login_identifier: &login_identifier,
            owner_email: &owner_email,
        })
        .await?;
    invite_owner(
        &state,
        workspace_id,
        &owner_email,
        input.owner_display_name.as_deref(),
        OwnerInvitationPolicy::KeepPending,
    )
    .await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(JsonResponse::new(
        (status, Json(load_workspace(&state, workspace_id).await?)).into_response(),
    ))
}

async fn get_workspace(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<OperatorWorkspace>, ApiError> {
    Ok(Json(load_workspace(&state, workspace_id).await?))
}

async fn list_workspaces(
    State(state): State<AppState>,
    ApiQuery(page): ApiQuery<OffsetQuery>,
) -> Result<Json<Page<OperatorWorkspace>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    Ok(Json(offset_page(
        state
            .repository
            .list_operator_workspaces(limit, offset)
            .await?,
        (limit, offset),
    )))
}

/// Every field is required, so a request that names only some cannot reset
/// the others by leaving them out: `extension_allowlist` is `null` for no
/// allowlist or an array of extension IDs.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutWorkspaceControlsRequest {
    #[serde(deserialize_with = "Option::deserialize")]
    extension_allowlist: Option<Vec<String>>,
    agents_enabled: bool,
    demo: bool,
}

async fn get_workspace_controls(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<WorkspaceControls>, ApiError> {
    state
        .repository
        .operator_workspace_controls(workspace_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("workspace"))
}

/// Replaces the workspace's extension allowlist, agent switch and demo
/// switch. Repeating the same request changes nothing.
async fn put_workspace_controls(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PutWorkspaceControlsRequest>,
) -> Result<Json<WorkspaceControls>, ApiError> {
    Ok(Json(
        state
            .repository
            .set_operator_workspace_controls(
                workspace_id,
                WorkspaceControls {
                    extension_allowlist: input.extension_allowlist,
                    agents_enabled: input.agents_enabled,
                    demo: input.demo,
                },
            )
            .await?,
    ))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutSampleAccountsRequest {
    /// The shared password; left out, a new one is generated. It is
    /// published on the workspace's sign-in page.
    #[serde(default)]
    password: Option<String>,
}

/// Characters a generated sample password is drawn from, besides the
/// separator that gives it the symbol the password policy asks for.
const SAMPLE_PASSWORD_ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
const SAMPLE_PASSWORD_GROUPS: usize = 3;
const SAMPLE_PASSWORD_GROUP_CHARS: usize = 4;
const SAMPLE_PASSWORD_SEPARATOR: char = '-';

/// A password visitors can type: groups of letters and digits joined by a
/// separator. Drawn again in the rare case it has no digit.
fn generated_sample_password() -> String {
    use rand::{TryRng as _, rngs::SysRng};
    loop {
        let mut bytes = [0_u8; SAMPLE_PASSWORD_GROUPS * SAMPLE_PASSWORD_GROUP_CHARS];
        SysRng
            .try_fill_bytes(&mut bytes)
            .expect("the operating system random generator is available");
        // 256 is a multiple of the alphabet's 32 characters, so each is
        // equally likely.
        let password = bytes
            .chunks(SAMPLE_PASSWORD_GROUP_CHARS)
            .map(|group| {
                group
                    .iter()
                    .map(|byte| {
                        char::from(
                            SAMPLE_PASSWORD_ALPHABET
                                [usize::from(*byte) % SAMPLE_PASSWORD_ALPHABET.len()],
                        )
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(&SAMPLE_PASSWORD_SEPARATOR.to_string());
        if validate_password(&password).is_ok() {
            return password;
        }
    }
}

/// Gives a demo workspace its sample accounts and publishes them, with
/// their shared password, on its sign-in page. Repeating it with the same
/// password changes nothing.
async fn put_sample_accounts(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PutSampleAccountsRequest>,
) -> Result<Json<WorkspaceSampleLogins>, ApiError> {
    let password = match input.password {
        Some(password) => {
            validate_password(&password).map_err(ApiError::password_policy)?;
            password
        }
        None => generated_sample_password(),
    };
    Ok(Json(
        state
            .repository
            .set_workspace_sample_accounts(workspace_id, &password)
            .await?,
    ))
}

async fn get_sample_accounts(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<WorkspaceSampleLogins>, ApiError> {
    load_workspace(&state, workspace_id).await?;
    state
        .repository
        .workspace_sample_logins(workspace_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("sample accounts"))
}

/// Stops publishing the sample accounts and ends their sign-ins, so demo can
/// be turned off. Repeating it changes nothing.
async fn delete_sample_accounts(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    state
        .repository
        .withdraw_workspace_sample_accounts(workspace_id)
        .await?;
    Ok(NoContent)
}

/// Sends a new invitation while the workspace has no owner, optionally to a
/// different address. The earlier link stops working.
async fn replace_owner_invitation(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<ReplaceOwnerInvitationRequest>,
) -> Result<Json<OperatorWorkspace>, ApiError> {
    let workspace = load_workspace(&state, workspace_id).await?;
    let owner_email = input
        .owner_email
        .or(workspace.owner_email)
        .ok_or_else(|| ApiError::invalid_input("owner_email is required".to_owned()))?;
    let owner_email = deliverable_email(&owner_email)?;
    invite_owner(
        &state,
        workspace_id,
        &owner_email,
        input.owner_display_name.as_deref(),
        OwnerInvitationPolicy::ReplacePending,
    )
    .await?;
    Ok(Json(load_workspace(&state, workspace_id).await?))
}

/// The workspace's limits; a missing or `null` limit is unlimited.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutUsageLimitsRequest {
    #[serde(default)]
    record_limit: Option<i64>,
    #[serde(default)]
    file_bytes_limit: Option<i64>,
}

/// Replaces the workspace's usage limits and returns the workspace with its
/// usage. Repeating the same limits changes nothing, so a retry is safe.
async fn put_usage_limits(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PutUsageLimitsRequest>,
) -> Result<Json<OperatorWorkspace>, ApiError> {
    if input.record_limit.is_some_and(i64::is_negative)
        || input.file_bytes_limit.is_some_and(i64::is_negative)
    {
        return Err(ApiError::invalid_input(
            "record_limit and file_bytes_limit must be null or at least 0".to_owned(),
        ));
    }
    let repository = workspace_repository(&state, workspace_id).await?;
    repository
        .set_usage_limits(UsageLimits {
            records: input.record_limit,
            file_bytes: input.file_bytes_limit,
        })
        .await?;
    Ok(Json(load_workspace(&state, workspace_id).await?))
}

/// The field is required, so that leaving it out cannot clear the contact by
/// accident: `null` names nobody.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutBillingContactRequest {
    #[serde(deserialize_with = "Option::deserialize")]
    email: Option<String>,
}

/// Names whoever pays for the workspace and returns the workspace. A control
/// plane sets it whenever billing changes hands; repeating the same address
/// changes nothing, so a retry is safe.
async fn put_billing_contact(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PutBillingContactRequest>,
) -> Result<Json<OperatorWorkspace>, ApiError> {
    let email = input.email.as_deref().map(deliverable_email).transpose()?;
    state
        .repository
        .set_billing_contact(workspace_id, email.as_deref())
        .await?;
    Ok(Json(load_workspace(&state, workspace_id).await?))
}

/// Starts a full export of the workspace, suspended or not, so its data can
/// be handed over; see `docs/workspace-exports.md`.
async fn start_workspace_export(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<JsonResponse<WorkspaceExport, ACCEPTED>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(JsonResponse::new(workspace_exports::started(
        repository.start_workspace_export(None).await?,
    )))
}

async fn list_workspace_exports(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<List<WorkspaceExport>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(List(repository.list_workspace_exports().await?))
}

async fn get_workspace_export(
    State(state): State<AppState>,
    ApiPath((workspace_id, export_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Json<WorkspaceExport>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    workspace_exports::found(&repository, export_id).await
}

async fn download_workspace_export(
    State(state): State<AppState>,
    ApiPath((workspace_id, export_id)): ApiPath<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<FileResponse, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    workspace_exports::serve(&state, &repository, export_id, true, &headers)
        .await
        .map(FileResponse)
}

/// A repository for a workspace that exists, because the operator's path is
/// not checked against a session the way a member's is. A workspace being
/// deleted takes no more changes.
pub(super) async fn workspace_repository(
    state: &AppState,
    workspace_id: Uuid,
) -> Result<AttricatRepository, ApiError> {
    if load_workspace(state, workspace_id).await?.state == WorkspaceState::Deleting {
        return Err(RepositoryError::WorkspaceDeletionInProgress.into());
    }
    Ok(state.repository.for_workspace(workspace_id))
}

/// A workspace's monthly agent token budget; `null` is unlimited.
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct AgentBudget {
    /// Required, so that a request that forgets it cannot lift the budget.
    #[serde(deserialize_with = "Option::deserialize")]
    monthly_token_budget: Option<i64>,
}

async fn get_agent_budget(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<AgentBudget>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(Json(AgentBudget {
        monthly_token_budget: repository.agent_monthly_token_budget().await?,
    }))
}

async fn put_agent_budget(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<AgentBudget>,
) -> Result<Json<AgentBudget>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(Json(AgentBudget {
        monthly_token_budget: repository
            .set_agent_monthly_token_budget(input.monthly_token_budget)
            .await?,
    }))
}

async fn get_agent_usage(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<UsageQuery>,
) -> Result<Json<AgentUsageReport>, ApiError> {
    let month = query.month()?;
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(Json(repository.agent_usage(month).await?))
}

/// Members can no longer sign in or use the workspace, and its background
/// work waits. Repeating it changes nothing.
async fn suspend_workspace(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<OperatorWorkspace>, ApiError> {
    state.repository.suspend_workspace(workspace_id).await?;
    Ok(Json(load_workspace(&state, workspace_id).await?))
}

/// Lets members back in; paused work carries on. Repeating it changes
/// nothing.
async fn resume_workspace(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<OperatorWorkspace>, ApiError> {
    state.repository.resume_workspace(workspace_id).await?;
    // Startup prepares only workspaces that are in use, so a workspace
    // suspended across a restart is prepared now.
    state.repository.initialize_workspace(workspace_id).await?;
    Ok(Json(load_workspace(&state, workspace_id).await?))
}

/// Starts deleting a suspended workspace in the background, or reports the
/// deletion an earlier request started.
async fn delete_workspace(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Accepted<WorkspaceDeletion>, ApiError> {
    let deletion = state
        .repository
        .request_workspace_deletion(workspace_id, state.bootstrap_workspace_id)
        .await?;
    Ok(Accepted(deletion))
}

async fn get_workspace_deletion(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<WorkspaceDeletion>, ApiError> {
    state
        .repository
        .workspace_deletion(workspace_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("workspace deletion"))
}

async fn get_identity_provider(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<ProviderResponse>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    read_provider(&state, &repository).await
}

async fn put_identity_provider(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PutProviderRequest>,
) -> Result<Json<ProviderResponse>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    put_provider(&state, &repository, input).await
}

async fn patch_identity_provider(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateProviderStateRequest>,
) -> Result<Json<ProviderResponse>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    update_provider_state(&state, &repository, input).await
}

async fn delete_identity_provider(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    delete_provider(&repository).await
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SignInDomains {
    /// Email domains whose people sign on through this workspace's provider.
    domains: Vec<String>,
}

/// Removes a member's two-step login, for someone who lost both their app
/// and their recovery codes. The operator must have checked who asks.
async fn reset_member_two_step(
    State(state): State<AppState>,
    ApiPath((workspace_id, user_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<NoContent, ApiError> {
    workspace_repository(&state, workspace_id)
        .await?
        .reset_member_two_step(user_id)
        .await?;
    Ok(NoContent)
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct EraseAccountRequest {
    email: String,
}

/// What erasing an account left for the operator to settle.
#[derive(Serialize, schemars::JsonSchema)]
struct ErasedAccount {
    /// Workspaces whose billing contact was the erased account's address.
    /// Their billing still names the person, outside Attricat.
    billing_contact_workspaces: Vec<ErasureWorkspace>,
}

/// Erases a person's account in every workspace, for a request the person
/// cannot make themselves, such as one from somebody who can no longer sign
/// in. Refused while the account is a workspace's only owner.
async fn erase_account(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<EraseAccountRequest>,
) -> Result<Json<ErasedAccount>, ApiError> {
    let user_id = state
        .repository
        .erasable_account_id(&input.email)
        .await?
        .ok_or_else(|| ApiError::not_found("account"))?;
    let billing_contact_workspaces = state
        .repository
        .erase_account(user_id, AccountErasureActor::Operator)
        .await?;
    Ok(Json(ErasedAccount {
        billing_contact_workspaces,
    }))
}

async fn get_sign_in_domains(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
) -> Result<Json<SignInDomains>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(Json(SignInDomains {
        domains: repository.sign_in_domains().await?,
    }))
}

/// Replaces the domains routed to the workspace. Attricat does not check
/// that the workspace owns them, so the caller must.
async fn put_sign_in_domains(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<SignInDomains>,
) -> Result<Json<SignInDomains>, ApiError> {
    let repository = workspace_repository(&state, workspace_id).await?;
    Ok(Json(SignInDomains {
        domains: repository.replace_sign_in_domains(&input.domains).await?,
    }))
}

pub(super) async fn load_workspace(
    state: &AppState,
    workspace_id: Uuid,
) -> Result<OperatorWorkspace, ApiError> {
    state
        .repository
        .operator_workspace(workspace_id)
        .await?
        .ok_or_else(|| ApiError::not_found("workspace"))
}

/// Finishes the workspace's setup and sends its owner invitation. Secrets are
/// kept only as digests, so an email that cannot be sent cannot be retried:
/// the invitation is withdrawn and a repeated request issues a new one.
async fn invite_owner(
    state: &AppState,
    workspace_id: Uuid,
    email: &str,
    display_name: Option<&str>,
    policy: OwnerInvitationPolicy,
) -> Result<(), ApiError> {
    state.repository.initialize_workspace(workspace_id).await?;
    let secrets = new_invitation_secrets();
    let Some(needs_password_setup) = state
        .repository
        .issue_owner_invitation(
            workspace_id,
            OwnerInvitation {
                id: Uuid::new_v4(),
                email,
                display_name,
                invitation_digest: secrets.invitation_digest(),
                action_digest: secrets.onboarding_digest(),
                expires_at: Utc::now() + Duration::days(OWNER_INVITATION_LIFETIME_DAYS),
            },
            policy,
        )
        .await?
    else {
        return Ok(());
    };
    if deliver_invitation(state, email, needs_password_setup, &secrets)
        .await
        .is_err()
    {
        state
            .repository
            .revoke_pending_owner_invitations(workspace_id)
            .await?;
        return Err(ApiError::invitation_delivery_failed());
    }
    Ok(())
}
