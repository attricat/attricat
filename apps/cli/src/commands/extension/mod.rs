pub(crate) mod connection;
pub(crate) mod connector_job;
pub(crate) mod dev;
pub(crate) mod export;
pub(crate) mod operation;
pub(crate) mod registry;
pub(crate) mod run;
pub(crate) mod scaffold;
pub(crate) mod schedule;
pub(crate) mod validate;
pub(crate) mod webhook;

use std::path::PathBuf;

use clap::Subcommand;
use serde_json::json;
use uuid::Uuid;

use crate::error::CliError;
use crate::input::{json_input, json_object_input, read_secret_stdin};
use crate::transport::{Api, ZSTD_MEDIA_TYPE, segment, with_query};
use connection::{ConnectionCommand, connection_command};
use connector_job::{ConnectorJobCommand, connector_job_command};
use export::{ExportCommand, export_command};
use operation::{ExtensionOperationCommand, extension_operation_command};
use registry::{ExtensionRegistryCommand, extension_registry_command};
use run::{ExtensionRunCommand, extension_run_command};
use schedule::{ExtensionScheduleCommand, extension_schedule_command};
use webhook::{WebhookCommand, webhook_command};

#[derive(Subcommand)]
pub(crate) enum ExtensionCommand {
    /// List installed extensions.
    List,
    Get {
        extension_id: String,
    },
    Install {
        #[arg(long)]
        owner: String,
        #[arg(long)]
        repository: String,
        #[arg(long)]
        release_id: u64,
    },
    Sideload {
        #[arg(long)]
        file: PathBuf,
    },
    /// Create a native UI extension (Preact and the Attricat UI kit) in a
    /// new directory, optionally with a server component. Needs no server.
    New {
        directory: PathBuf,
        /// The manifest's attricat.id.
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "My extension")]
        name: String,
        /// A local checkout of attricat-extension-sdk to link the packages to.
        #[arg(long)]
        sdk: Option<PathBuf>,
        /// Also create a Rust server component with one command.
        #[arg(long)]
        with_server: bool,
    },
    /// Check an extension without a server: a directory's manifest and the
    /// files it declares, or a packed archive, as this CLI's host version
    /// would on upload.
    Validate {
        /// An extension directory or a .tar.zst archive.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Rebuild an extension's Worker bundle or server component and hot-swap
    /// it in a development server (ATTRICAT_DEVTOOLS=true), keeping the
    /// installed release and its grants. Watches until interrupted.
    Dev {
        extension_id: String,
        /// The built Worker bundle, as the manifest's client_native path.
        /// Defaults to dist/ui.js unless only --component is given.
        #[arg(long)]
        bundle: Option<PathBuf>,
        /// The built server component, as the manifest's server_wasm path.
        #[arg(long)]
        component: Option<PathBuf>,
        /// A shell command that rebuilds the bundle before each swap.
        #[arg(long)]
        build: Option<String>,
        /// Files or directories whose changes trigger a rebuild.
        #[arg(long, default_value = "src")]
        watch: Vec<PathBuf>,
        /// Swap once and exit.
        #[arg(long)]
        once: bool,
    },
    /// Upgrade to a newer registry release, or with --file to a newer local
    /// archive. Grants that still apply are kept; the rest need granting again.
    Upgrade {
        extension_id: String,
        #[arg(long, conflicts_with = "file", required_unless_present = "file")]
        owner: Option<String>,
        #[arg(long, conflicts_with = "file", required_unless_present = "file")]
        repository: Option<String>,
        #[arg(long, conflicts_with = "file", required_unless_present = "file")]
        release_id: Option<u64>,
        /// A .tar.zst archive of a newer version of this extension.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    Remove {
        extension_id: String,
    },
    /// List the enabled extensions' client contributions; with a blueprint,
    /// only those in scope for that blueprint version.
    Runtime {
        #[arg(long, requires = "blueprint_version")]
        blueprint_id: Option<Uuid>,
        #[arg(long, requires = "blueprint_id", value_parser = clap::value_parser!(i64).range(1..))]
        blueprint_version: Option<i64>,
    },
    WorkspaceMode {
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: bool,
    },
    Configure {
        extension_id: String,
        #[arg(long)]
        configuration: String,
    },
    Grant {
        extension_id: String,
        #[arg(long)]
        grant_kind: String,
        #[arg(long)]
        grant_id: String,
        /// The exact `host:port` approved with a host permission that
        /// targets a private network or takes its host from configuration.
        #[arg(long)]
        destination: Option<String>,
    },
    Revoke {
        extension_id: String,
        #[arg(long)]
        grant_kind: String,
        #[arg(long)]
        grant_id: String,
    },
    Enable {
        extension_id: String,
    },
    Disable {
        extension_id: String,
    },
    Quarantine {
        extension_id: String,
        #[arg(long)]
        diagnostic_code: String,
    },
    Artifact {
        extension_id: String,
        contribution_id: String,
        #[arg(long)]
        output: PathBuf,
    },
    Storage {
        extension_id: String,
        contribution_id: String,
        release_id: Uuid,
        #[arg(long)]
        body: String,
    },
    Command {
        extension_id: String,
        contribution_id: String,
        #[arg(long)]
        release_id: Uuid,
        #[arg(long)]
        command_id: String,
        #[arg(long)]
        payload: String,
    },
    /// Inspect, adopt or repair the record annotations an extension owns.
    Annotations {
        #[command(subcommand)]
        command: AnnotationCommand,
    },
    /// Registries to discover and install extensions from.
    Registry {
        #[command(subcommand)]
        command: ExtensionRegistryCommand,
    },
    /// Server-side operation runs.
    Operation {
        #[command(subcommand)]
        command: ExtensionOperationCommand,
    },
    /// Your own interactive runs, started from extension actions.
    Run {
        #[command(subcommand)]
        command: ExtensionRunCommand,
    },
    /// Operations that run on an interval.
    Schedule {
        #[command(subcommand)]
        command: ExtensionScheduleCommand,
    },
    /// Blueprint connector jobs that extensions run.
    ConnectorJob {
        #[command(subcommand)]
        command: ConnectorJobCommand,
    },
    /// Credentials an extension uses to reach an external system.
    Connection {
        #[command(subcommand)]
        command: ConnectionCommand,
    },
    /// Public endpoints through which external systems send webhooks.
    Webhook {
        #[command(subcommand)]
        command: WebhookCommand,
    },
    /// Where connector exports sent records, and resending them.
    Export {
        #[command(subcommand)]
        command: ExportCommand,
    },
    /// Request budgets for an extension's outbound hosts, lowered below what
    /// it declares.
    Budget {
        #[command(subcommand)]
        command: BudgetCommand,
    },
    /// An extension's secrets, which only its component can read.
    Secret {
        #[command(subcommand)]
        command: SecretCommand,
    },
    /// The order and visibility of extension contributions in each outlet.
    Layout {
        #[command(subcommand)]
        command: LayoutCommand,
    },
}

