-- Full workspace exports: one ZIP archive of a workspace's data and files,
-- written by `workspace_export.v1` tasks as a multipart upload to object
-- storage and kept until `expires_at`.

CREATE TABLE workspace_exports (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    status TEXT NOT NULL
        CHECK (status IN ('queued', 'running', 'ready', 'failed', 'expired')),
    -- `member` exports name the member who asked; `operator` ones nobody.
    requested_by TEXT NOT NULL CHECK (requested_by IN ('member', 'operator')),
    requested_by_user_id UUID REFERENCES users (id),
    object_key TEXT NOT NULL,
    upload_id TEXT,
    part_bytes BIGINT NOT NULL CHECK (part_bytes > 0),
    -- Where the writer stands; it resumes from here after a restart.
    progress JSONB NOT NULL DEFAULT '{}'::jsonb,
    records_total BIGINT NOT NULL DEFAULT 0 CHECK (records_total >= 0),
    records_done BIGINT NOT NULL DEFAULT 0 CHECK (records_done >= 0),
    files_total BIGINT NOT NULL DEFAULT 0 CHECK (files_total >= 0),
    files_done BIGINT NOT NULL DEFAULT 0 CHECK (files_done >= 0),
    bytes_written BIGINT NOT NULL DEFAULT 0 CHECK (bytes_written >= 0),
    byte_size BIGINT CHECK (byte_size IS NULL OR byte_size >= 0),
    failure_code TEXT,
    failure_message TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ,
    UNIQUE (workspace_id, id),
    CHECK ((requested_by = 'member') = (requested_by_user_id IS NOT NULL)),
    CHECK (status <> 'ready' OR (byte_size IS NOT NULL AND expires_at IS NOT NULL))
);

-- One export at a time per workspace.
CREATE UNIQUE INDEX workspace_exports_one_working_idx
    ON workspace_exports (workspace_id) WHERE status IN ('queued', 'running');

CREATE INDEX workspace_exports_workspace_created_idx
    ON workspace_exports (workspace_id, created_at DESC);

CREATE INDEX workspace_exports_expiry_idx
    ON workspace_exports (expires_at) WHERE status = 'ready';

-- Uploaded parts, in order, until the upload completes.
CREATE TABLE workspace_export_parts (
    workspace_id UUID NOT NULL,
    export_id UUID NOT NULL,
    part_number INTEGER NOT NULL CHECK (part_number BETWEEN 1 AND 10000),
    etag TEXT NOT NULL,
    byte_size BIGINT NOT NULL CHECK (byte_size > 0),
    PRIMARY KEY (workspace_id, export_id, part_number),
    FOREIGN KEY (workspace_id, export_id)
        REFERENCES workspace_exports (workspace_id, id) ON DELETE CASCADE
);

-- The archive's finished entries, which its central directory lists at the
-- end.
CREATE TABLE workspace_export_entries (
    workspace_id UUID NOT NULL,
    export_id UUID NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    name TEXT NOT NULL,
    crc32 BIGINT NOT NULL CHECK (crc32 BETWEEN 0 AND 4294967295),
    compressed_size BIGINT NOT NULL CHECK (compressed_size >= 0),
    uncompressed_size BIGINT NOT NULL CHECK (uncompressed_size >= 0),
    header_offset BIGINT NOT NULL CHECK (header_offset >= 0),
    zip64 BOOLEAN NOT NULL,
    PRIMARY KEY (workspace_id, export_id, position),
    FOREIGN KEY (workspace_id, export_id)
        REFERENCES workspace_exports (workspace_id, id) ON DELETE CASCADE
);

ALTER TABLE tasks DROP CONSTRAINT tasks_kind_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_kind_check CHECK (
    kind IN (
        'agent_run.v1', 'event_delivery.v1', 'workflow_run.v1', 'rule_run.v1',
        'blueprint_migration_batch.v1', 'extension_operation_run.v1',
        'record_import.v1', 'workspace_export.v1'
    )
);
