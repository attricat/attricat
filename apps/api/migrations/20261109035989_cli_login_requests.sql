-- A command-line client asking a signed-in browser for an API token. The client
-- keeps a secret verifier and only its SHA-256 digest is stored; the person
-- approving reads the short user code. A request with a callback port belongs
-- to a client listening on this machine, and redeeming it also needs the
-- approval code the browser hands that listener.
CREATE TABLE cli_login_requests (
    id UUID PRIMARY KEY,
    user_code TEXT NOT NULL UNIQUE CHECK (user_code ~ '^[0-9A-HJKMNP-TV-Z]{8}$'),
    verifier_digest BYTEA NOT NULL UNIQUE CHECK (octet_length(verifier_digest) = 32),
    client_name TEXT NOT NULL
        CHECK (client_name = btrim(client_name) AND char_length(client_name) BETWEEN 1 AND 64),
    callback_port INTEGER CHECK (callback_port BETWEEN 1024 AND 65535),
    decision TEXT CHECK (decision IN ('approved', 'denied')),
    user_id UUID REFERENCES users (id) ON DELETE CASCADE,
    workspace_id UUID REFERENCES workspaces (id) ON DELETE CASCADE,
    approval_code_digest BYTEA CHECK (octet_length(approval_code_digest) = 32),
    decided_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CHECK (expires_at > created_at),
    CHECK ((decision IS NULL) = (decided_at IS NULL)),
    CHECK (coalesce(decision = 'approved', false) = (user_id IS NOT NULL)),
    CHECK ((user_id IS NULL) = (workspace_id IS NULL)),
    CHECK (
        coalesce(decision = 'approved' AND callback_port IS NOT NULL, false)
            = (approval_code_digest IS NOT NULL)
    )
);

CREATE INDEX cli_login_requests_expires_at_idx ON cli_login_requests (expires_at);
