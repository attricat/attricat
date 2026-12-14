-- The exact `host:port` an administrator approved with a host-permission
-- grant whose rule targets a private network or takes its host from
-- configuration. Other grants leave it empty.
ALTER TABLE extension_grants
    ADD COLUMN destination TEXT
        CHECK (destination IS NULL OR (grant_kind = 'host_permission' AND char_length(destination) BETWEEN 3 AND 300));
