CREATE TABLE users (
    id UUID PRIMARY KEY,
    status TEXT NOT NULL CHECK (status IN ('pending_claim', 'active', 'suspended', 'deleted')),
    display_name TEXT NOT NULL CHECK (length(btrim(display_name)) BETWEEN 1 AND 120),
    default_locale TEXT NOT NULL CHECK (default_locale IN ('zh', 'en', 'ja')),
    suspended_reason TEXT,
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    CHECK (status <> 'suspended' OR suspended_reason IS NOT NULL)
);

CREATE TABLE identities (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    issuer TEXT NOT NULL CHECK (length(btrim(issuer)) > 0),
    subject TEXT NOT NULL CHECK (length(btrim(subject)) > 0),
    email TEXT NOT NULL,
    email_verified BOOLEAN NOT NULL DEFAULT FALSE,
    created_at_ms BIGINT NOT NULL,
    last_login_at_ms BIGINT,
    UNIQUE (issuer, subject)
);

CREATE INDEX identities_user_id_idx ON identities (user_id);
CREATE INDEX identities_email_idx ON identities (lower(email));

CREATE TABLE user_preferences (
    user_id UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    locale TEXT NOT NULL CHECK (locale IN ('zh', 'en', 'ja')),
    theme TEXT NOT NULL DEFAULT 'system' CHECK (theme IN ('system', 'light', 'dark')),
    timezone TEXT NOT NULL DEFAULT 'Asia/Shanghai',
    updated_at_ms BIGINT NOT NULL
);

CREATE TABLE user_notification_preferences (
    user_id UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    email_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    browser_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    quiet_hours_start TEXT,
    quiet_hours_end TEXT,
    timezone TEXT NOT NULL DEFAULT 'Asia/Shanghai',
    updated_at_ms BIGINT NOT NULL,
    CHECK ((quiet_hours_start IS NULL) = (quiet_hours_end IS NULL))
);

CREATE TABLE workspaces (
    id UUID PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('personal', 'organization')),
    status TEXT NOT NULL CHECK (status IN ('active', 'suspended', 'deleted')),
    name TEXT NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 120),
    suspended_reason TEXT,
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    CHECK (status <> 'suspended' OR suspended_reason IS NOT NULL)
);

CREATE TABLE memberships (
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('owner', 'admin', 'operator', 'viewer')),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended', 'removed')),
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (workspace_id, user_id)
);

CREATE UNIQUE INDEX memberships_one_owner_per_workspace_idx
    ON memberships (workspace_id) WHERE role = 'owner' AND status = 'active';
CREATE INDEX memberships_user_id_idx ON memberships (user_id, status);

CREATE TABLE platform_roles (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('platform_admin', 'audit_reader')),
    granted_by UUID NOT NULL REFERENCES users(id),
    granted_at_ms BIGINT NOT NULL,
    PRIMARY KEY (user_id, role)
);

CREATE TABLE invitations (
    id UUID PRIMARY KEY,
    token_hash BYTEA NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    email TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending', 'accepted', 'revoked', 'expired')),
    created_by UUID NOT NULL REFERENCES users(id),
    accepted_by UUID REFERENCES users(id),
    expires_at_ms BIGINT NOT NULL,
    consumed_at_ms BIGINT,
    created_at_ms BIGINT NOT NULL,
    CHECK (expires_at_ms > created_at_ms),
    CHECK (status <> 'accepted' OR (accepted_by IS NOT NULL AND consumed_at_ms IS NOT NULL))
);

CREATE INDEX invitations_expiry_idx ON invitations (status, expires_at_ms);
CREATE UNIQUE INDEX invitations_pending_email_idx
    ON invitations (lower(email)) WHERE status = 'pending' AND email IS NOT NULL;

CREATE TABLE legal_acceptances (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    document_type TEXT NOT NULL CHECK (document_type IN ('terms', 'privacy', 'risk_disclosure')),
    document_version TEXT NOT NULL,
    accepted_at_ms BIGINT NOT NULL,
    UNIQUE (user_id, document_type, document_version)
);

CREATE TABLE data_requests (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id),
    workspace_id UUID REFERENCES workspaces(id),
    request_type TEXT NOT NULL CHECK (request_type IN ('export', 'delete')),
    status TEXT NOT NULL CHECK (status IN ('pending', 'processing', 'completed', 'rejected', 'cancelled')),
    requested_at_ms BIGINT NOT NULL,
    completed_at_ms BIGINT,
    reason TEXT
);

