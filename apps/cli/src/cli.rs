//! Command-line arguments shared by every command.

use std::path::PathBuf;

use clap::parser::ValueSource;
use clap::{ArgMatches, Args, Parser, Subcommand};
use url::Url;

use crate::commands::agent::AgentCommand;
use crate::commands::audit::AuditCommand;
use crate::commands::auth::AuthCommand;
use crate::commands::blueprint::BlueprintCommand;
use crate::commands::context::ContextCommand;
use crate::commands::data_health::DataHealthCommand;
use crate::commands::directory::DirectoryCommand;
use crate::commands::event::EventCommand;
use crate::commands::extension::ExtensionCommand;
use crate::commands::file::FileCommand;
use crate::commands::lexicon::LexiconCommand;
use crate::commands::notification::NotificationCommand;
use crate::commands::operator::OperatorCommand;
use crate::commands::presentation_asset::PresentationAssetCommand;
use crate::commands::record::RecordCommand;
use crate::commands::reusable_attribute::ReusableAttributeCommand;
use crate::commands::rule::RuleCommand;
use crate::commands::saved_view::SavedViewCommand;
use crate::commands::solution_pack::SolutionPackCommand;
use crate::commands::team::TeamCommand;
use crate::commands::token::TokenCommand;
use crate::commands::value::ValueCommand;
use crate::commands::workflow::WorkflowCommand;
use crate::commands::workspace::WorkspaceCommand;
use crate::error::CliError;

pub(crate) const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:3000/api";

/// Where every list response of the API holds its items.
pub(crate) const LIST_ITEMS_FIELD: &str = "items";

/// Page size `acli` asks for when a command needs one and none is given.
pub(crate) const DEFAULT_LIST_LIMIT: u32 = 25;

/// A page of a list. Omitted values use the endpoint's default, and the
/// endpoint enforces its own maximum page size.
#[derive(Args, Clone, Default)]
pub(crate) struct PageArgs {
    /// Items per page.
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    pub(crate) limit: Option<u16>,
    /// Continue after a page: its `next_cursor`.
    #[arg(long)]
    pub(crate) cursor: Option<String>,
}

/// Continues a list whose page size is fixed.
#[derive(Args, Clone, Default)]
pub(crate) struct CursorArgs {
    /// Continue after a page: its `next_cursor`.
    #[arg(long)]
    pub(crate) cursor: Option<String>,
}

