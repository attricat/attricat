-- Per-workspace switches the deployment operator sets. Both default to how a
-- self-hosted installation behaves: no extension allowlist, agents on.
--
-- extension_allowlist: the extension IDs the workspace may install, enable
-- and run. NULL means no allowlist; an empty array allows none.
ALTER TABLE workspaces
    ADD COLUMN extension_allowlist TEXT[],
    ADD COLUMN agents_enabled BOOLEAN NOT NULL DEFAULT true;
