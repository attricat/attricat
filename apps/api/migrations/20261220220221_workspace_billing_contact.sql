-- The address of whoever pays for the workspace, which the operator sets.
-- Attricat bills nobody; it keeps the address so that the person's account
-- is not deleted while they still answer for the workspace's payments.
ALTER TABLE workspaces
    ADD COLUMN billing_contact_email TEXT,
    ADD CONSTRAINT workspaces_billing_contact_email_check CHECK (
        billing_contact_email = lower(btrim(billing_contact_email))
        AND position('@' IN billing_contact_email) > 1
    );
