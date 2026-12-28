-- A search run acts on the records a search found when it started, read a page
-- at a time. It only reads them, so losing access to some never blocks it.
ALTER TABLE extension_operation_runs
    DROP CONSTRAINT extension_operation_runs_selection_scope_check,
    ADD CONSTRAINT extension_operation_runs_selection_scope_check
        CHECK (selection_scope IN ('selection', 'blueprint', 'search'));
