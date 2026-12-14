-- `transfer.exchange-v1`: one row per exchange key of a run, written before
-- any network I/O. Like deliveries it holds no URL, header value or
-- credential: only a digest of the request, the response status, the safe
-- response headers the rule returns and the input artifact holding the body.
CREATE TABLE extension_operation_http_exchanges (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces(id),
    operation_run_id UUID NOT NULL REFERENCES extension_operation_runs(id),
    exchange_key TEXT NOT NULL CHECK (char_length(exchange_key) BETWEEN 1 AND 128),
    request_artifact_id UUID NOT NULL REFERENCES extension_operation_artifacts(id),
    request_digest TEXT NOT NULL CHECK (char_length(request_digest) = 64),
    state TEXT NOT NULL DEFAULT 'uncertain' CHECK (state IN ('uncertain', 'completed', 'too_large')),
    http_status INTEGER CHECK (http_status BETWEEN 100 AND 599),
    response_headers JSONB NOT NULL DEFAULT '{}'::jsonb,
    response_artifact_id UUID REFERENCES extension_operation_artifacts(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (operation_run_id, exchange_key),
    CHECK (state = 'uncertain' OR http_status IS NOT NULL),
    CHECK (response_artifact_id IS NULL OR state = 'completed')
);
CREATE INDEX extension_operation_http_exchanges_run_idx ON extension_operation_http_exchanges(workspace_id, operation_run_id, created_at);
