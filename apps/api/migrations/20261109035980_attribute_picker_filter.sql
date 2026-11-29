-- Conditions on a relationship's targets that the web record picker applies,
-- such as stock above zero. Saved links are not checked against them.
ALTER TABLE attributes
    ADD COLUMN picker_filter JSONB CHECK (picker_filter IS NULL OR jsonb_typeof(picker_filter) = 'array');
