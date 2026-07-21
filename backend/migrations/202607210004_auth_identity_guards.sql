CREATE UNIQUE INDEX identities_verified_email_unique_idx
    ON identities (lower(email))
    WHERE email_verified = TRUE;
