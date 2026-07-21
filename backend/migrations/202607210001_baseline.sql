CREATE TABLE IF NOT EXISTS trading_accounts (
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    account_version BIGINT NOT NULL DEFAULT 0,
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (tenant_id, account_id)
);

CREATE TABLE IF NOT EXISTS strategy_versions (
    version_code TEXT PRIMARY KEY,
    strategy_build_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    status TEXT NOT NULL,
    config_json JSONB NOT NULL,
    config_hash TEXT NOT NULL,
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL
);

ALTER TABLE strategy_versions ADD COLUMN IF NOT EXISTS strategy_build_id TEXT;

CREATE TABLE IF NOT EXISTS strategy_runs (
    run_id TEXT PRIMARY KEY,
    version_code TEXT NOT NULL REFERENCES strategy_versions(version_code),
    strategy_build_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    mode TEXT NOT NULL,
    initial_equity NUMERIC NOT NULL,
    current_equity NUMERIC NOT NULL,
    realized_pnl NUMERIC NOT NULL,
    unrealized_pnl NUMERIC NOT NULL,
    fee_total NUMERIC NOT NULL,
    max_drawdown NUMERIC NOT NULL,
    status TEXT NOT NULL,
    start_time_ms BIGINT NOT NULL,
    end_time_ms BIGINT,
    fee_model TEXT NOT NULL,
    slippage_model TEXT NOT NULL,
    config_snapshot JSONB NOT NULL
);

ALTER TABLE strategy_runs ADD COLUMN IF NOT EXISTS strategy_build_id TEXT;
ALTER TABLE strategy_runs ADD COLUMN IF NOT EXISTS config_hash TEXT;

