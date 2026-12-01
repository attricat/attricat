-- How a revision's records are duplicated; NULL: they cannot be.
ALTER TABLE blueprints
    ADD COLUMN duplicate JSONB;
