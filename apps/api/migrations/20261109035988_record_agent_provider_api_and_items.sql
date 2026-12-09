-- The wire API each run spoke to its provider with, beside the provider URL
-- and model it already records. Runs before this spoke Chat Completions.
ALTER TABLE agent_runs
    ADD COLUMN provider_api TEXT NOT NULL DEFAULT 'chat_completions'
        CHECK (provider_api IN ('chat_completions', 'responses'));

-- Opaque output items a provider needs sent back with an assistant's tool
-- calls, such as encrypted reasoning, as the provider returned them. They are
-- never shown to users or given to tools and extensions, and they go with
-- their message.
ALTER TABLE conversation_messages
    ADD COLUMN provider_items JSONB
        CHECK (provider_items IS NULL OR jsonb_typeof(provider_items) = 'array');
