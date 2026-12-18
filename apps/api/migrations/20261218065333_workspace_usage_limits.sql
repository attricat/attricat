-- What a workspace stores, measured for its limits, and the limits the
-- deployment operator sets. A missing row or a NULL limit means unlimited.
-- The counts are a folded total: transactions add their changes to
-- workspace_usage_changes, and maintenance folds those into these columns
-- and reconciles them with the stored data. See docs/usage-limits.md.
CREATE TABLE workspace_usage (
    workspace_id UUID PRIMARY KEY REFERENCES workspaces (id),
    record_count BIGINT NOT NULL DEFAULT 0,
    file_bytes BIGINT NOT NULL DEFAULT 0,
    record_limit BIGINT CHECK (record_limit >= 0),
    file_bytes_limit BIGINT CHECK (file_bytes_limit >= 0),
    -- When usage first went past each limit, which starts its grace period.
    records_exceeded_at TIMESTAMPTZ,
    files_exceeded_at TIMESTAMPTZ,
    -- The highest warning already sent for each limit: 0, 80 or 100 percent.
    records_warned_percent SMALLINT NOT NULL DEFAULT 0
        CHECK (records_warned_percent IN (0, 80, 100)),
    files_warned_percent SMALLINT NOT NULL DEFAULT 0
        CHECK (files_warned_percent IN (0, 80, 100)),
    reconciled_at TIMESTAMPTZ,
    -- The workspace's attricat_generation the counts were reconciled at;
    -- publishing can change which blueprints' records count.
    reconciled_generation BIGINT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One row per writing transaction, keyed by its transaction ID, so writers
-- never wait for one another on a shared counter row.
CREATE TABLE workspace_usage_changes (
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    transaction_id BIGINT NOT NULL,
    records BIGINT NOT NULL DEFAULT 0,
    file_bytes BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (workspace_id, transaction_id)
);

-- When a deleted file's stored objects were removed. Its bytes stop counting.
ALTER TABLE files ADD COLUMN purged_at TIMESTAMPTZ;

-- Purges before this column existed left no mark on the file. A deleted file
-- whose grace has passed and that no purge job still waits for or retries
-- has had its objects removed.
UPDATE files f SET purged_at = f.purge_after
WHERE f.deleted_at IS NOT NULL
  AND f.purge_after <= now()
  AND NOT EXISTS (
      SELECT 1 FROM file_processing_jobs j
      WHERE j.file_id = f.id AND j.kind = 'purge'
        AND j.status IN ('queued', 'running', 'retryable', 'failed')
  );

CREATE INDEX files_unpurged_bytes_idx ON files (workspace_id)
    INCLUDE (byte_size) WHERE purged_at IS NULL;

-- Lets reconciliation count a workspace's live, non-sample records from the
-- index alone.
CREATE INDEX records_usage_idx ON records (workspace_id, blueprint_id, blueprint_version)
    WHERE deleted_at IS NULL AND NOT ('attricat.sample' = ANY (system_tags));
