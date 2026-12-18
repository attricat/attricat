use std::{fs, io, path::PathBuf};

use clap::{Subcommand, ValueEnum};
use reqwest::Method;
use serde_json::json;
use uuid::Uuid;

use crate::error::CliError;
use crate::input::{read_secret_stdin, read_stdin_lines};
use crate::session::{save_session_output, save_session_response};
use crate::transport::{Api, file_part, raw_response, with_query};

#[derive(Subcommand)]
pub(crate) enum AuthCommand {
    Discover {
        /// Workspace login identifier, not a user ID, workspace UUID, or slug.
        #[arg(value_name = "WORKSPACE_LOGIN_IDENTIFIER")]
        login_identifier: String,
    },
    /// Sign in with a password. Name the workspace when the account belongs
    /// to several.
    Login {
        /// Workspace login identifier, not a user ID, workspace UUID, or slug.
        #[arg(value_name = "WORKSPACE_LOGIN_IDENTIFIER")]
        login_identifier: Option<String>,
        #[arg(long)]
        email: String,
        #[arg(long)]
        password_stdin: bool,
        /// Read a two-step login code (authenticator or recovery code) from
        /// the stdin line after the password.
        #[arg(long, requires = "password_stdin")]
        two_step_code_stdin: bool,
    },
    PasswordReset {
        #[arg(long)]
        email: String,
    },
    PasswordResetConfirm {
        #[arg(long)]
        reset_token_stdin: bool,
        #[arg(long)]
        password_stdin: bool,
    },
    Session,
    /// Update the authenticated user's display preferences. Preferences
    /// that are not named keep their stored value.
    #[command(group(
        clap::ArgGroup::new("preference")
            .required(true)
            .multiple(true)
            .args([
                "time_zone", "clear_time_zone", "language", "clear_language",
                "color_mode", "clear_color_mode", "format_locale", "clear_format_locale",
            ])
    ))]
    Preferences {
        /// IANA time zone used to render timestamps, for example `Europe/Warsaw` or `UTC`.
        #[arg(long, value_name = "IANA_ZONE")]
        time_zone: Option<String>,
        /// Follow each client's own time zone instead of a stored preference.
        #[arg(long, conflicts_with = "time_zone")]
        clear_time_zone: bool,
        /// Interface language code, for example `en` or `pl`.
        #[arg(long, value_name = "CODE")]
        language: Option<String>,
        /// Follow the installation default, then the browser language.
        #[arg(long, conflicts_with = "language")]
        clear_language: bool,
        /// Color mode: `light` or `dark`.
        #[arg(long, value_name = "MODE")]
        color_mode: Option<String>,
        /// Follow each device's color mode.
        #[arg(long, conflicts_with = "color_mode")]
        clear_color_mode: bool,
        /// BCP 47 locale whose conventions format numbers, for example `pl-PL`.
        #[arg(long, value_name = "LOCALE")]
        format_locale: Option<String>,
        /// Format numbers as the interface language does.
        #[arg(long, conflicts_with = "format_locale")]
        clear_format_locale: bool,
    },
    /// Change the authenticated user's display name.
    DisplayName {
        /// 2–64 letters, digits, and spaces; no leading or trailing space.
        name: String,
    },
    /// Set or remove your profile picture.
    Avatar {
        #[command(subcommand)]
        command: AvatarCommand,
    },
    /// Check which records, blueprints or contexts you hold a permission on.
    Access {
        /// Permission code, such as `records.write`.
        #[arg(long)]
        permission: String,
        #[arg(long, value_enum)]
        kind: AccessKind,
        /// ID to check; repeat for several (at most 500).
        #[arg(long = "id", required = true)]
        ids: Vec<Uuid>,
    },
    /// Show the demo sign-in accounts, when the server offers them.
    SampleLogins {
        /// The accounts a demo workspace's sign-in page offers, instead of
        /// the deployment's.
        #[arg(long)]
        login_identifier: Option<String>,
    },
    Logout,
    Renew,
}

#[derive(Subcommand)]
pub(crate) enum AvatarCommand {
    /// Upload a PNG or JPEG of at most 10 MiB.
    Set {
        #[arg(long)]
        file: PathBuf,
    },
    Remove,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum AccessKind {
    Record,
    Blueprint,
    Context,
}

impl AccessKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::Blueprint => "blueprint",
            Self::Context => "context",
        }
    }
}

const AVATAR_PATH: &str = "/auth/avatar";
/// The sign-in steps a password can be followed by.
const TWO_STEP: &str = "two_step";
const CHOOSE_WORKSPACE: &str = "choose_workspace";

/// One sign-in step: its response's headers and body.
async fn sign_in_step(
    api: &Api,
    path: &str,
    body: serde_json::Value,
) -> Result<(reqwest::header::HeaderMap, String, serde_json::Value), CliError> {
    let response = api.send_raw(Method::POST, path, Some(body)).await?;
    let headers = response.headers().clone();
    let output = raw_response(response).await?;
    let value = serde_json::from_str(&output).map_err(|_| CliError::InvalidResponse)?;
    Ok((headers, output, value))
}