#[derive(Subcommand)]
pub(crate) enum BudgetCommand {
    List {
        extension_id: String,
    },
    /// Allow at most `--requests` per `--per-seconds` to one host.
    Set {
        extension_id: String,
        host_permission_id: String,
        #[arg(long)]
        requests: i32,
        #[arg(long)]
        per_seconds: i32,
    },
    /// Return a host to the budget the extension declares.
    Reset {
        extension_id: String,
        host_permission_id: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum SecretCommand {
    /// List the secrets the extension declares and those set for it; values
    /// are never returned.
    List {
        extension_id: String,
    },
    /// Create or replace a secret with the value on standard input.
    Set {
        extension_id: String,
        name: String,
        #[arg(long, required = true)]
        value_stdin: bool,
    },
    Delete {
        extension_id: String,
        name: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum LayoutCommand {
    Get,
    /// Replace the layout with a JSON document or a file containing it.
    Set {
        #[arg(long)]
        layout: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum AnnotationCommand {
    /// Inventory an extension's annotation namespace.
    Namespace { extension_id: String },
    /// Adopt existing annotations under the extension's name.
    Adopt { extension_id: String },
    /// Operator repair or cleanup of one extension's annotations on a record.
    Repair {
        extension_id: String,
        record_id: Uuid,
        /// Annotation patch JSON object or path to a JSON file.
        #[arg(long)]
        patch: String,
    },
}

pub(crate) async fn extension_command(
    api: &Api,
    command: ExtensionCommand,
) -> Result<String, CliError> {
    match command {
        ExtensionCommand::List => api.get("/extensions").await,
        ExtensionCommand::Get { extension_id } => api.get(&extension_path(&extension_id, "")).await,
        ExtensionCommand::Install {
            owner,
            repository,
            release_id,
        } => {
            api.post_json(
                "/extensions",
                json!({ "owner": owner, "repository": repository, "release_id": release_id }),
            )
            .await
        }
        ExtensionCommand::Sideload { file } => {
            api.upload("/extensions/sideload", &file, ZSTD_MEDIA_TYPE)
                .await
        }
        ExtensionCommand::New {
            directory,
            id,
            name,
            sdk,
            with_server,
        } => scaffold::scaffold(&directory, &id, &name, sdk.as_deref(), with_server),
        ExtensionCommand::Validate { path } => validate::validate(&path),
        ExtensionCommand::Dev {
            extension_id,
            bundle,
            component,
            build,
            watch,
            once,
        } => {
            dev::dev(
                api,
                dev::DevOptions {
                    extension_id,
                    bundle: bundle.or_else(|| {
                        component
                            .is_none()
                            .then(|| PathBuf::from(dev::DEFAULT_BUNDLE_PATH))
                    }),
                    server: component,
                    build,
                    watch,
                    once,
                },
            )
            .await
        }
        ExtensionCommand::Upgrade {
            extension_id,
            file: Some(file),
            ..
        } => {
            api.upload(
                &extension_path(&extension_id, "/upgrade-archive"),
                &file,
                ZSTD_MEDIA_TYPE,
            )
            .await
        }
        ExtensionCommand::Upgrade {
            extension_id,
            owner,
            repository,
            release_id,
            file: None,
        } => {
            api.post_json(
                &extension_path(&extension_id, "/upgrade"),
                json!({ "owner": owner, "repository": repository, "release_id": release_id }),
            )
            .await
        }
        ExtensionCommand::Remove { extension_id } => {
            api.delete(&extension_path(&extension_id, "")).await
        }
        ExtensionCommand::Runtime {
            blueprint_id,
            blueprint_version,
        } => {
            api.get(&with_query(
                "/extensions/runtime",
                [
                    ("blueprint_id", blueprint_id.map(|id| id.to_string())),
                    (
                        "blueprint_version",
                        blueprint_version.map(|version| version.to_string()),
                    ),
                ],
            ))
            .await
        }
        ExtensionCommand::WorkspaceMode { enabled } => {
            api.put_json("/workspace/extensions-mode", json!({ "enabled": enabled }))
                .await
        }
        ExtensionCommand::Configure {
            extension_id,
            configuration,
        } => {
            let configuration = json_input(&configuration, "--configuration")?;
            api.put_json(
                &extension_path(&extension_id, "/configuration"),
                json!({ "configuration": configuration }),
            )
            .await
        }
        ExtensionCommand::Grant {
            extension_id,
            grant_kind,
            grant_id,
            destination,
        } => {
            api.post_json(
                &extension_path(&extension_id, "/grants"),
                json!({ "grant_kind": grant_kind, "grant_id": grant_id, "destination": destination }),
            )
            .await
        }
        ExtensionCommand::Revoke {
            extension_id,
            grant_kind,
            grant_id,
        } => {
            api.delete(&extension_path(
                &extension_id,
                &format!("/grants/{}/{}", segment(&grant_kind), segment(&grant_id)),
            ))
            .await
        }
        ExtensionCommand::Enable { extension_id } => {
            api.post(&extension_path(&extension_id, "/enable")).await
        }
        ExtensionCommand::Disable { extension_id } => {
            api.post(&extension_path(&extension_id, "/disable")).await
        }
        ExtensionCommand::Quarantine {
            extension_id,
            diagnostic_code,
        } => {
            api.post_json(
                &extension_path(&extension_id, "/quarantine"),
                json!({ "diagnostic_code": diagnostic_code }),
            )
            .await
        }
        ExtensionCommand::Artifact {
            extension_id,
            contribution_id,
            output,
        } => {
            let path = contribution_path(&extension_id, &contribution_id, "/artifact");
            api.download(&path, &output, None).await
        }
        ExtensionCommand::Storage {
            extension_id,
            contribution_id,
            release_id,
            body,
        } => {
            let path = contribution_path(
                &extension_id,
                &contribution_id,
                &format!("/storage/{}", segment(release_id)),
            );
            api.post_json(&path, json_input(&body, "--body")?).await
        }
        ExtensionCommand::Command {
            extension_id,
            contribution_id,
            release_id,
            command_id,
            payload,
        } => {
            let body = json!({
                "release_id": release_id,
                "command_id": command_id,
                "payload": json_input(&payload, "--payload")?,
            });
            api.post_json(
                &contribution_path(&extension_id, &contribution_id, "/command"),
                body,
            )
            .await
        }
        ExtensionCommand::Annotations { command } => annotation_command(api, command).await,
        ExtensionCommand::Registry { command } => extension_registry_command(api, command).await,
        ExtensionCommand::Operation { command } => extension_operation_command(api, command).await,
        ExtensionCommand::Run { command } => extension_run_command(api, command).await,
        ExtensionCommand::Schedule { command } => extension_schedule_command(api, command).await,
        ExtensionCommand::ConnectorJob { command } => connector_job_command(api, command).await,
        ExtensionCommand::Connection { command } => connection_command(api, command).await,
        ExtensionCommand::Webhook { command } => webhook_command(api, command).await,
        ExtensionCommand::Export { command } => export_command(api, command).await,
        ExtensionCommand::Budget { command } => budget_command(api, command).await,
        ExtensionCommand::Secret { command } => match command {
            SecretCommand::List { extension_id } => {
                api.get(&extension_path(&extension_id, "/secrets")).await
            }
            SecretCommand::Set {
                extension_id, name, ..
            } => {
                let value = read_secret_stdin("secret value")?;
                api.put_json(
                    &secret_path(&extension_id, &name),
                    json!({ "value": value }),
                )
                .await
            }
            SecretCommand::Delete { extension_id, name } => {
                api.delete(&secret_path(&extension_id, &name)).await
            }
        },
        ExtensionCommand::Layout { command } => match command {
            LayoutCommand::Get => api.get(LAYOUT_PATH).await,
            LayoutCommand::Set { layout } => {
                api.put_json(LAYOUT_PATH, json_input(&layout, "--layout")?)
                    .await
            }
        },
    }
}

fn secret_path(extension_id: &str, name: &str) -> String {
    extension_path(extension_id, &format!("/secrets/{}", segment(name)))
}

const LAYOUT_PATH: &str = "/workspace/extension-layout";

async fn budget_command(api: &Api, command: BudgetCommand) -> Result<String, CliError> {
    match command {
        BudgetCommand::List { extension_id } => {
            api.get(&extension_path(&extension_id, "/host-permission-budgets"))
                .await
        }
        BudgetCommand::Set {
            extension_id,
            host_permission_id,
            requests,
            per_seconds,
        } => {
            api.put_json(
                &budget_path(&extension_id, &host_permission_id),
                json!({ "requests": requests, "per_seconds": per_seconds }),
            )
            .await
        }
        BudgetCommand::Reset {
            extension_id,
            host_permission_id,
        } => {
            api.delete(&budget_path(&extension_id, &host_permission_id))
                .await
        }
    }
}

fn budget_path(extension_id: &str, host_permission_id: &str) -> String {
    extension_path(
        extension_id,
        &format!("/host-permission-budgets/{}", segment(host_permission_id)),
    )
}

async fn annotation_command(api: &Api, command: AnnotationCommand) -> Result<String, CliError> {
    match command {
        AnnotationCommand::Namespace { extension_id } => {
            api.get(&extension_path(&extension_id, "/annotation-namespace"))
                .await
        }
        AnnotationCommand::Adopt { extension_id } => {
            api.post(&extension_path(&extension_id, "/annotation-namespace"))
                .await
        }
        AnnotationCommand::Repair {
            extension_id,
            record_id,
            patch,
        } => {
            api.post_json(
                &extension_path(
                    &extension_id,
                    &format!("/annotation-namespace/records/{}", segment(record_id)),
                ),
                json_object_input(&patch, "--patch")?,
            )
            .await
        }
    }
}

/// `/extensions/{extension_id}` followed by `rest`.
pub(crate) fn extension_path(extension_id: &str, rest: &str) -> String {
    format!("/extensions/{}{rest}", segment(extension_id))
}

/// `/extensions/{extension_id}/{contribution_id}` followed by `rest`.
pub(crate) fn contribution_path(extension_id: &str, contribution_id: &str, rest: &str) -> String {
    extension_path(
        extension_id,
        &format!("/{}{rest}", segment(contribution_id)),
    )
}