impl CursorArgs {
    pub(crate) fn query(self) -> [(&'static str, Option<String>); 1] {
        [("cursor", self.cursor)]
    }
}

impl PageArgs {
    pub(crate) fn query(self) -> [(&'static str, Option<String>); 2] {
        [
            ("limit", self.limit.map(|limit| limit.to_string())),
            ("cursor", self.cursor),
        ]
    }
}

/// The argument id of `--token-stdin`.
const TOKEN_STDIN: &str = "token_stdin";
/// The id suffix every flag that reads standard input shares.
const STDIN_SUFFIX: &str = "stdin";

/// Rejects `--token-stdin` together with a command flag that also reads
/// standard input: the token would consume all of it, leaving the command an
/// empty value.
pub(crate) fn reject_shared_stdin(matches: &ArgMatches) -> Result<(), CliError> {
    if !matches.get_flag(TOKEN_STDIN) {
        return Ok(());
    }
    let mut current = matches;
    while let Some((_, command)) = current.subcommand() {
        if let Some(id) = command.ids().find(|id| {
            let id = id.as_str();
            id != TOKEN_STDIN
                && id.ends_with(STDIN_SUFFIX)
                && command.value_source(id) == Some(ValueSource::CommandLine)
        }) {
            return Err(CliError::Input(format!(
                "--token-stdin cannot be combined with --{}: both read standard input; \
                 pass the token with ATTRICAT_TOKEN instead",
                id.as_str().replace('_', "-")
            )));
        }
        current = command;
    }
    Ok(())
}

#[derive(Parser)]
#[command(
    name = "acli",
    version,
    about = "JSON-first client for the Attricat API"
)]
pub(crate) struct Cli {
    /// API base URL, including its `/api` path.
    #[arg(long, global = true, env = "ATTRICAT_API_URL", default_value = DEFAULT_SERVER_URL)]
    pub(crate) server: Url,
    /// Personal API token. Prefer ATTRICAT_TOKEN or --token-stdin to avoid
    /// exposing it in process arguments.
    #[arg(
        long,
        global = true,
        env = "ATTRICAT_TOKEN",
        hide_env_values = true,
        conflicts_with = "token_stdin"
    )]
    pub(crate) token: Option<String>,
    /// Read the personal API token from standard input.
    #[arg(long, global = true, conflicts_with = "token")]
    pub(crate) token_stdin: bool,
    /// Persist browser session and CSRF cookies for the auth commands.
    #[arg(
        long,
        global = true,
        env = "ATTRICAT_SESSION_FILE",
        value_name = "PATH"
    )]
    pub(crate) session_file: Option<PathBuf>,
    /// Where `acli login` keeps its tokens. Defaults to
    /// `$XDG_CONFIG_HOME/attricat/credentials.json`.
    #[arg(
        long,
        global = true,
        env = "ATTRICAT_CREDENTIALS_FILE",
        value_name = "PATH"
    )]
    pub(crate) credentials_file: Option<PathBuf>,
    /// Do not load environment variables from a .env file in the current directory.
    #[arg(long, global = true)]
    pub(crate) no_env: bool,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Check that the API answers; a subcommand checks something specific.
    Health {
        #[command(subcommand)]
        command: Option<HealthCommand>,
    },
    /// Sign in through the browser. Later commands use the saved token
    /// whenever no --token or --session-file is given.
    Login {
        /// Show a code to enter in any browser, for a machine whose browser
        /// cannot reach this one, such as over SSH.
        #[arg(long)]
        device: bool,
        /// Print the address to open instead of opening the browser.
        #[arg(long, conflicts_with = "device")]
        no_browser: bool,
    },
    /// Revoke and forget the token `acli login` saved for this server.
    Logout,
    /// Browser-session authentication. Use --session-file to reuse a login across commands.
    Auth {
        #[command(subcommand)]
        command: AuthCommand,
    },
    Event {
        #[command(subcommand)]
        command: EventCommand,
    },
    Blueprint {
        #[command(subcommand)]
        command: BlueprintCommand,
    },
    Context {
        #[command(subcommand)]
        command: ContextCommand,
    },
    /// Attribute definitions shared across blueprints and added to records.
    ReusableAttribute {
        #[command(subcommand)]
        command: ReusableAttributeCommand,
    },
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
    /// Workspace users and teams that assignment attributes can reference.
    Directory {
        #[command(subcommand)]
        command: DirectoryCommand,
    },
    /// Read and manage your own notification inbox in the workspace.
    Notification {
        #[command(subcommand)]
        command: NotificationCommand,
    },
    /// Manage workspace teams (requires `members.manage`).
    Team {
        #[command(subcommand)]
        command: TeamCommand,
    },
    /// Manage workspace translations for `{{…}}` references in catalog labels.
    Lexicon {
        #[command(subcommand)]
        command: LexiconCommand,
    },
    /// Create and share Explorer saved views.
    SavedView {
        #[command(subcommand)]
        command: SavedViewCommand,
    },
    Value {
        #[command(subcommand)]
        command: ValueCommand,
    },
    /// Converse with the workspace agent and approve its changes.
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    DataHealth {
        #[command(subcommand)]
        command: DataHealthCommand,
    },
    Workflow {
        #[command(subcommand)]
        command: WorkflowCommand,
    },
    Rule {
        #[command(subcommand)]
        command: RuleCommand,
    },
    /// Installed extensions, their registries, runs, schedules and connector jobs.
    Extension {
        #[command(subcommand)]
        command: ExtensionCommand,
    },
    SolutionPack {
        #[command(subcommand)]
        command: SolutionPackCommand,
    },
    /// Discover and download immutable private presentation assets.
    PresentationAsset {
        #[command(subcommand)]
        command: PresentationAssetCommand,
    },
    File {
        #[command(subcommand)]
        command: FileCommand,
    },
    /// Download Prometheus metrics to a file; metrics are intentionally not JSON.
    Metrics {
        #[command(subcommand)]
        command: MetricsCommand,
    },
    /// Deployment-level administration with the operator token, read from
    /// ATTRICAT_OPERATOR_TOKEN or --token-stdin.
    Operator {
        #[command(subcommand)]
        command: OperatorCommand,
    },
    /// Administration for the workspace selected by the bearer credential.
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
    },
    /// Personal API tokens for the authenticated user.
    Token {
        #[command(subcommand)]
        command: TokenCommand,
    },
}

#[derive(Args)]
pub(crate) struct SourceInput {
    #[arg(long, conflicts_with = "stdin")]
    pub(crate) file: Option<PathBuf>,
    #[arg(long)]
    pub(crate) stdin: bool,
}

#[derive(Subcommand)]
pub(crate) enum MetricsCommand {
    Get {
        #[arg(long)]
        output: PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum HealthCommand {
    /// Whether the API process is running.
    Live,
    /// Whether the API can serve requests; fails while it cannot.
    Ready,
    /// The running build (requires `data_health.read`).
    System,
}
