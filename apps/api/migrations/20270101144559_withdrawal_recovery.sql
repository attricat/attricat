-- Latest expired withdrawal per record and channel. A NULL channel denotes
-- the record deletion itself, visible only on the unscoped feed.
CREATE TABLE withdrawal_recovery (
    workspace_id UUID NOT NULL,
    record_id UUID NOT NULL,
    context_id UUID,
    sequence BIGINT NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL,
    cause TEXT,
    PRIMARY KEY (workspace_id, sequence),
    UNIQUE NULLS NOT DISTINCT (workspace_id, record_id, context_id),
    FOREIGN KEY (workspace_id, record_id) REFERENCES records (workspace_id, id) ON DELETE CASCADE
);

CREATE INDEX withdrawal_recovery_channel_idx
    ON withdrawal_recovery (workspace_id, context_id, sequence);
