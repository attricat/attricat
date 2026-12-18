-- Demo workspaces: a public demo running as one workspace of a shared
-- installation. The operator turns `demo` on; it defaults to off, so every
-- existing workspace behaves as before. See docs/demo-workspaces.md.
ALTER TABLE workspaces
    ADD COLUMN demo BOOLEAN NOT NULL DEFAULT false;

-- The shared password of a demo workspace's sample accounts, which the
-- workspace's sign-in page publishes. It is deliberately public, so it is
-- stored as given; the accounts' credentials keep only its hash.
CREATE TABLE workspace_sample_logins (
    workspace_id UUID PRIMARY KEY REFERENCES workspaces (id),
    password TEXT NOT NULL CHECK (octet_length(password) BETWEEN 1 AND 1024),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The accounts the operator gave a demo workspace, one per built-in role
-- at a time. An account is the sample account of one workspace only (the
-- primary key), and stays one after its sign-in is withdrawn, so it can never
-- join another workspace or change what every visitor shares.
CREATE TABLE workspace_sample_accounts (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    role_code TEXT NOT NULL CHECK (role_code IN ('viewer', 'editor', 'admin')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX workspace_sample_accounts_workspace_idx
    ON workspace_sample_accounts (workspace_id);
