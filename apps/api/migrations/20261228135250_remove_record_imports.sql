-- The CSV extension imports files now. Its runs are extension operation runs,
-- so the built-in import's table and task kind have no use left. An import
-- keeps no records of its own: those it wrote stay as they are.
DELETE FROM tasks WHERE kind = 'record_import.v1';
ALTER TABLE tasks DROP CONSTRAINT tasks_kind_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_kind_check CHECK (
    kind IN (
        'agent_run.v1', 'event_delivery.v1', 'workflow_run.v1', 'rule_run.v1',
        'blueprint_migration_batch.v1', 'extension_operation_run.v1',
        'workspace_export.v1', 'solution_pack_install.v1'
    )
);

DROP TABLE record_imports;
