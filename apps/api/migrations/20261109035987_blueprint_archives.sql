-- A record blueprint taken out of use: it is no longer offered for new
-- records or as a choice, while its existing records keep working. Restoring
-- the blueprint deletes its row. Blueprint revisions share one id, so the
-- archive applies to every revision.
CREATE TABLE blueprint_archives (
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    blueprint_id UUID NOT NULL,
    archived_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    archived_by_user_id UUID REFERENCES users (id),
    PRIMARY KEY (workspace_id, blueprint_id)
);
