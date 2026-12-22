//! `acli login`: a command-line client gets a personal API token approved in
//! a signed-in browser, so every way of signing in works for it too.
//!
//! The client keeps a random verifier and starts a request under its SHA-256
//! digest. The browser opens the request's short user code; once the person
//! approves it there, the client redeems the request with its verifier. A
//! client that listens on a loopback port also needs the approval code the
//! browser hands it there, so approving a request someone else started and
//! sent you a link to cannot give them a token. A client without a browser on
//! its machine polls instead, and the person types the user code it shows.

use crate::http::openapi::Created;
use attricat_domain::{
    constants::{
        CLI_LOGIN_POLL_INTERVAL_SECONDS, CLI_LOGIN_REQUEST_LIFETIME_MINUTES,
        CLI_LOGIN_TOKEN_LIFETIME_DAYS,
    },
    permissions::Permission,
    states::CliLoginDecision,
};
use axum::{Json, extract::State};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use rand::{TryRng as _, rngs::SysRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath},
    members::opaque_secret,
};
use crate::repository::{CliLoginRedemption, NewCliLoginRequest, NewCliLoginToken};

const PERSONAL_TOKEN_PREFIX: &str = "cat_pat_";
/// Crockford's base32 digits: no I, L, O or U to misread.
const USER_CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const USER_CODE_LENGTH: usize = 8;
/// Shown between the code's halves so it reads as two groups of four.
const USER_CODE_SEPARATOR: char = '-';
/// Fresh codes to try when a new one is already taken.
const USER_CODE_ATTEMPTS: usize = 3;
const MAX_CLIENT_NAME_CHARS: usize = 64;
/// RFC 7636's bounds for a PKCE code verifier.
const VERIFIER_MIN_CHARS: usize = 43;
const VERIFIER_MAX_CHARS: usize = 128;
/// Bytes of a SHA-256 code challenge.
const CHALLENGE_BYTES: usize = 32;
/// The loopback host and path a listening client receives the browser on.
const CALLBACK_HOST: &str = "127.0.0.1";
const CALLBACK_PATH: &str = "/callback";
const CODE_QUERY_PARAMETER: &str = "code";
/// Tells a listening client the person denied its login, as OAuth's loopback
/// redirects do.
const ERROR_QUERY_PARAMETER: &str = "error";
const ACCESS_DENIED_ERROR: &str = "access_denied";
/// Ports below this need privileges a command-line client does not have.
const MIN_CALLBACK_PORT: u16 = 1024;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CliLoginStartRequest")]
pub(super) struct StartRequest {
    /// Names the client in the browser and in the token's label, such as the
    /// machine's host name.
    client_name: String,
    /// Base64url SHA-256 of the client's verifier, without padding.
    code_challenge: String,
    /// The loopback port the client listens on for the browser.
    callback_port: Option<u16>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct StartedLogin {
    user_code: String,
    /// The page to approve this request on, with its code filled in.
    verification_url: String,
    expires_at: DateTime<Utc>,
    /// Seconds a polling client waits between redemption attempts.
    interval: u64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RedeemRequest {
    code_verifier: String,
    /// The code the browser handed a listening client.
    approval_code: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct IssuedToken {
    token_id: Uuid,
    /// The only response that includes the secret. It is never stored.
    secret: String,
    expires_at: DateTime<Utc>,
    user_id: Uuid,
    workspace_id: Uuid,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct PendingLogin {
    user_code: String,
    client_name: String,
    /// The client listens on this machine and receives the browser itself.
    listening: bool,
    decision: Option<&'static str>,
    expires_at: DateTime<Utc>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct Decided {
    /// Where the browser goes next to tell a listening client the decision,
    /// with the approval code when approved; `null` when the client polls.
    redirect_url: Option<String>,
}

/// `POST /auth/cli-login/requests`, public.
pub(super) async fn start(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<StartRequest>,
) -> Result<Created<StartedLogin>, ApiError> {
    let client_name = input.client_name.trim();
    if client_name.is_empty() || client_name.chars().count() > MAX_CLIENT_NAME_CHARS {
        return Err(ApiError::text_length(
            "client_name",
            1,
            MAX_CLIENT_NAME_CHARS,
        ));
    }
    let verifier_digest = URL_SAFE_NO_PAD
        .decode(&input.code_challenge)
        .ok()
        .filter(|digest| digest.len() == CHALLENGE_BYTES)
        .ok_or_else(|| {
            ApiError::invalid_input(
                "code_challenge must be the base64url SHA-256 of the verifier".to_owned(),
            )
        })?;
    if input
        .callback_port
        .is_some_and(|port| port < MIN_CALLBACK_PORT)
    {
        return Err(ApiError::invalid_input(format!(
            "callback_port must be at least {MIN_CALLBACK_PORT}"
        )));
    }
    let expires_at = Utc::now() + Duration::minutes(CLI_LOGIN_REQUEST_LIFETIME_MINUTES);
    for _ in 0..USER_CODE_ATTEMPTS {
        let user_code = new_user_code();
        let stored = state
            .repository
            .insert_cli_login_request(&NewCliLoginRequest {
                id: Uuid::new_v4(),
                user_code: &user_code,
                verifier_digest: &verifier_digest,
                client_name,
                callback_port: input.callback_port,
                expires_at,
            })
            .await?;
        if stored {
            let user_code = display_user_code(&user_code);
            let mut verification_url = state.cli_login_url.clone();
            verification_url
                .query_pairs_mut()
                .append_pair(CODE_QUERY_PARAMETER, &user_code);
            return Ok(Created(StartedLogin {
                user_code,
                verification_url: verification_url.into(),
                expires_at,
                interval: CLI_LOGIN_POLL_INTERVAL_SECONDS,
            }));
        }
    }
    // A taken verifier also lands here: a client reusing one has to start over.
    Err(ApiError::conflict("start the login again"))
}

/// `POST /auth/cli-login/token`, public.
pub(super) async fn redeem(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<RedeemRequest>,
) -> Result<Json<IssuedToken>, ApiError> {
    if !(VERIFIER_MIN_CHARS..=VERIFIER_MAX_CHARS).contains(&input.code_verifier.len()) {
        return Err(ApiError::cli_login_expired());
    }
    let verifier_digest = Sha256::digest(input.code_verifier.as_bytes());
    let approval_code_digest = input
        .approval_code
        .map(|code| Sha256::digest(code.as_bytes()));
    let secret = opaque_secret(PERSONAL_TOKEN_PREFIX);
    let token_digest = Sha256::digest(secret.as_bytes());
    let token_id = Uuid::new_v4();
    let expires_at = Utc::now() + Duration::days(CLI_LOGIN_TOKEN_LIFETIME_DAYS);
    match state
        .repository
        .redeem_cli_login_request(
            &verifier_digest,
            approval_code_digest
                .as_ref()
                .map(|digest| digest.as_slice()),
            &NewCliLoginToken {
                id: token_id,
                digest: &token_digest,
                expires_at,
            },
        )
        .await?
    {
        CliLoginRedemption::Pending => Err(ApiError::cli_login_pending()),
        CliLoginRedemption::Denied => Err(ApiError::cli_login_denied()),
        CliLoginRedemption::Invalid => Err(ApiError::cli_login_expired()),
        CliLoginRedemption::Issued {
            user_id,
            workspace_id,
        } => Ok(Json(IssuedToken {
            token_id,
            secret,
            expires_at,
            user_id,
            workspace_id,
        })),
    }
}

/// `GET /auth/cli-login/requests/{user_code}`, for a browser session.
pub(super) async fn show(
    State(state): State<AppState>,
    _: AuthenticatedSession,
    ApiPath(user_code): ApiPath<String>,
) -> Result<Json<PendingLogin>, ApiError> {
    let user_code = normalize_user_code(&user_code).ok_or_else(ApiError::cli_login_expired)?;
    let request = state
        .repository
        .cli_login_request(&user_code)
        .await?
        .ok_or_else(ApiError::cli_login_expired)?;
    Ok(Json(PendingLogin {
        user_code: display_user_code(&user_code),
        client_name: request.client_name,
        listening: request.callback_port.is_some(),
        decision: request.decision.map(CliLoginDecision::as_str),
        expires_at: request.expires_at,
    }))
}

/// `POST /auth/cli-login/requests/{user_code}/approve`, for a browser session
/// whose person may hold personal API tokens.
pub(super) async fn approve(
    ScopedRepository(repository): ScopedRepository,
    _: AuthenticatedSession,
    principal: AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiPath(user_code): ApiPath<String>,
) -> Result<Json<Decided>, ApiError> {
    principal
        .require_workspace_permission(&repository, workspace_id, Permission::TokensManage)
        .await?;
    let user_code = normalize_user_code(&user_code).ok_or_else(ApiError::cli_login_expired)?;
    let approval_code = opaque_secret("");
    let callback_port = repository
        .approve_cli_login_request(
            &user_code,
            principal.0,
            workspace_id,
            &Sha256::digest(approval_code.as_bytes()),
        )
        .await?
        .ok_or_else(ApiError::cli_login_expired)?;
    Ok(Json(Decided {
        redirect_url: callback_port
            .map(|port| callback_url(port, CODE_QUERY_PARAMETER, &approval_code)),
    }))
}

/// `POST /auth/cli-login/requests/{user_code}/deny`, for a browser session.
pub(super) async fn deny(
    ScopedRepository(repository): ScopedRepository,
    _: AuthenticatedSession,
    ApiPath(user_code): ApiPath<String>,
) -> Result<Json<Decided>, ApiError> {
    let user_code = normalize_user_code(&user_code).ok_or_else(ApiError::cli_login_expired)?;
    let callback_port = repository
        .deny_cli_login_request(&user_code)
        .await?
        .ok_or_else(ApiError::cli_login_expired)?;
    Ok(Json(Decided {
        redirect_url: callback_port
            .map(|port| callback_url(port, ERROR_QUERY_PARAMETER, ACCESS_DENIED_ERROR)),
    }))
}

fn new_user_code() -> String {
    let mut bytes = [0u8; USER_CODE_LENGTH];
    SysRng
        .try_fill_bytes(&mut bytes)
        .expect("the operating system random generator is available");
    // 256 is a multiple of the alphabet's 32 digits, so every digit is
    // equally likely.
    bytes
        .iter()
        .map(|byte| char::from(USER_CODE_ALPHABET[usize::from(*byte) % USER_CODE_ALPHABET.len()]))
        .collect()
}

/// The stored form of a code a person typed: separators and spaces dropped,
/// letters upper-cased, and the letters Crockford's base32 reads as digits
/// mapped to them.
fn normalize_user_code(typed: &str) -> Option<String> {
    let code: String = typed
        .chars()
        .filter(|character| *character != USER_CODE_SEPARATOR && !character.is_whitespace())
        .map(|character| match character.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        })
        .collect();
    (code.len() == USER_CODE_LENGTH && code.bytes().all(|byte| USER_CODE_ALPHABET.contains(&byte)))
        .then_some(code)
}

fn display_user_code(code: &str) -> String {
    let (first, second) = code.split_at(USER_CODE_LENGTH / 2);
    format!("{first}{USER_CODE_SEPARATOR}{second}")
}

fn callback_url(port: u16, parameter: &str, value: &str) -> String {
    let mut url = url::Url::parse(&format!("http://{CALLBACK_HOST}:{port}{CALLBACK_PATH}"))
        .expect("a loopback address and port form a valid URL");
    url.query_pairs_mut().append_pair(parameter, value);
    url.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_codes_are_read_forgivingly() {
        let code = new_user_code();
        assert_eq!(normalize_user_code(&code).as_deref(), Some(code.as_str()));
        assert_eq!(
            normalize_user_code(&display_user_code(&code).to_lowercase()).as_deref(),
            Some(code.as_str())
        );
        assert_eq!(
            normalize_user_code(" abcd-efo1 ").as_deref(),
            Some("ABCDEF01")
        );
        assert_eq!(normalize_user_code("ABCD-EFG"), None);
        assert_eq!(normalize_user_code("ABCD-EFGU"), None);
    }

    #[test]
    fn listening_clients_are_only_ever_sent_to_loopback() {
        assert_eq!(
            callback_url(49152, CODE_QUERY_PARAMETER, "a b"),
            "http://127.0.0.1:49152/callback?code=a+b"
        );
    }
}
