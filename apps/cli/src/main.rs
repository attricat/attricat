use std::{io, process::ExitCode};

use clap::{CommandFactory, FromArgMatches};
use reqwest::Client;

use crate::cli::{Cli, Command, HealthCommand, MetricsCommand, reject_shared_stdin};
use crate::commands::agent::agent_command;
use crate::commands::audit::audit_command;
use crate::commands::auth::auth_command;
use crate::commands::blueprint::blueprint_command;
use crate::commands::context::context_command;
use crate::commands::data_health::data_health_command;
use crate::commands::directory::directory_command;
use crate::commands::event::event_command;
use crate::commands::extension::extension_command;
use crate::commands::file::file_command;
use crate::commands::lexicon::lexicon_command;
use crate::commands::login::{login, logout};
use crate::commands::notification::notification_command;
use crate::commands::operator::{OPERATOR_TOKEN_VARIABLE, operator_command};
use crate::commands::presentation_asset::presentation_asset_command;
use crate::commands::record::record_command;
use crate::commands::reusable_attribute::reusable_attribute_command;
use crate::commands::rule::rule_command;
use crate::commands::saved_view::saved_view_command;
use crate::commands::solution_pack::solution_pack_command;
use crate::commands::team::team_command;
use crate::commands::token::token_command;
use crate::commands::value::value_command;
use crate::commands::workflow::workflow_command;
use crate::commands::workspace::workspace_command;
use crate::credentials::{Credentials, default_credentials_path};
use crate::error::CliError;
use crate::input::read_secret_stdin;
use crate::output::print_line;
use crate::session::{CSRF_COOKIE, CSRF_HEADER, SESSION_COOKIE, SessionFile};
use crate::transport::{Api, CONNECT_TIMEOUT, is_secure_credential_transport};

mod cli;
mod commands;
mod credentials;
mod error;
mod events;
mod input;
mod output;
mod session;
#[cfg(test)]
mod tests;
mod transport;

#[tokio::main]
async fn main() -> ExitCode {
    if let Err(error) = load_dotenv() {
        eprintln!("{}", error.json());
        return ExitCode::from(error.exit_code());
    }
    let parsed = Cli::command()
        .try_get_matches()
        .and_then(|matches| Cli::from_arg_matches(&matches).map(|cli| (cli, matches)));
    let cli = match parsed {
        Ok((cli, matches)) => {
            if let Err(error) = reject_shared_stdin(&matches) {
                eprintln!("{}", error.json());
                return ExitCode::from(error.exit_code());
            }
            cli
        }
        Err(error) if error.use_stderr() => {
            let error = CliError::Input(error.to_string());
            eprintln!("{}", error.json());
            return ExitCode::from(error.exit_code());
        }
        Err(error) => return print_output(error.to_string().trim_end()),
    };
    match run(cli).await {
        // Streaming commands print as they go and return nothing more.
        Ok(body) if body.is_empty() => ExitCode::SUCCESS,
        Ok(body) => print_output(&body),
        Err(error) => {
            if let Some(output) = error.output() {
                // The command's own failure decides the exit code, not
                // whether its partial output could be written.
                let _ = print_output(output);
            }
            eprintln!("{}", error.json());
            ExitCode::from(error.exit_code())
        }
    }
}

/// Prints a command's output; a reader that stopped early is not a failure.
fn print_output(text: &str) -> ExitCode {
    match print_line(text) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", error.json());
            ExitCode::from(error.exit_code())
        }
    }
}

fn health_path(command: Option<HealthCommand>) -> &'static str {
    match command {
        None => "/health",
        Some(HealthCommand::Live) => "/health/live",
        Some(HealthCommand::Ready) => "/health/ready",
        Some(HealthCommand::System) => "/system/health",
    }
}