CREATE INDEX data_requests_user_status_idx ON data_requests (user_id, status, requested_at_ms DESC);

CREATE TABLE plans (
    code TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('active', 'retired')),
    grace_period_days INTEGER NOT NULL DEFAULT 0 CHECK (grace_period_days BETWEEN 0 AND 365),
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL
);

CREATE TABLE plan_entitlements (
    plan_code TEXT NOT NULL REFERENCES plans(code) ON DELETE CASCADE,
    entitlement_key TEXT NOT NULL,
    value_json JSONB NOT NULL,
    PRIMARY KEY (plan_code, entitlement_key),
    CHECK (jsonb_typeof(value_json) IN ('boolean', 'number', 'string'))
);

CREATE TABLE workspace_subscriptions (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    plan_code TEXT NOT NULL REFERENCES plans(code),
    source TEXT NOT NULL CHECK (source IN ('manual', 'promotion', 'payment')),
    status TEXT NOT NULL CHECK (status IN ('active', 'grace', 'expired', 'cancelled')),
    starts_at_ms BIGINT NOT NULL,
    ends_at_ms BIGINT NOT NULL,
    granted_by UUID REFERENCES users(id),
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    CHECK (ends_at_ms > starts_at_ms)
);

CREATE UNIQUE INDEX workspace_subscriptions_one_current_idx
    ON workspace_subscriptions (workspace_id)
    WHERE status IN ('active', 'grace');
CREATE INDEX workspace_subscriptions_expiry_idx
    ON workspace_subscriptions (status, ends_at_ms);

CREATE TABLE subscription_overrides (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    entitlement_key TEXT NOT NULL,
    value_json JSONB NOT NULL,
    starts_at_ms BIGINT NOT NULL,
    ends_at_ms BIGINT NOT NULL,
    reason TEXT NOT NULL CHECK (length(btrim(reason)) > 0),
    created_by UUID NOT NULL REFERENCES users(id),
    created_at_ms BIGINT NOT NULL,
    CHECK (ends_at_ms > starts_at_ms),
    CHECK (jsonb_typeof(value_json) IN ('boolean', 'number', 'string'))
);

CREATE INDEX subscription_overrides_active_idx
    ON subscription_overrides (workspace_id, starts_at_ms, ends_at_ms);

CREATE TABLE usage_events (
    id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL,
    quantity BIGINT NOT NULL CHECK (quantity >= 0),
    idempotency_key TEXT NOT NULL CHECK (length(btrim(idempotency_key)) > 0),
    occurred_at_ms BIGINT NOT NULL,
    created_at_ms BIGINT NOT NULL,
    UNIQUE (workspace_id, idempotency_key)
);

CREATE INDEX usage_events_workspace_time_idx
    ON usage_events (workspace_id, occurred_at_ms DESC);

CREATE TABLE audit_events (
    id UUID PRIMARY KEY,
    actor_user_id UUID REFERENCES users(id),
    workspace_id UUID REFERENCES workspaces(id),
    action TEXT NOT NULL CHECK (length(btrim(action)) > 0),
    target_type TEXT NOT NULL CHECK (length(btrim(target_type)) > 0),
    target_id TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('success', 'denied', 'failure')),
    reason TEXT,
    request_id TEXT,
    metadata_json JSONB NOT NULL DEFAULT '{}'::JSONB CHECK (jsonb_typeof(metadata_json) = 'object'),
    created_at_ms BIGINT NOT NULL
);

CREATE INDEX audit_events_workspace_time_idx
    ON audit_events (workspace_id, created_at_ms DESC);
CREATE INDEX audit_events_actor_time_idx
    ON audit_events (actor_user_id, created_at_ms DESC);
CREATE INDEX audit_events_action_time_idx
    ON audit_events (action, created_at_ms DESC);

CREATE FUNCTION reject_audit_event_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'audit_events are append-only';
END;
$$;

CREATE TRIGGER audit_events_append_only
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION reject_audit_event_mutation();

INSERT INTO plans (code, name, status, grace_period_days, created_at_ms, updated_at_ms)
VALUES ('beta', 'Beta', 'active', 7, 0, 0);

INSERT INTO plan_entitlements (plan_code, entitlement_key, value_json) VALUES
    ('beta', 'can_paper_trade', 'true'::JSONB),
    ('beta', 'can_run_strategy', 'true'::JSONB),
    ('beta', 'alerts_enabled', 'true'::JSONB),
    ('beta', 'history_retention_days', '30'::JSONB),
    ('beta', 'max_active_strategies', '1'::JSONB);
