-- An owned_records attribute names the blueprint whose records are part of
-- the record and the relationship of that blueprint that links them back.
-- It replaces the owned_by_target flag on the linking relationship.
ALTER TABLE attributes
    DROP COLUMN owned_by_target,
    ADD COLUMN owned_blueprint_code TEXT,
    ADD COLUMN back_link TEXT,
    ADD CONSTRAINT attributes_owned_records_shape CHECK (
        (value_type = 'owned_records') = (owned_blueprint_code IS NOT NULL AND back_link IS NOT NULL)
        AND (owned_blueprint_code IS NULL) = (back_link IS NULL)
    );

-- Owned records are always copied now, so the depth a duplicate asked for
-- is gone from stored policies.
UPDATE blueprints SET duplicate = duplicate - 'owned_depth' WHERE duplicate ? 'owned_depth';
