-- This migration carries forward the runtime storage contract that existed in
-- the pre-SQLx startup DDL.  It is intentionally additive so an existing
-- restored-v0.1.3 database can first adopt the baseline migration chain.

ALTER TABLE strategy_versions ADD COLUMN IF NOT EXISTS parent_version TEXT;
ALTER TABLE strategy_versions ADD COLUMN IF NOT EXISTS variant_id TEXT;
UPDATE strategy_versions
SET parent_version = split_part(version_code, '/', 1)
WHERE parent_version IS NULL OR BTRIM(parent_version) = '';
UPDATE strategy_versions
SET variant_id = COALESCE(NULLIF(split_part(version_code, '/', 2), ''), 'baseline')
WHERE variant_id IS NULL OR BTRIM(variant_id) = '';
ALTER TABLE strategy_versions ALTER COLUMN parent_version SET NOT NULL;
ALTER TABLE strategy_versions ALTER COLUMN variant_id SET NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS strategy_versions_parent_variant_idx
    ON strategy_versions (parent_version, variant_id);

ALTER TABLE strategy_runs ADD COLUMN IF NOT EXISTS parent_version TEXT;
ALTER TABLE strategy_runs ADD COLUMN IF NOT EXISTS variant_id TEXT;
UPDATE strategy_runs
SET parent_version = split_part(version_code, '/', 1)
WHERE parent_version IS NULL OR BTRIM(parent_version) = '';
UPDATE strategy_runs
SET variant_id = COALESCE(NULLIF(split_part(version_code, '/', 2), ''), 'baseline')
WHERE variant_id IS NULL OR BTRIM(variant_id) = '';
ALTER TABLE strategy_runs ALTER COLUMN parent_version SET NOT NULL;
ALTER TABLE strategy_runs ALTER COLUMN variant_id SET NOT NULL;
CREATE INDEX IF NOT EXISTS strategy_runs_parent_variant_idx
    ON strategy_runs (parent_version, variant_id, start_time_ms DESC);

CREATE TABLE IF NOT EXISTS strategy_candidate_events (
    event_key TEXT NOT NULL,
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    parent_version TEXT NOT NULL,
    variant_id TEXT NOT NULL,
    experiment_key TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    bucket_start_ms BIGINT NOT NULL,
    symbol TEXT NOT NULL,
    side TEXT NOT NULL,
    primary_signal TEXT NOT NULL,
    disposition TEXT NOT NULL,
    rejection_reason TEXT,
    ranking BIGINT,
    first_observed_at_ms BIGINT NOT NULL,
    last_observed_at_ms BIGINT NOT NULL,
    observation_count BIGINT NOT NULL,
    first_score INTEGER NOT NULL,
    high_score INTEGER NOT NULL,
    low_score INTEGER NOT NULL,
    last_score INTEGER NOT NULL,
    reason TEXT NOT NULL,
    planned_margin NUMERIC NOT NULL,
    planned_leverage NUMERIC NOT NULL,
    planned_stop_loss NUMERIC,
    planned_take_profit NUMERIC,
    session_context_json JSONB NOT NULL,
    event_context_json JSONB NOT NULL,
    risk_tags_json JSONB NOT NULL,
    feature_snapshot_json JSONB NOT NULL,
    market_snapshot_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, account_id, event_key)
);
CREATE INDEX IF NOT EXISTS strategy_candidate_events_lookup_idx
    ON strategy_candidate_events
    (tenant_id, account_id, experiment_key, run_id, bucket_start_ms, symbol);

CREATE TABLE IF NOT EXISTS position_context_events (
    event_key TEXT NOT NULL,
    position_key TEXT NOT NULL,
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    parent_version TEXT NOT NULL,
    variant_id TEXT NOT NULL,
    experiment_key TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    event_kind TEXT NOT NULL,
    bucket_start_ms BIGINT NOT NULL,
    symbol TEXT NOT NULL,
    side TEXT NOT NULL,
    primary_signal TEXT NOT NULL,
    opened_at_ms BIGINT NOT NULL,
    first_observed_at_ms BIGINT NOT NULL,
    last_observed_at_ms BIGINT NOT NULL,
    observation_count BIGINT NOT NULL,
    position_age_ms BIGINT NOT NULL,
    current_score INTEGER,
    open_mark_price NUMERIC NOT NULL,
    high_mark_price NUMERIC NOT NULL,
    low_mark_price NUMERIC NOT NULL,
    close_mark_price NUMERIC NOT NULL,
    open_pnl NUMERIC NOT NULL,
    high_pnl NUMERIC NOT NULL,
    low_pnl NUMERIC NOT NULL,
    close_pnl NUMERIC NOT NULL,
    open_pnl_pct NUMERIC NOT NULL,
    mfe_pnl_pct NUMERIC NOT NULL,
    mae_pnl_pct NUMERIC NOT NULL,
    close_pnl_pct NUMERIC NOT NULL,
    mfe_observed_at_ms BIGINT NOT NULL,
    mae_observed_at_ms BIGINT NOT NULL,
    entry_price NUMERIC NOT NULL,
    margin NUMERIC NOT NULL,
    leverage NUMERIC NOT NULL,
    stop_loss NUMERIC,
    take_profit NUMERIC,
    btc_context_opposed BOOLEAN,
    risk_tags_json JSONB NOT NULL,
    feature_snapshot_json JSONB NOT NULL,
    market_snapshot_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, account_id, event_key)
);
CREATE INDEX IF NOT EXISTS position_context_events_lookup_idx
    ON position_context_events
    (tenant_id, account_id, experiment_key, run_id, position_key, bucket_start_ms);

CREATE TABLE IF NOT EXISTS equity_candles (
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    range_key TEXT NOT NULL,
    bucket_start_ms BIGINT NOT NULL,
    bucket_size_ms BIGINT NOT NULL,
    open_equity NUMERIC NOT NULL,
    high_equity NUMERIC NOT NULL,
    low_equity NUMERIC NOT NULL,
    close_equity NUMERIC NOT NULL,
    realized_pnl NUMERIC NOT NULL,
    unrealized_pnl NUMERIC NOT NULL,
    open_positions_count BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (tenant_id, account_id, run_id, range_key, bucket_start_ms)
);
CREATE INDEX IF NOT EXISTS equity_candles_lookup_idx ON equity_candles
    (tenant_id, account_id, version_code, strategy_build_id, run_id, range_key, bucket_start_ms);

CREATE TABLE IF NOT EXISTS account_state_current (
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    account_version BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (tenant_id, account_id, run_id)
);
ALTER TABLE account_state_current DROP CONSTRAINT IF EXISTS account_state_current_pkey;
CREATE UNIQUE INDEX IF NOT EXISTS account_state_current_scope_run_idx
    ON account_state_current (tenant_id, account_id, run_id);
CREATE INDEX IF NOT EXISTS account_state_current_identity_idx
    ON account_state_current
    (tenant_id, account_id, version_code, strategy_build_id, config_hash, updated_at_ms DESC);

CREATE TABLE IF NOT EXISTS account_state_backups (
    id BIGSERIAL PRIMARY KEY,
    tenant_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    version_code TEXT NOT NULL,
    strategy_build_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    account_version BIGINT NOT NULL,
    event_type TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    created_at_ms BIGINT NOT NULL,
    UNIQUE (tenant_id, account_id, account_version)
);
CREATE INDEX IF NOT EXISTS account_state_backups_lookup_idx
    ON account_state_backups (tenant_id, account_id, created_at_ms DESC);
