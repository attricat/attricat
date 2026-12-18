-- Email domains whose people sign in through one workspace's identity
-- provider, so they need not know the workspace's identifier. The operator
-- sets them after checking that the workspace owns each domain; a domain
-- routes to one workspace only.
CREATE TABLE workspace_sign_in_domains (
    domain TEXT PRIMARY KEY CHECK (
        domain = lower(btrim(domain))
        AND char_length(domain) BETWEEN 3 AND 253
        AND domain ~ '^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$'
    ),
    workspace_id UUID NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX workspace_sign_in_domains_workspace_idx ON workspace_sign_in_domains (workspace_id);
