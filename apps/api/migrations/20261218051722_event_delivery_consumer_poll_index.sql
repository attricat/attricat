-- Open dispatcher-handled deliveries per consumer, so a workspace's poll and
-- the per-tick search for workspaces with due deliveries do not read past
-- other workspaces' backlogs in the global poll index.
CREATE INDEX event_deliveries_open_consumer_idx
    ON event_deliveries (consumer_id, status, next_attempt_at, lease_until)
    WHERE task_id IS NULL AND status IN ('pending', 'leased');
