use std::{fs, path::PathBuf};

use clap::Parser;
use reqwest::{Client, Method};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::cli::{Cli, Command, PageArgs, SourceInput, reject_shared_stdin};
use crate::commands::agent::follow_run;
use crate::commands::data_health::data_health_path;
use crate::commands::extension::connector_job::{ConnectorJobCommand, connector_job_command};
use crate::commands::extension::operation::{
    ExtensionOperationCommand, extension_operation_command, operation_source,
};
use crate::commands::extension::schedule::{ExtensionScheduleCommand, extension_schedule_command};
use crate::commands::lexicon::lexicon_request;
use crate::commands::notification::notification_request;
use crate::commands::record::migrate_records;
use crate::commands::rule::{FindingFilterArgs, RuleCommand, rule_command};
use crate::commands::saved_view::{changed_saved_view, explorer_link};
use crate::commands::solution_pack::{
    BlueprintPublicationArgument, SolutionPackApplicationsCommand, SolutionPackChecksCommand,
    SolutionPackCommand, SolutionPackPlanCommand, blueprint_mapping_value, parse_pack_mappings,
    solution_pack_command,
};
use crate::commands::team::team_request;
use crate::commands::token::{GENERATOR_TOKEN_LABEL, GENERATOR_TOKEN_PERMISSIONS};
use crate::commands::workspace::{
    AgentSettingsCommand, WorkspaceCommand, catalog_reset_request, changed_agent_settings,
    tag_color_patch,
};
use crate::error::CliError;
use crate::events::{EventParser, ServerEvent};
use crate::input::{
    ContextFile, RelationshipFile, ValueFile, form_update_body, json_array_input, json_input,
    json_object_input, json_string_array_input, parse_stdin_lines, read_source, relationships_body,
    values_body,
};
use crate::output::{Output, write_line};
use crate::run;
use crate::session::SessionFile;
use crate::transport::{
    Api, MAX_RESPONSE_BYTES, endpoint, is_secure_credential_transport, raw_response, segment,
};

mod agent_events;
mod automation;
mod blueprints;
mod extension_dev;
mod input_files;
mod login;
mod password_login;
mod records;
mod solution_packs;
mod transport;
mod workspace;

use transport::*;

/// A credentials file that does not exist, so a test never picks up a login
/// saved on the machine running it.
fn no_saved_login() -> PathBuf {
    tempfile::tempdir().unwrap().path().join("credentials.json")
}
