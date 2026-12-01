ALTER TABLE attributes
    ADD COLUMN lock_when_referenced BOOLEAN NOT NULL DEFAULT false;
