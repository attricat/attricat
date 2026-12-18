-- A record's values by workspace and record. Without it, a prepared
-- statement's generic plan for `workspace_id = $1 AND record_id = ANY($2)`
-- assumes an average-sized workspace and reads every value of the
-- workspace, so reading or writing one record slowed down as its workspace
-- grew.
CREATE INDEX attribute_values_workspace_record_idx
    ON attribute_values (workspace_id, record_id);
CREATE INDEX attribute_value_history_workspace_record_idx
    ON attribute_value_history (workspace_id, record_id);
