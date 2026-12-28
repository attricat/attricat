-- Default extensions a workspace has been given. One row per extension keeps
-- the installer from bringing back what administrators disabled or removed.
CREATE TABLE workspace_default_extensions (
    workspace_id UUID NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    extension_id TEXT NOT NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- NULL while an installation is unfinished, which the next pass resumes.
    completed_at TIMESTAMPTZ,
    PRIMARY KEY (workspace_id, extension_id)
);
