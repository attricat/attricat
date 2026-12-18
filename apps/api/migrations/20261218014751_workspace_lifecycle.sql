-- The operator suspends a workspace before deleting it. Deleting is a second
-- step that only a suspended workspace accepts.
ALTER TABLE workspaces
    ADD COLUMN suspended_at TIMESTAMPTZ,
    ADD COLUMN deletion_requested_at TIMESTAMPTZ,
    ADD CONSTRAINT workspaces_deletion_needs_suspension_check
        CHECK (deletion_requested_at IS NULL OR suspended_at IS NOT NULL);

-- What remains of a deleted workspace: its ID, who asked, when, and how far
-- the deletion got. It holds no customer data and no foreign key, so it
-- outlives the workspace row. While `phase` is not `completed` it is also the
-- durable, leased job that does the deleting.
CREATE TABLE workspace_deletions (
    id UUID PRIMARY KEY,
    requested_by TEXT NOT NULL CHECK (requested_by IN ('operator')),
    requested_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    phase TEXT NOT NULL DEFAULT 'rows' CHECK (phase IN ('rows', 'objects', 'completed')),
    rows_deleted BIGINT NOT NULL DEFAULT 0 CHECK (rows_deleted >= 0),
    objects_deleted BIGINT NOT NULL DEFAULT 0 CHECK (objects_deleted >= 0),
    users_deleted BIGINT NOT NULL DEFAULT 0 CHECK (users_deleted >= 0),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    available_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    lease_owner TEXT CHECK (length(lease_owner) BETWEEN 1 AND 128),
    lease_token UUID,
    lease_until TIMESTAMPTZ,
    last_error_code TEXT CHECK (length(last_error_code) BETWEEN 1 AND 64),
    last_error_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT workspace_deletions_completed_check
        CHECK ((phase = 'completed') = (completed_at IS NOT NULL)),
    CONSTRAINT workspace_deletions_lease_check
        CHECK ((lease_owner IS NULL) = (lease_token IS NULL)
            AND (lease_owner IS NULL) = (lease_until IS NULL))
);

CREATE INDEX workspace_deletions_due_idx ON workspace_deletions (available_at)
    WHERE phase <> 'completed';

-- Stored objects of deleted rows, recorded in the transaction that deleted
-- them and removed once object storage confirms the deletion.
CREATE TABLE workspace_deletion_objects (
    deletion_id UUID NOT NULL REFERENCES workspace_deletions (id),
    object_key TEXT NOT NULL CHECK (length(object_key) > 0),
    PRIMARY KEY (deletion_id, object_key)
);

-- People who belonged to the workspace when its deletion started, so their
-- accounts can be removed afterwards unless something else still needs them.
CREATE TABLE workspace_deletion_users (
    deletion_id UUID NOT NULL REFERENCES workspace_deletions (id),
    user_id UUID NOT NULL,
    PRIMARY KEY (deletion_id, user_id)
);
