-- A CSV file being imported into one blueprint's records. The file is kept
-- until the import finishes; previews and the import itself run as
-- `record_import.v1` tasks that report their progress here.
CREATE TABLE record_imports (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    blueprint_id UUID NOT NULL,
    blueprint_code TEXT NOT NULL,
    created_by UUID NOT NULL REFERENCES users (id),
    -- The personal API token that uploaded the file, whose permissions the
    -- import keeps checking.
    token_id UUID,
    file_name TEXT NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 255),
    content TEXT,
    separator TEXT NOT NULL CHECK (separator IN (',', ';', E'\t')),
    -- Each column's header and first values, as `RecordImportFileColumn`s.
    columns JSONB NOT NULL,
    row_count INTEGER NOT NULL CHECK (row_count >= 0),
    status TEXT NOT NULL CHECK (
        status IN (
            'uploaded', 'previewing', 'previewed', 'queued', 'running',
            'completed', 'failed', 'cancelled'
        )
    ),
    -- Increases with every preview and import so each gets its own task.
    generation INTEGER NOT NULL DEFAULT 0 CHECK (generation >= 0),
    suggested_mapping JSONB,
    mapping JSONB,
    preview JSONB,
    processed_rows INTEGER NOT NULL DEFAULT 0 CHECK (processed_rows >= 0),
    created_count INTEGER NOT NULL DEFAULT 0 CHECK (created_count >= 0),
    updated_count INTEGER NOT NULL DEFAULT 0 CHECK (updated_count >= 0),
    failed_count INTEGER NOT NULL DEFAULT 0 CHECK (failed_count >= 0),
    issues JSONB NOT NULL DEFAULT '[]',
    failure_code TEXT,
    failure_message TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ
);

CREATE INDEX record_imports_creator_idx
    ON record_imports (workspace_id, created_by, created_at DESC);

ALTER TABLE tasks DROP CONSTRAINT tasks_kind_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_kind_check CHECK (
    kind IN (
        'agent_run.v1', 'event_delivery.v1', 'workflow_run.v1', 'rule_run.v1',
        'blueprint_migration_batch.v1', 'extension_operation_run.v1',
        'record_import.v1'
    )
);
