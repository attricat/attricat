-- How many catalog resets a workspace has had. Solution-pack planning folds
-- it into the IDs it generates, so a pack re-applied after a reset creates
-- new IDs instead of reusing ones whose immutable cache entries outlive the
-- rows the reset deleted.
ALTER TABLE workspaces
    ADD COLUMN catalog_epoch BIGINT NOT NULL DEFAULT 0 CHECK (catalog_epoch >= 0);
