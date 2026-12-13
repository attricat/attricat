//! `acli login` and `acli logout`: an API token approved in the browser, so
//! any way of signing in to the web app also signs in `acli`.
//!
//! By default `acli` listens on a loopback port and opens the browser; the
//! browser comes back to that port with an approval code. With `--device`,
//! for machines whose browser cannot reach this one, it shows a code to enter
//! in any browser and polls until the login is approved.

use std::{
    net::Ipv4Addr,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use rand::{TryRng as _, rngs::SysRng};
use reqwest::{Client, Method};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use url::Url;
use uuid::Uuid;

use crate::credentials::{Credentials, StoredLogin};
use crate::error::CliError;
use crate::transport::{Api, CONNECT_TIMEOUT, segment};

const START_PATH: &str = "/auth/cli-login/requests";
const TOKEN_PATH: &str = "/auth/cli-login/token";
const SESSION_PATH: &str = "/auth/session";
const PENDING_CODE: &str = "cli_login_pending";
/// Random bytes of the verifier: 43 base64url characters, PKCE's minimum.
const VERIFIER_BYTES: usize = 32;
/// The server's bound on a client name.
const MAX_CLIENT_NAME_CHARS: usize = 64;
const FALLBACK_CLIENT_NAME: &str = "unknown host";
const CALLBACK_PATH: &str = "/callback";
const CODE_PARAMETER: &str = "code";
const ERROR_PARAMETER: &str = "error";
/// How much of a browser's request to the loopback port is read.
const MAX_CALLBACK_REQUEST_BYTES: usize = 8 * 1024;
/// How long one browser connection may take to send its request.
const CALLBACK_READ_TIMEOUT: Duration = Duration::from_secs(10);
const CALLBACK_DONE_PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title>acli</title><p>You can close this tab and return to the terminal.</p>";

#[cfg(target_os = "macos")]
const BROWSER_OPENER: &str = "open";
#[cfg(not(target_os = "macos"))]
const BROWSER_OPENER: &str = "xdg-open";

#[derive(Deserialize)]
struct StartedLogin {
    user_code: String,
    verification_url: String,
    expires_at: DateTime<Utc>,
    interval: u64,
}

#[derive(Deserialize)]
struct IssuedToken {
    token_id: Uuid,
    secret: String,
    expires_at: DateTime<Utc>,
}

/// What the browser told a listening `acli`.
enum Callback {
    Approved(String),
    Denied,
}

pub(crate) async fn login(
    api: &Api,
    server: &Url,
    credentials_path: &Path,
    device: bool,
    open_browser: bool,
) -> Result<String, CliError> {
    let verifier = new_verifier();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let listener = if device {
        None
    } else {
        Some(
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .map_err(|error| {
                    CliError::Input(format!(
                        "cannot listen on a loopback port: {error}; try acli login --device"
                    ))
                })?,
        )
    };
    let callback_port = listener
        .as_ref()
        .map(|listener| listener.local_addr().map(|address| address.port()))
        .transpose()
        .map_err(|error| CliError::Input(format!("cannot read the loopback port: {error}")))?;
    let started: StartedLogin = serde_json::from_value(
        api.send_value(
            Method::POST,
            START_PATH,
            Some(json!({
                "client_name": client_name(),
                "code_challenge": challenge,
                "callback_port": callback_port,
            })),
        )
        .await?,
    )
    .map_err(|_| CliError::InvalidResponse)?;

    let approval_code = match listener {
        Some(listener) => {
            let opened = open_browser && open_in_browser(&started.verification_url);
            if opened {
                eprintln!(
                    "Opened {} in your browser.\nCheck that it shows the code {}, then approve the login there.",
                    started.verification_url, started.user_code
                );
            } else {
                eprintln!(
                    "Open {} in a browser on this machine, check that it shows the code {}, and approve the login.",
                    started.verification_url, started.user_code
                );
            }
            eprintln!("Waiting for the browser…");
            match wait_for_callback(listener, started.expires_at).await? {
                Callback::Approved(code) => Some(code),
                Callback::Denied => {
                    return Err(CliError::Input(
                        "the login was denied in the browser".to_owned(),
                    ));
                }
            }
        }
        None => {
            eprintln!(
                "Open {} in any browser, sign in, and approve the code {}.\nWaiting for approval…",
                started.verification_url, started.user_code
            );
            None
        }
    };

    let body = json!({ "code_verifier": verifier, "approval_code": approval_code });
    let issued = loop {
        match api
            .send_value(Method::POST, TOKEN_PATH, Some(body.clone()))
            .await
        {
            Ok(issued) => break issued,
            Err(CliError::Api { code, .. }) if code == PENDING_CODE && approval_code.is_none() => {
                tokio::time::sleep(Duration::from_secs(started.interval)).await;
            }
            Err(error) => return Err(error),
        }
    };
    let issued: IssuedToken =
        serde_json::from_value(issued).map_err(|_| CliError::InvalidResponse)?;

    let mut credentials = Credentials::load(credentials_path)?;
    // A login replaces the one before; revoke it so it does not linger
    // until it expires.
    if let Some(previous) = credentials.get(server).filter(|login| !login.is_expired()) {
        let _ = revoke(server, previous).await;
    }
    credentials.insert(
        server,
        StoredLogin {
            token: issued.secret.clone(),
            token_id: issued.token_id,
            expires_at: issued.expires_at,
        },
    );
    credentials.save(credentials_path)?;

    let session = Api::new(bearer_client(&issued.secret)?, server.clone())
        .get_value(SESSION_PATH)
        .await?;
    eprintln!(
        "Logged in to {} as {}.",
        session["workspace_name"].as_str().unwrap_or_default(),
        session["email"].as_str().unwrap_or_default()
    );
    Ok(json!({
        "email": session["email"],
        "workspace_name": session["workspace_name"],
        "login_identifier": session["login_identifier"],
        "token_id": issued.token_id,
        "expires_at": issued.expires_at,
        "credentials_file": credentials_path,
    })
    .to_string())
}

pub(crate) async fn logout(server: &Url, credentials_path: &Path) -> Result<String, CliError> {
    let mut credentials = Credentials::load(credentials_path)?;
    let Some(login) = credentials.get(server).cloned() else {
        return Err(CliError::Input(format!(
            "acli is not logged in to {server}"
        )));
    };
    if !login.is_expired() {
        match revoke(server, &login).await {
            // Revoked or expired elsewhere already.
            Ok(()) | Err(CliError::Api { status: 401, .. }) => {}
            Err(error) => return Err(error),
        }
    }
    credentials.remove(server);
    credentials.save(credentials_path)?;
    Ok(json!({ "token_id": login.token_id, "revoked": true }).to_string())
}

async fn revoke(server: &Url, login: &StoredLogin) -> Result<(), CliError> {
    Api::new(bearer_client(&login.token)?, server.clone())
        .delete(&format!(
            "/personal-access-tokens/{}",
            segment(login.token_id)
        ))
        .await
        .map(|_| ())
}

fn bearer_client(token: &str) -> Result<Client, CliError> {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::AUTHORIZATION,
        reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| CliError::InvalidResponse)?,
    );
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .default_headers(headers)
        .build()
        .map_err(|error| CliError::Transport(error.to_string()))
}

