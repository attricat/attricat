-- Packs may come from the official registry as well as an uploaded archive.
ALTER TABLE solution_pack_plans
    DROP CONSTRAINT solution_pack_plans_source_kind_check,
    ADD CONSTRAINT solution_pack_plans_source_kind_check
        CHECK (source_kind IN ('local_archive', 'registry'));
ALTER TABLE solution_pack_applications
    DROP CONSTRAINT solution_pack_applications_source_kind_check,
    ADD CONSTRAINT solution_pack_applications_source_kind_check
        CHECK (source_kind IN ('local_archive', 'registry'));

-- Undoing an application removes what it created and keeps its history.
ALTER TABLE solution_pack_applications
    ADD COLUMN undone_at TIMESTAMPTZ,
    ADD COLUMN undone_by_user_id UUID REFERENCES users (id),
    DROP CONSTRAINT solution_pack_applications_state_check,
    ADD CONSTRAINT solution_pack_applications_state_check
        CHECK (state IN ('running', 'completed', 'failed', 'invalid', 'abandoned', 'undone')),
    ADD CONSTRAINT solution_pack_applications_undone_check
        CHECK ((state = 'undone') = (undone_at IS NOT NULL));

ALTER TABLE tasks DROP CONSTRAINT tasks_kind_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_kind_check CHECK (kind IN ('agent_run.v1','event_delivery.v1','workflow_run.v1','rule_run.v1','blueprint_migration_batch.v1','extension_operation_run.v1','solution_pack_install.v1'));

-- One installation of a registry pack with the prerequisites it still needs.
-- It is reviewed first, then a task applies its packs in order.
CREATE TABLE solution_pack_installs (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces (id),
    actor_user_id UUID REFERENCES users (id),
    actor_token_id UUID,
    request_id UUID NOT NULL,
    correlation_id UUID NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('review', 'queued', 'running', 'completed', 'failed')),
    include_sample_data BOOLEAN NOT NULL,
    -- Raised by each start, so a retry has its own task.
    attempt INTEGER NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    diagnostic_code TEXT CHECK (diagnostic_code IS NULL OR diagnostic_code ~ '^[a-z][a-z0-9_]*$'),
    diagnostic_message TEXT CHECK (diagnostic_message IS NULL OR octet_length(diagnostic_message) <= 4096),
    diagnostic_details JSONB CHECK (diagnostic_details IS NULL OR jsonb_typeof(diagnostic_details) = 'object'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    UNIQUE (workspace_id, id),
    CHECK ((state = 'completed') = (completed_at IS NOT NULL)),
    CHECK ((diagnostic_code IS NULL) = (diagnostic_message IS NULL)),
    CHECK (state <> 'failed' OR diagnostic_code IS NOT NULL)
);

-- Two installs at once would invalidate each other's plans.
CREATE UNIQUE INDEX solution_pack_installs_active_key
    ON solution_pack_installs (workspace_id)
    WHERE state IN ('queued', 'running');
CREATE INDEX solution_pack_installs_workspace_created_at_idx
    ON solution_pack_installs (workspace_id, created_at DESC, id DESC);

-- The packs of an installation, prerequisites first.
CREATE TABLE solution_pack_install_packs (
    install_id UUID NOT NULL,
    workspace_id UUID NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    pack_id TEXT NOT NULL,
    pack_name TEXT NOT NULL,
    pack_version TEXT NOT NULL,
    archive_sha256 TEXT NOT NULL CHECK (archive_sha256 ~ '^[0-9a-f]{64}$'),
    prefix TEXT NOT NULL,
    -- Null until the pack is planned, which waits for its prerequisites.
    plan_id UUID,
    -- Whether a start accepted the plan. One made since may install
    -- extensions nobody has agreed to yet.
    plan_accepted BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (install_id, position),
    UNIQUE (install_id, pack_id),
    FOREIGN KEY (workspace_id, install_id)
        REFERENCES solution_pack_installs (workspace_id, id),
    FOREIGN KEY (workspace_id, plan_id)
        REFERENCES solution_pack_plans (workspace_id, id)
);

CREATE INDEX solution_pack_install_packs_plan_idx
    ON solution_pack_install_packs (workspace_id, plan_id);