/// Proves the password, then the two-step code when the account asks for
/// one. A command line cannot choose interactively, so an account in
/// several workspaces names one up front.
pub(crate) async fn password_login(
    api: &Api,
    body: serde_json::Value,
    code: Option<String>,
    session_file: Option<&PathBuf>,
) -> Result<String, CliError> {
    let (mut headers, mut output, mut value) = sign_in_step(api, "/auth/login", body).await?;
    if value["sign_in_step"] == TWO_STEP {
        let Some(code) = code else {
            return Err(CliError::Input(
                "this account uses two-step login: pass --two-step-code-stdin and the code on the line after the password".to_owned(),
            ));
        };
        (headers, output, value) = sign_in_step(
            api,
            "/auth/login/two-step",
            json!({ "ticket": value["ticket"], "code": code.trim() }),
        )
        .await?;
    }
    if value["sign_in_step"] == CHOOSE_WORKSPACE {
        let identifiers = value["workspaces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|workspace| workspace["login_identifier"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(CliError::Input(format!(
            "this account belongs to several workspaces; name one of: {identifiers}"
        )));
    }
    save_session_output(&headers, output, session_file)
}

pub(crate) async fn auth_command(
    api: &Api,
    command: AuthCommand,
    session_file: Option<&PathBuf>,
) -> Result<String, CliError> {
    match command {
        AuthCommand::Discover { login_identifier } => {
            api.post_json(
                "/auth/discover",
                json!({ "login_identifier": login_identifier }),
            )
            .await
        }
        AuthCommand::Login {
            login_identifier,
            email,
            password_stdin,
            two_step_code_stdin,
        } => {
            if !password_stdin {
                return Err(CliError::Input(
                    "login requires --password-stdin".to_owned(),
                ));
            }
            let (password, code) = if two_step_code_stdin {
                let [password, code] = read_stdin_lines(["password", "two-step code"])?;
                (password, Some(code))
            } else {
                (read_secret_stdin("password")?, None)
            };
            let mut body = json!({ "email": email, "password": password });
            if let Some(login_identifier) = login_identifier {
                body["login_identifier"] = json!(login_identifier);
            }
            password_login(api, body, code, session_file).await
        }
        AuthCommand::PasswordReset { email } => {
            api.post_json("/auth/password-reset", json!({ "email": email }))
                .await
        }
        AuthCommand::PasswordResetConfirm {
            reset_token_stdin,
            password_stdin,
        } => {
            if !reset_token_stdin || !password_stdin {
                return Err(CliError::Input(
                    "password reset confirmation requires --reset-token-stdin and --password-stdin"
                        .to_owned(),
                ));
            }
            let [token, password] = read_stdin_lines(["reset token", "password"])?;
            api.post_json(
                "/auth/password-reset/confirm",
                json!({
                    "token": token, "password": password,
                }),
            )
            .await
        }
        AuthCommand::Session => api.get("/auth/session").await,
        AuthCommand::Preferences {
            time_zone,
            clear_time_zone,
            language,
            clear_language,
            color_mode,
            clear_color_mode,
            format_locale,
            clear_format_locale,
        } => {
            let mut change = serde_json::Map::new();
            for (name, value, clear) in [
                ("time_zone", time_zone, clear_time_zone),
                ("language", language, clear_language),
                ("color_mode", color_mode, clear_color_mode),
                ("format_locale", format_locale, clear_format_locale),
            ] {
                if value.is_some() || clear {
                    change.insert(name.to_owned(), json!(value));
                }
            }
            api.patch_json("/auth/preferences", change.into()).await
        }
        AuthCommand::DisplayName { name } => {
            api.put_json("/auth/display-name", json!({ "display_name": name }))
                .await
        }
        AuthCommand::Avatar {
            command: AvatarCommand::Set { file },
        } => {
            let form = reqwest::multipart::Form::new().part("file", file_part(&file).await?);
            api.send_form(Method::PUT, AVATAR_PATH, form).await
        }
        AuthCommand::Avatar {
            command: AvatarCommand::Remove,
        } => api.delete(AVATAR_PATH).await,
        AuthCommand::Access {
            permission,
            kind,
            ids,
        } => {
            api.post_json(
                "/auth/access",
                json!({ "permission": permission, "kind": kind.as_str(), "ids": ids }),
            )
            .await
        }
        AuthCommand::SampleLogins { login_identifier } => {
            api.get(&with_query(
                "/auth/sample-logins",
                [("login_identifier", login_identifier)],
            ))
            .await
        }
        AuthCommand::Logout => {
            let output = api.post("/auth/logout").await?;
            if let Some(path) = session_file {
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(CliError::Input(format!(
                            "cannot remove session file {}: {error}",
                            path.display()
                        )));
                    }
                }
            }
            Ok(output)
        }
        AuthCommand::Renew => {
            let response = api.send_raw(Method::POST, "/auth/renew", None).await?;
            save_session_response(response, session_file).await
        }
    }
}
