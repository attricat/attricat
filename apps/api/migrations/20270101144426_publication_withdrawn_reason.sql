-- Why a record's approval in a channel ended, kept so an item an exporter left
-- live after an edit can still be unpublished. NULL while published, and for
-- approvals that ended before this column existed.
ALTER TABLE record_channel_publications
    ADD COLUMN withdrawn_reason TEXT
    CHECK (withdrawn_reason IN ('manual', 'record_changed', 'checks_failed', 'context_changed'));