CREATE TABLE IF NOT EXISTS order_intents (
    id BIGSERIAL PRIMARY KEY,
    client_intent_id TEXT UNIQUE NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    symbol TEXT NOT NULL,
    side TEXT NOT NULL,
    action TEXT NOT NULL,
    score INTEGER NOT NULL,
    primary_signal TEXT NOT NULL,
    reason TEXT NOT NULL,
    tags_json JSONB NOT NULL,
    status TEXT NOT NULL,
    rejection_reason TEXT,
    created_at_ms BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS fills (
    id BIGSERIAL PRIMARY KEY,
    trade_id BIGINT NOT NULL,
    order_intent_id BIGINT REFERENCES order_intents(id),
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    side TEXT NOT NULL,
    action TEXT NOT NULL,
    price NUMERIC NOT NULL,
    quantity NUMERIC NOT NULL,
    fee NUMERIC NOT NULL,
    slippage NUMERIC NOT NULL,
    trigger_price NUMERIC,
    actual_slippage_rate NUMERIC,
    filled_at_ms BIGINT NOT NULL,
    UNIQUE (run_id, trade_id)
);

ALTER TABLE fills ADD COLUMN IF NOT EXISTS trigger_price NUMERIC;
ALTER TABLE fills ADD COLUMN IF NOT EXISTS actual_slippage_rate NUMERIC;

CREATE TABLE IF NOT EXISTS positions (
    position_key TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    side TEXT NOT NULL,
    entry_price NUMERIC NOT NULL,
    mark_price NUMERIC NOT NULL,
    margin NUMERIC NOT NULL,
    leverage NUMERIC NOT NULL,
    quantity NUMERIC NOT NULL,
    unrealized_pnl NUMERIC NOT NULL,
    stop_loss NUMERIC,
    take_profit NUMERIC,
    expire_at_ms BIGINT,
    primary_signal TEXT NOT NULL,
    reason TEXT NOT NULL,
    tags_json JSONB NOT NULL,
    status TEXT NOT NULL,
    opened_at_ms BIGINT NOT NULL,
    closed_at_ms BIGINT
);

CREATE TABLE IF NOT EXISTS closed_trades (
    id BIGSERIAL PRIMARY KEY,
    closed_position_id BIGINT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    side TEXT NOT NULL,
    entry_price NUMERIC NOT NULL,
    exit_price NUMERIC NOT NULL,
    margin NUMERIC NOT NULL,
    leverage NUMERIC NOT NULL,
    quantity NUMERIC NOT NULL,
    gross_pnl NUMERIC NOT NULL,
    fee NUMERIC NOT NULL,
    net_pnl NUMERIC NOT NULL,
    primary_signal TEXT NOT NULL,
    tags_json JSONB NOT NULL,
    exit_reason TEXT NOT NULL,
    stop_loss NUMERIC,
    take_profit NUMERIC,
    expire_at_ms BIGINT,
    trigger_price NUMERIC,
    actual_slippage_rate NUMERIC,
    hold_seconds BIGINT NOT NULL,
    opened_at_ms BIGINT NOT NULL,
    closed_at_ms BIGINT NOT NULL,
    UNIQUE (run_id, closed_position_id)
);

ALTER TABLE closed_trades ADD COLUMN IF NOT EXISTS trigger_price NUMERIC;
ALTER TABLE closed_trades ADD COLUMN IF NOT EXISTS actual_slippage_rate NUMERIC;

CREATE TABLE IF NOT EXISTS equity_snapshots (
    id BIGSERIAL PRIMARY KEY,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    timestamp_ms BIGINT NOT NULL,
    equity NUMERIC NOT NULL,
    realized_pnl NUMERIC NOT NULL,
    unrealized_pnl NUMERIC NOT NULL,
    drawdown NUMERIC NOT NULL,
    open_positions_count BIGINT NOT NULL,
    UNIQUE (run_id, timestamp_ms)
);

CREATE TABLE IF NOT EXISTS ledger_entries (
    id BIGSERIAL PRIMARY KEY,
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    trade_id BIGINT NOT NULL,
    entry_type TEXT NOT NULL,
    amount NUMERIC NOT NULL,
    created_at_ms BIGINT NOT NULL,
    UNIQUE (tenant_id, account_id, run_id, trade_id, entry_type)
);

CREATE TABLE IF NOT EXISTS event_log (
    id BIGSERIAL PRIMARY KEY,
    tenant_id TEXT NOT NULL DEFAULT 'default',
    account_id TEXT NOT NULL DEFAULT 'paper',
    account_version BIGINT,
    event_type TEXT NOT NULL,
    run_id TEXT,
    version_code TEXT,
    strategy_build_id TEXT,
    aggregate_type TEXT NOT NULL,
    aggregate_id TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    created_at_ms BIGINT NOT NULL
);

ALTER TABLE event_log ADD COLUMN IF NOT EXISTS tenant_id TEXT NOT NULL DEFAULT 'default';
ALTER TABLE event_log ADD COLUMN IF NOT EXISTS account_id TEXT NOT NULL DEFAULT 'paper';
ALTER TABLE event_log ADD COLUMN IF NOT EXISTS account_version BIGINT;

CREATE UNIQUE INDEX IF NOT EXISTS event_log_account_version_idx ON event_log
    (tenant_id, account_id, account_version) WHERE account_version IS NOT NULL;

CREATE TABLE IF NOT EXISTS app_state_snapshots (
    id BIGSERIAL PRIMARY KEY,
    tenant_id TEXT NOT NULL DEFAULT 'default',
    account_id TEXT NOT NULL DEFAULT 'paper',
    snapshot_key TEXT NOT NULL,
    run_id TEXT,
    version_code TEXT,
    strategy_build_id TEXT,
    config_hash TEXT,
    payload_json JSONB NOT NULL,
    created_at_ms BIGINT NOT NULL DEFAULT (EXTRACT(EPOCH FROM NOW()) * 1000)::BIGINT
);

ALTER TABLE app_state_snapshots ADD COLUMN IF NOT EXISTS tenant_id TEXT NOT NULL DEFAULT 'default';
ALTER TABLE app_state_snapshots ADD COLUMN IF NOT EXISTS account_id TEXT NOT NULL DEFAULT 'paper';

CREATE INDEX IF NOT EXISTS app_state_tenant_identity_idx ON app_state_snapshots
    (tenant_id, account_id, version_code, strategy_build_id, config_hash, id DESC);