fn load_dotenv() -> Result<(), CliError> {
    if std::env::args_os().any(|argument| argument == "--no-env") {
        return Ok(());
    }
    match dotenvy::from_filename(".env") {
        Ok(_) => Ok(()),
        Err(dotenvy::Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(CliError::Input(format!("cannot load .env: {error}"))),
    }
}

async fn run(cli: Cli) -> Result<String, CliError> {
    let server = cli.server;
    let session_file = cli.session_file;
    let credentials_file = cli.credentials_file.or_else(default_credentials_path);
    if let Command::Login { .. } | Command::Logout = cli.command {
        let credentials_file = credentials_file.ok_or_else(|| {
            CliError::Input(
                "cannot find a home directory; set ATTRICAT_CREDENTIALS_FILE".to_owned(),
            )
        })?;
        if !is_secure_credential_transport(&server) {
            return Err(CliError::Input(
                "refusing to send credentials over insecure HTTP to a non-loopback host".to_owned(),
            ));
        }
        return match cli.command {
            Command::Login { device, no_browser } => {
                let client = Client::builder()
                    .connect_timeout(CONNECT_TIMEOUT)
                    .build()
                    .map_err(|error| CliError::Transport(error.to_string()))?;
                let api = Api::new(client, server.clone());
                login(&api, &server, &credentials_file, device, !no_browser).await
            }
            _ => logout(&server, &credentials_file).await,
        };
    }
    // A personal token is the explicit automation credential. Do not even
    // read a saved browser session when one is supplied: it takes precedence
    // and avoids accidentally combining two identities on a request.
    // The operator token has its own variable, so everyday commands never send
    // it and operator commands never send a personal token by accident.
    let is_operator_command = matches!(cli.command, Command::Operator { .. });
    let token = if cli.token_stdin {
        Some(read_secret_stdin("API token")?)
    } else if is_operator_command {
        Some(std::env::var(OPERATOR_TOKEN_VARIABLE).map_err(|_| {
            CliError::Input(format!(
                "operator commands need {OPERATOR_TOKEN_VARIABLE} or --token-stdin"
            ))
        })?)
    } else {
        cli.token
    };
    let session = if token.is_some() {
        None
    } else {
        SessionFile::load(session_file.as_ref())?
    };
    // Without another credential, use the token `acli login` saved. One past
    // its expiry is left out, so the server's answer says to sign in again.
    let mut expired_login = None;
    let token = match (token, &session, &credentials_file) {
        (None, None, Some(path)) if !is_operator_command => {
            match Credentials::load(path)?.get(&server).cloned() {
                Some(login) if login.is_expired() => {
                    expired_login = Some(login.expires_at);
                    None
                }
                login => login.map(|login| login.token),
            }
        }
        (token, ..) => token,
    };
    if (token.is_some() || session.is_some()) && !is_secure_credential_transport(&server) {
        return Err(CliError::Input(
            "refusing to send credentials over insecure HTTP to a non-loopback host".to_owned(),
        ));
    }
    let mut client = Client::builder().connect_timeout(CONNECT_TIMEOUT);
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(token) = token {
        let value =
            reqwest::header::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
                CliError::Input("ATTRICAT_TOKEN contains invalid header characters".to_owned())
            })?;
        headers.insert(reqwest::header::AUTHORIZATION, value);
    }
    if let Some(session) = &session {
        headers.insert(
            reqwest::header::COOKIE,
            reqwest::header::HeaderValue::from_str(&format!(
                "{SESSION_COOKIE}={}; {CSRF_COOKIE}={}",
                session.session, session.csrf
            ))
            .map_err(|_| {
                CliError::Input("session file contains invalid cookie characters".to_owned())
            })?,
        );
        headers.insert(
            reqwest::header::HeaderName::from_static(CSRF_HEADER),
            reqwest::header::HeaderValue::from_str(&session.csrf).map_err(|_| {
                CliError::Input("session file contains invalid CSRF characters".to_owned())
            })?,
        );
    }
    if !headers.is_empty() {
        client = client.default_headers(headers);
    }
    let client = client
        .build()
        .map_err(|error| CliError::Transport(error.to_string()))?;
    let api = Api::new(client, server.clone());

    let result = match cli.command {
        Command::Login { .. } | Command::Logout => unreachable!("handled before authenticating"),
        Command::Health { command } => api.get(health_path(command)).await,
        Command::Directory { command } => directory_command(&api, command).await,
        Command::Notification { command } => notification_command(&api, command).await,
        Command::Team { command } => team_command(&api, command).await,
        Command::Lexicon { command } => lexicon_command(&api, command).await,
        Command::SavedView { command } => saved_view_command(&api, command).await,
        Command::Auth { command } => auth_command(&api, command, session_file.as_ref()).await,
        Command::Event { command } => event_command(&api, command).await,
        Command::Blueprint { command } => blueprint_command(&api, command).await,
        Command::Context { command } => context_command(&api, command).await,
        Command::ReusableAttribute { command } => reusable_attribute_command(&api, command).await,
        Command::Record { command } => record_command(&api, command).await,
        Command::Value { command } => value_command(&api, command).await,
        Command::Operator { command } => operator_command(&api, command).await,
        Command::Workspace { command } => workspace_command(&api, command).await,
        Command::Token { command } => token_command(&api, command).await,
        Command::Agent { command } => agent_command(&api, command).await,
        Command::Audit { command } => audit_command(&api, command).await,
        Command::DataHealth { command } => data_health_command(&api, command).await,
        Command::Workflow { command } => workflow_command(&api, command).await,
        Command::Rule { command } => rule_command(&api, command).await,
        Command::Extension { command } => extension_command(&api, command).await,
        Command::SolutionPack { command } => solution_pack_command(&api, command).await,
        Command::PresentationAsset { command } => presentation_asset_command(&api, command).await,
        Command::File { command } => file_command(&api, command).await,
        Command::Metrics {
            command: MetricsCommand::Get { output },
        } => api.download("/metrics", &output, None).await,
    };
    match (result, expired_login) {
        (
            Err(CliError::Api {
                status: UNAUTHORIZED,
                code,
                details,
                ..
            }),
            Some(expired_at),
        ) => Err(CliError::Api {
            status: UNAUTHORIZED,
            code,
            message: format!("the acli login for {server} expired at {expired_at}; run acli login"),
            details,
        }),
        (result, _) => result,
    }
}

const UNAUTHORIZED: u16 = 401;
