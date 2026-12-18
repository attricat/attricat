-- Agent usage, metered for billing. Usage outlives the conversations, runs
-- and members it came from, so these tables refer to them by ID only.

-- The operator's monthly limit on agent tokens. NULL means unlimited.
ALTER TABLE workspaces
    ADD COLUMN agent_monthly_token_budget BIGINT CHECK (agent_monthly_token_budget > 0);

-- One row per accepted agent run and per model call, for attribution.
CREATE TABLE agent_usage_events (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    usage_month DATE NOT NULL CHECK (extract(day FROM usage_month) = 1),
    kind TEXT NOT NULL CHECK (kind IN ('run', 'model_call')),
    purpose TEXT NOT NULL CHECK (purpose IN ('agent_run', 'conversation_title', 'smart_fill')),
    user_id UUID NOT NULL,
    conversation_id UUID,
    run_id UUID,
    model TEXT NOT NULL CHECK (char_length(model) BETWEEN 1 AND 512),
    outcome TEXT CHECK (outcome IN ('succeeded', 'failed')),
    input_tokens BIGINT NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens BIGINT NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    tool_calls INTEGER NOT NULL DEFAULT 0 CHECK (tool_calls >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((kind = 'model_call') = (outcome IS NOT NULL)),
    CHECK (kind = 'model_call' OR (input_tokens = 0 AND output_tokens = 0 AND tool_calls = 0))
);
CREATE INDEX agent_usage_events_month_idx ON agent_usage_events (workspace_id, usage_month, created_at);
CREATE INDEX agent_usage_events_run_idx ON agent_usage_events (workspace_id, run_id) WHERE run_id IS NOT NULL;

-- The same usage summed per month, member and model, kept current in the
-- transaction that writes each event, so a month's total is a small sum.
CREATE TABLE agent_usage_months (
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    usage_month DATE NOT NULL CHECK (extract(day FROM usage_month) = 1),
    user_id UUID NOT NULL,
    model TEXT NOT NULL CHECK (char_length(model) BETWEEN 1 AND 512),
    runs BIGINT NOT NULL DEFAULT 0 CHECK (runs >= 0),
    model_calls BIGINT NOT NULL DEFAULT 0 CHECK (model_calls >= 0),
    failed_model_calls BIGINT NOT NULL DEFAULT 0 CHECK (failed_model_calls BETWEEN 0 AND model_calls),
    input_tokens BIGINT NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens BIGINT NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    tool_calls BIGINT NOT NULL DEFAULT 0 CHECK (tool_calls >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, usage_month, user_id, model)
);

-- The budget warnings sent to owners, so each goes out once per month and
-- budget.
CREATE TABLE agent_usage_budget_warnings (
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    usage_month DATE NOT NULL CHECK (extract(day FROM usage_month) = 1),
    threshold_percent SMALLINT NOT NULL CHECK (threshold_percent IN (80, 100)),
    budget_tokens BIGINT NOT NULL CHECK (budget_tokens > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, usage_month, threshold_percent, budget_tokens)
);
