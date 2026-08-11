-- Local credentials are intentionally separate from external OIDC identities.
-- The email binding below is a contact record only until an email-verification
-- provider is introduced; it must not be used for password recovery yet.
CREATE TABLE local_credentials (
    user_id UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    username TEXT NOT NULL CHECK (length(btrim(username)) BETWEEN 3 AND 32),
    password_hash TEXT NOT NULL CHECK (length(btrim(password_hash)) > 0),
    must_change_password BOOLEAN NOT NULL DEFAULT FALSE,
    password_changed_at_ms BIGINT,
    last_login_at_ms BIGINT,
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL
);

CREATE UNIQUE INDEX local_credentials_username_unique_idx
    ON local_credentials (lower(username));

CREATE TABLE user_contact_emails (
    user_id UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    email TEXT NOT NULL CHECK (length(btrim(email)) BETWEEN 3 AND 254),
    verified BOOLEAN NOT NULL DEFAULT FALSE,
    bound_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL
);

CREATE UNIQUE INDEX user_contact_emails_unique_idx
    ON user_contact_emails (lower(email));
