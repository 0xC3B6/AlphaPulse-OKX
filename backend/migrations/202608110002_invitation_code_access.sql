-- Invitation codes are the only admission credential for the beta.  Email is
-- retained as OIDC profile metadata, but it is not a registration gate or a
-- cross-provider identity key.
DROP INDEX IF EXISTS identities_verified_email_unique_idx;
