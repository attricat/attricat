//! Records each model call as agent usage of its workspace, for billing.

use uuid::Uuid;

use crate::{
    agent_provider::{OpenAiCompatibleClient, TokenUsage},
    repository::{
        AgentUsagePurpose, AttricatRepository, ModelCallOutcome, ModelCallUsage, RepositoryError,
    },
};

/// Whom and what a model call was for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MeteredCall {
    pub(crate) purpose: AgentUsagePurpose,
    pub(crate) user_id: Uuid,
    pub(crate) conversation_id: Option<Uuid>,
    pub(crate) run_id: Option<Uuid>,
}

/// What a model call returned: the tokens it reported and the tool calls it
/// asked for, or nothing when it failed.
pub(crate) enum CallResult {
    Replied {
        usage: Option<TokenUsage>,
        tool_calls: usize,
    },
    Failed,
}

impl MeteredCall {
    pub(crate) async fn record(
        &self,
        repository: &AttricatRepository,
        provider: &OpenAiCompatibleClient,
        result: CallResult,
    ) -> Result<(), RepositoryError> {
        let (usage, tool_calls, outcome) = match result {
            CallResult::Replied { usage, tool_calls } => (
                usage.unwrap_or_default(),
                tool_calls,
                ModelCallOutcome::Succeeded,
            ),
            CallResult::Failed => (TokenUsage::default(), 0, ModelCallOutcome::Failed),
        };
        repository
            .record_agent_model_call(&ModelCallUsage {
                purpose: self.purpose,
                user_id: self.user_id,
                conversation_id: self.conversation_id,
                run_id: self.run_id,
                model: provider.model(),
                input_tokens: usage.input_tokens,
                output_tokens: usage.output_tokens,
                tool_calls,
                outcome,
            })
            .await
    }

    /// Like [`Self::record`] for work that goes on without its record, which
    /// only logs a failure to keep it.
    pub(crate) async fn record_or_log(
        &self,
        repository: &AttricatRepository,
        provider: &OpenAiCompatibleClient,
        result: CallResult,
    ) {
        if let Err(error) = self.record(repository, provider, result).await {
            tracing::error!(%error, purpose = self.purpose.as_str(), "agent usage could not be recorded");
        }
    }
}
