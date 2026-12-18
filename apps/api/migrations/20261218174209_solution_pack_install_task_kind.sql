-- Registry installs (`solution_pack_install.v1`) and the hosted task kinds
-- each redefined this constraint without the other's kinds.
ALTER TABLE tasks DROP CONSTRAINT tasks_kind_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_kind_check CHECK (
    kind IN (
        'agent_run.v1', 'event_delivery.v1', 'workflow_run.v1', 'rule_run.v1',
        'blueprint_migration_batch.v1', 'extension_operation_run.v1',
        'record_import.v1', 'workspace_export.v1', 'solution_pack_install.v1'
    )
);
