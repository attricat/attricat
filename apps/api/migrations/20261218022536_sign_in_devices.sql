-- Browsers an account has signed in from before. The browser keeps an opaque
-- secret in a cookie and only its SHA-256 digest is stored, once per account
-- that signed in with it. Failed password attempts from such a browser count
-- against that browser alone, so strangers guessing at an address cannot lock
-- its owner out.
CREATE TABLE sign_in_devices (
    device_digest BYTEA NOT NULL CHECK (octet_length(device_digest) = 32),
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    last_signed_in_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (device_digest, user_id),
    CHECK (expires_at > created_at)
);

CREATE INDEX sign_in_devices_user_idx ON sign_in_devices (user_id, last_signed_in_at DESC);
CREATE INDEX sign_in_devices_expires_at_idx ON sign_in_devices (expires_at);
