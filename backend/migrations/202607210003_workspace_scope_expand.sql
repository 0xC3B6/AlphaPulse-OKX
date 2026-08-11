ALTER TABLE trading_accounts ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE strategy_runs ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE order_intents ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE fills ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE positions ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE closed_trades ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE equity_snapshots ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE ledger_entries ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE event_log ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE app_state_snapshots ADD COLUMN IF NOT EXISTS workspace_id UUID;

ALTER TABLE invitations ALTER COLUMN created_by DROP NOT NULL;
ALTER TABLE invitations ADD COLUMN IF NOT EXISTS claim_workspace_id UUID REFERENCES workspaces(id);
ALTER TABLE invitations ADD COLUMN IF NOT EXISTS grant_platform_admin BOOLEAN NOT NULL DEFAULT FALSE;

DO $$
BEGIN
    IF to_regclass('risk_guard_events') IS NOT NULL THEN
        EXECUTE 'ALTER TABLE risk_guard_events ADD COLUMN IF NOT EXISTS workspace_id UUID';
    END IF;
END;
$$;

DO $$
DECLARE
    legacy_user_id CONSTANT UUID := '00000000-0000-4000-8000-000000000001';
    legacy_workspace_id CONSTANT UUID := '00000000-0000-4000-8000-000000000002';
    ownership_scope_count BIGINT;
    private_rows_exist BOOLEAN;
    unowned_rows BIGINT;
BEGIN
    SELECT COUNT(*) INTO ownership_scope_count
    FROM (
        SELECT tenant_id, account_id FROM trading_accounts
        UNION
        SELECT tenant_id, account_id FROM ledger_entries
        UNION
        SELECT tenant_id, account_id FROM event_log
        UNION
        SELECT tenant_id, account_id FROM app_state_snapshots
    ) ownership_scopes;

    SELECT
        EXISTS(SELECT 1 FROM trading_accounts)
        OR EXISTS(SELECT 1 FROM strategy_runs)
        OR EXISTS(SELECT 1 FROM order_intents)
        OR EXISTS(SELECT 1 FROM fills)
        OR EXISTS(SELECT 1 FROM positions)
        OR EXISTS(SELECT 1 FROM closed_trades)
        OR EXISTS(SELECT 1 FROM equity_snapshots)
        OR EXISTS(SELECT 1 FROM ledger_entries)
        OR EXISTS(SELECT 1 FROM event_log)
        OR EXISTS(SELECT 1 FROM app_state_snapshots)
    INTO private_rows_exist;

    IF ownership_scope_count > 1 THEN
        RAISE EXCEPTION
            'ambiguous legacy ownership: found % tenant/account scopes; migration refuses to guess',
            ownership_scope_count;
    END IF;

    IF private_rows_exist AND ownership_scope_count = 0 THEN
        RAISE EXCEPTION
            'ambiguous legacy ownership: private rows exist without a tenant/account scope';
    END IF;

    IF private_rows_exist THEN
        INSERT INTO users (
            id, status, display_name, default_locale, created_at_ms, updated_at_ms
        ) VALUES (
            legacy_user_id, 'pending_claim', 'Legacy Owner', 'zh', 0, 0
        ) ON CONFLICT (id) DO NOTHING;

        INSERT INTO workspaces (
            id, kind, status, name, created_at_ms, updated_at_ms
        ) VALUES (
            legacy_workspace_id, 'personal', 'active', 'Legacy Workspace', 0, 0
        ) ON CONFLICT (id) DO NOTHING;

        INSERT INTO memberships (
            workspace_id, user_id, role, status, created_at_ms, updated_at_ms
        ) VALUES (
            legacy_workspace_id, legacy_user_id, 'owner', 'active', 0, 0
        ) ON CONFLICT (workspace_id, user_id) DO NOTHING;

        INSERT INTO user_preferences (user_id, locale, updated_at_ms)
        VALUES (legacy_user_id, 'zh', 0)
        ON CONFLICT (user_id) DO NOTHING;

        INSERT INTO user_notification_preferences (user_id, updated_at_ms)
        VALUES (legacy_user_id, 0)
        ON CONFLICT (user_id) DO NOTHING;

        UPDATE trading_accounts SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE strategy_runs SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE order_intents SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE fills SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE positions SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE closed_trades SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE equity_snapshots SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE ledger_entries SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE event_log SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
        UPDATE app_state_snapshots SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;

        IF to_regclass('risk_guard_events') IS NOT NULL THEN
            EXECUTE format(
                'UPDATE risk_guard_events SET workspace_id = %L WHERE workspace_id IS NULL',
                legacy_workspace_id
            );
        END IF;

        SELECT
            (SELECT COUNT(*) FROM trading_accounts WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM strategy_runs WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM order_intents WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM fills WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM positions WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM closed_trades WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM equity_snapshots WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM ledger_entries WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM event_log WHERE workspace_id IS NULL)
            + (SELECT COUNT(*) FROM app_state_snapshots WHERE workspace_id IS NULL)
        INTO unowned_rows;

        IF unowned_rows <> 0 THEN
            RAISE EXCEPTION 'workspace backfill incomplete: % private rows remain unowned', unowned_rows;
        END IF;
    END IF;
END;
$$;

CREATE INDEX IF NOT EXISTS trading_accounts_workspace_idx
    ON trading_accounts (workspace_id, tenant_id, account_id);
CREATE INDEX IF NOT EXISTS strategy_runs_workspace_idx
    ON strategy_runs (workspace_id, start_time_ms DESC);
CREATE INDEX IF NOT EXISTS order_intents_workspace_idx
    ON order_intents (workspace_id, created_at_ms DESC);
CREATE INDEX IF NOT EXISTS fills_workspace_idx
    ON fills (workspace_id, filled_at_ms DESC);
CREATE INDEX IF NOT EXISTS positions_workspace_idx
    ON positions (workspace_id, status, opened_at_ms DESC);
CREATE INDEX IF NOT EXISTS closed_trades_workspace_idx
    ON closed_trades (workspace_id, closed_at_ms DESC);
CREATE INDEX IF NOT EXISTS equity_snapshots_workspace_idx
    ON equity_snapshots (workspace_id, timestamp_ms DESC);
CREATE INDEX IF NOT EXISTS ledger_entries_workspace_idx
    ON ledger_entries (workspace_id, created_at_ms DESC);
CREATE INDEX IF NOT EXISTS event_log_workspace_idx
    ON event_log (workspace_id, created_at_ms DESC);
CREATE INDEX IF NOT EXISTS app_state_snapshots_workspace_idx
    ON app_state_snapshots (workspace_id, id DESC);

DO $$
BEGIN
    IF to_regclass('risk_guard_events') IS NOT NULL THEN
        EXECUTE 'CREATE INDEX IF NOT EXISTS risk_guard_events_workspace_idx
                 ON risk_guard_events (workspace_id)';
    END IF;
END;
$$;
