CREATE TABLE workspace_trading_settings (
    workspace_id UUID PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
    initial_balance NUMERIC NOT NULL DEFAULT 10000 CHECK (initial_balance > 0),
    default_leverage NUMERIC NOT NULL DEFAULT 10
        CHECK (default_leverage >= 1 AND default_leverage <= 50),
    max_open_positions SMALLINT NOT NULL DEFAULT 5
        CHECK (max_open_positions >= 1 AND max_open_positions <= 5),
    updated_by UUID REFERENCES users(id),
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL
);

-- Preserve restored v0.1.3 behavior only for the migrated Legacy Workspace.
-- Every normal workspace uses the confirmed 10x default.
INSERT INTO workspace_trading_settings (
    workspace_id,
    initial_balance,
    default_leverage,
    max_open_positions,
    created_at_ms,
    updated_at_ms
)
SELECT
    id,
    10000,
    CASE
        WHEN id = '00000000-0000-4000-8000-000000000002'::UUID THEN 20
        ELSE 10
    END,
    5,
    0,
    0
FROM workspaces
ON CONFLICT (workspace_id) DO NOTHING;

ALTER TABLE workspace_trading_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE workspace_trading_settings FORCE ROW LEVEL SECURITY;

CREATE POLICY workspace_trading_settings_isolation ON workspace_trading_settings
    USING (
        workspace_id = current_setting('app.workspace_id', true)::UUID
    )
    WITH CHECK (
        workspace_id = current_setting('app.workspace_id', true)::UUID
    );
