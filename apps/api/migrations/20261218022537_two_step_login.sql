-- Two-step login with an authenticator app (TOTP, RFC 6238). The shared
-- secret is AES-256-GCM ciphertext under the two_step_credential_key secret,
-- bound to its account. A secret without confirmed_at is an enrolment that
-- has not proven a code yet and signs nobody in. last_used_step is the time
-- step of the last code accepted, so a code is never accepted twice.
CREATE TABLE user_totp_credentials (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    secret_ciphertext BYTEA NOT NULL,
    confirmed_at TIMESTAMPTZ,
    last_used_step BIGINT CHECK (last_used_step >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);

-- One-time codes that stand in for the authenticator. Only SHA-256 digests
-- of the random codes are stored.
CREATE TABLE user_recovery_codes (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code_digest BYTEA NOT NULL CHECK (octet_length(code_digest) = 32),
    used_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (user_id, code_digest)
);

-- Members who sign in with a password must use two-step login.
ALTER TABLE workspaces ADD COLUMN two_step_required BOOLEAN NOT NULL DEFAULT false;

-- When the session's sign-in proved a two-step code, which renewal and
-- switching workspaces keep.
ALTER TABLE browser_sessions ADD COLUMN two_step_verified_at TIMESTAMPTZ;

-- A password sign-in between proving the password and receiving a session:
-- waiting for a two-step code, a choice of workspace, or both. The client
-- holds an opaque ticket and only its SHA-256 digest is stored. A ticket
-- names the account versions the password was proven against, so a password
-- change in between voids it.
CREATE TABLE sign_in_tickets (
    id UUID PRIMARY KEY,
    ticket_digest BYTEA NOT NULL UNIQUE CHECK (octet_length(ticket_digest) = 32),
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    issued_security_version INTEGER NOT NULL CHECK (issued_security_version > 0),
    issued_credential_version INTEGER NOT NULL CHECK (issued_credential_version > 0),
    -- The workspace the sign-in named, by its identifier or an invitation.
    workspace_id UUID REFERENCES workspaces (id) ON DELETE CASCADE,
    invitation_digest BYTEA CHECK (octet_length(invitation_digest) = 32),
    two_step_required BOOLEAN NOT NULL,
    two_step_verified_at TIMESTAMPTZ,
    two_step_method TEXT CHECK (two_step_method IN ('totp', 'recovery_code')),
    two_step_failures INTEGER NOT NULL DEFAULT 0 CHECK (two_step_failures >= 0),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CHECK (expires_at > created_at),
    CHECK (two_step_required OR two_step_verified_at IS NULL),
    CHECK ((two_step_verified_at IS NULL) = (two_step_method IS NULL)),
    CHECK (invitation_digest IS NULL OR workspace_id IS NOT NULL)
);

CREATE INDEX sign_in_tickets_user_idx ON sign_in_tickets (user_id, created_at DESC);
CREATE INDEX sign_in_tickets_expires_at_idx ON sign_in_tickets (expires_at);