fn new_verifier() -> String {
    let mut bytes = [0u8; VERIFIER_BYTES];
    SysRng
        .try_fill_bytes(&mut bytes)
        .expect("the operating system random generator is available");
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The machine's host name, which the browser shows and the token's label
/// keeps.
fn client_name() -> String {
    let name = Command::new("hostname")
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|name| {
            name.trim()
                .chars()
                .take(MAX_CLIENT_NAME_CHARS)
                .collect::<String>()
        })
        .unwrap_or_default();
    let name = name.trim();
    if name.is_empty() {
        FALLBACK_CLIENT_NAME.to_owned()
    } else {
        name.to_owned()
    }
}

fn open_in_browser(url: &str) -> bool {
    Command::new(BROWSER_OPENER)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

/// Answers the browser's requests to the loopback port until one brings the
/// decision, or the login expires.
async fn wait_for_callback(
    listener: TcpListener,
    expires_at: DateTime<Utc>,
) -> Result<Callback, CliError> {
    let expired = || CliError::Input("the login expired before it was approved".to_owned());
    loop {
        let remaining = (expires_at - Utc::now()).to_std().map_err(|_| expired())?;
        let (stream, _) = tokio::time::timeout(remaining, listener.accept())
            .await
            .map_err(|_| expired())?
            .map_err(|error| CliError::Transport(error.to_string()))?;
        if let Some(callback) = answer_callback(stream).await {
            return Ok(callback);
        }
    }
}

/// Reads one request; `None` for anything but the callback, such as a
/// browser asking for its icon.
async fn answer_callback(mut stream: TcpStream) -> Option<Callback> {
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    let read = tokio::time::timeout(CALLBACK_READ_TIMEOUT, async {
        while !request.windows(4).any(|window| window == b"\r\n\r\n")
            && request.len() < MAX_CALLBACK_REQUEST_BYTES
        {
            let read = stream.read(&mut buffer).await.ok()?;
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..read]);
        }
        Some(())
    })
    .await;
    let callback = read
        .ok()
        .flatten()
        .and_then(|()| parse_callback(&String::from_utf8_lossy(&request)));
    let response = match callback {
        Some(_) => format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{CALLBACK_DONE_PAGE}",
            CALLBACK_DONE_PAGE.len()
        ),
        None => {
            "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned()
        }
    };
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    callback
}

fn parse_callback(request: &str) -> Option<Callback> {
    let target = request
        .lines()
        .next()?
        .strip_prefix("GET ")?
        .split(' ')
        .next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != CALLBACK_PATH {
        return None;
    }
    let mut pairs = url.query_pairs();
    if let Some((_, code)) = pairs.clone().find(|(name, _)| name == CODE_PARAMETER) {
        return Some(Callback::Approved(code.into_owned()));
    }
    pairs
        .any(|(name, _)| name == ERROR_PARAMETER)
        .then_some(Callback::Denied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_callback_carries_a_decision() {
        assert!(matches!(
            parse_callback("GET /callback?code=a+b%2F HTTP/1.1\r\nhost: x\r\n\r\n"),
            Some(Callback::Approved(code)) if code == "a b/"
        ));
        assert!(matches!(
            parse_callback("GET /callback?error=access_denied HTTP/1.1\r\n\r\n"),
            Some(Callback::Denied)
        ));
        assert!(parse_callback("GET /favicon.ico HTTP/1.1\r\n\r\n").is_none());
        assert!(parse_callback("GET /callback HTTP/1.1\r\n\r\n").is_none());
        assert!(parse_callback("POST /callback?code=x HTTP/1.1\r\n\r\n").is_none());
    }

    #[test]
    fn verifiers_meet_pkce_bounds() {
        let verifier = new_verifier();
        assert_eq!(verifier.len(), 43);
        assert_ne!(verifier, new_verifier());
    }
}
