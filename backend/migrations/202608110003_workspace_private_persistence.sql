-- Private paper-trading rows are owned by a workspace, never by a process
-- configuration value. The compatibility tenant/account columns remain only
-- while legacy data is retired; RLS is the authoritative isolation boundary.

ALTER TABLE strategy_candidate_events ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE position_context_events ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE equity_candles ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE account_state_current ADD COLUMN IF NOT EXISTS workspace_id UUID;
ALTER TABLE account_state_backups ADD COLUMN IF NOT EXISTS workspace_id UUID;

DO $$
DECLARE
    legacy_user_id CONSTANT UUID := '00000000-0000-4000-8000-000000000001';
    legacy_workspace_id CONSTANT UUID := '00000000-0000-4000-8000-000000000002';
    private_rows_exist BOOLEAN;
BEGIN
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
        OR EXISTS(SELECT 1 FROM strategy_candidate_events)
        OR EXISTS(SELECT 1 FROM position_context_events)
        OR EXISTS(SELECT 1 FROM equity_candles)
        OR EXISTS(SELECT 1 FROM account_state_current)
        OR EXISTS(SELECT 1 FROM account_state_backups)
    INTO private_rows_exist;

    -- The explicit `AccountScope::legacy()` compatibility runtime needs a
    -- target even on a newly initialized development database. It is never a
    -- fallback default for a user-derived workspace scope.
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
    ) SELECT
        legacy_workspace_id, legacy_user_id, 'owner', 'active', 0, 0
    WHERE NOT EXISTS (
        SELECT 1 FROM memberships
        WHERE workspace_id = legacy_workspace_id AND role = 'owner' AND status = 'active'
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
    UPDATE strategy_candidate_events SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
    UPDATE position_context_events SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
    UPDATE equity_candles SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
    UPDATE account_state_current SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;
    UPDATE account_state_backups SET workspace_id = legacy_workspace_id WHERE workspace_id IS NULL;

    IF to_regclass('risk_guard_events') IS NOT NULL THEN
        EXECUTE format(
            'UPDATE risk_guard_events SET workspace_id = %L WHERE workspace_id IS NULL',
            legacy_workspace_id
        );
    END IF;
END;
$$;

ALTER TABLE event_log RENAME TO domain_event_log;
ALTER TABLE app_state_snapshots RENAME TO workspace_recovery_snapshots;

DO $$
DECLARE
    private_table TEXT;
    private_tables CONSTANT TEXT[] := ARRAY[
        'trading_accounts',
        'strategy_runs',
        'order_intents',
        'fills',
        'positions',
        'closed_trades',
        'equity_snapshots',
        'ledger_entries',
        'domain_event_log',
        'workspace_recovery_snapshots',
        'strategy_candidate_events',
        'position_context_events',
        'equity_candles',
        'account_state_current',
        'account_state_backups'
    ];
BEGIN
    FOREACH private_table IN ARRAY private_tables LOOP
        EXECUTE format(
            'ALTER TABLE %I ADD CONSTRAINT %I FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE RESTRICT',
            private_table,
            private_table || '_workspace_id_fkey'
        );
        EXECUTE format(
            'ALTER TABLE %I ALTER COLUMN workspace_id SET DEFAULT (current_setting(''app.workspace_id'', true)::UUID)',
            private_table
        );
        EXECUTE format(
            'ALTER TABLE %I ALTER COLUMN workspace_id SET NOT NULL',
            private_table
        );
        EXECUTE format(
            'CREATE INDEX %I ON %I (workspace_id)',
            private_table || '_workspace_scope_idx',
            private_table
        );
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', private_table);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', private_table);
        EXECUTE format('DROP POLICY IF EXISTS workspace_private_isolation ON %I', private_table);
        EXECUTE format(
            'CREATE POLICY workspace_private_isolation ON %I
             USING (workspace_id = current_setting(''app.workspace_id'', true)::UUID)
             WITH CHECK (workspace_id = current_setting(''app.workspace_id'', true)::UUID)',
            private_table
        );
    END LOOP;

    IF to_regclass('risk_guard_events') IS NOT NULL THEN
        EXECUTE 'ALTER TABLE risk_guard_events ALTER COLUMN workspace_id SET DEFAULT (current_setting(''app.workspace_id'', true)::UUID)';
        EXECUTE 'ALTER TABLE risk_guard_events ALTER COLUMN workspace_id SET NOT NULL';
        EXECUTE 'ALTER TABLE risk_guard_events ADD CONSTRAINT risk_guard_events_workspace_id_fkey FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE RESTRICT';
        EXECUTE 'CREATE INDEX risk_guard_events_workspace_scope_idx ON risk_guard_events (workspace_id)';
        EXECUTE 'ALTER TABLE risk_guard_events ENABLE ROW LEVEL SECURITY';
        EXECUTE 'ALTER TABLE risk_guard_events FORCE ROW LEVEL SECURITY';
        EXECUTE 'DROP POLICY IF EXISTS workspace_private_isolation ON risk_guard_events';
        EXECUTE 'CREATE POLICY workspace_private_isolation ON risk_guard_events
                 USING (workspace_id = current_setting(''app.workspace_id'', true)::UUID)
                 WITH CHECK (workspace_id = current_setting(''app.workspace_id'', true)::UUID)';
    END IF;
END;
$$;
