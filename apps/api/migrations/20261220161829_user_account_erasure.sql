-- When a person's account was erased at their request. The row stays, so
-- what they wrote and did keeps an author, but it names nobody: repository
-- code replaces the address and clears the name, credentials and
-- memberships in the same transaction.
ALTER TABLE users
    ADD COLUMN erased_at TIMESTAMPTZ,
    ADD CONSTRAINT users_erased_inactive_check
        CHECK (erased_at IS NULL OR (state = 'inactive' AND display_name IS NULL));
