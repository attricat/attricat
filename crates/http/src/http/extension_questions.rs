//! What field notes and form assists share: both call a command the extension
//! declares, inside the host's own request, and check its answer.

use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use super::{AppState, error::ApiError};
use crate::{
    constants::DEFAULT_CONTEXT_CODE,
    extension_runtime::ExtensionHook,
    extensions::validate_schema,
    repository::{AttricatRepository, ExtensionRuntimeInstallation},
};

/// One kind of question, and the contract its answers keep.
pub(super) struct Question {
    /// How errors name it, such as `form assist`.
    pub(super) name: &'static str,
    pub(super) hook: ExtensionHook,
    /// The answer contract every extension shares, beyond its command's own
    /// response schema.
    pub(super) contract: &'static Value,
}

impl Question {
    /// Calls the extension's declared command and checks its answer against
    /// the command's own response schema and the shared contract.
    pub(super) async fn ask<T: DeserializeOwned>(
        &self,
        state: &AppState,
        repository: AttricatRepository,
        installation: &ExtensionRuntimeInstallation,
        command_id: &str,
        request: &Value,
        locale: &str,
    ) -> Result<T, String> {
        let command = installation
            .manifest
            .server
            .as_ref()
            .and_then(|server| {
                server
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
            })
            .ok_or_else(|| format!("the {} command is not declared", self.name))?;
        validate_schema(&command.request_schema, request).map_err(|error| error.to_string())?;
        let request = request.to_string();
        if request.len() > command.max_request_bytes as usize {
            return Err("the request exceeds the command's byte limit".into());
        }
        let response = state
            .extension_runtime
            .invoke_command(
                installation,
                repository,
                self.hook,
                &command.handler,
                &request,
                &crate::extension_runtime::Viewer::speaking(locale),
                command.max_response_bytes,
            )
            .await
            .map_err(|error| error.to_string())?;
        let answer: Value =
            serde_json::from_str(&response).map_err(|_| "the answer is not JSON".to_owned())?;
        validate_schema(&command.response_schema, &answer).map_err(|error| error.to_string())?;
        let violations = attricat_validation::validate_json_schema(self.contract, &answer)?;
        if let Some(violation) = violations.first() {
            return Err(format!(
                "the answer breaks the {} contract at '{}': {}",
                self.name, violation.instance_path, violation.message
            ));
        }
        serde_json::from_value(answer).map_err(|error| error.to_string())
    }
}

/// The value context a question is about: the one the client named, or
/// `default`.
pub(super) async fn context_or_default(
    repository: &AttricatRepository,
    context_id: Option<Uuid>,
) -> Result<Uuid, ApiError> {
    match context_id {
        Some(context_id) => Ok(context_id),
        None => repository
            .list_contexts()
            .await?
            .into_iter()
            .find(|context| context.code == DEFAULT_CONTEXT_CODE)
            .map(|context| context.id)
            .ok_or_else(|| ApiError::not_found("default context")),
    }
}
