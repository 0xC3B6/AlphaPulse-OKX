use serde_json::Value;
use sqlx::{types::Json, Connection, PgConnection};

const BASELINE: &str = include_str!("../migrations/202607210001_baseline.sql");
const CONTROL_PLANE: &str = include_str!("../migrations/202607210002_control_plane.sql");
const WORKSPACE_EXPAND: &str =
    include_str!("../migrations/202607210003_workspace_scope_expand.sql");
const LEGACY_WORKSPACE_ID: &str = "00000000-0000-4000-8000-000000000002";

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn backfills_one_legacy_scope_without_changing_business_values() -> anyhow::Result<()> {
    let mut connection = isolated_schema("workspace_backfill_single").await?;
    seed_complete_legacy_account(&mut connection).await?;
    let before = business_snapshot(&mut connection).await?;

    let mut transaction = connection.begin().await?;
    sqlx::raw_sql(WORKSPACE_EXPAND)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;

    assert_eq!(business_snapshot(&mut connection).await?, before);
    let legacy_records: (i64, i64, i64) = sqlx::query_as(
        "SELECT \
           (SELECT COUNT(*) FROM users WHERE status = 'pending_claim'), \
           (SELECT COUNT(*) FROM workspaces WHERE id = $1::UUID AND kind = 'personal'), \
           (SELECT COUNT(*) FROM memberships WHERE workspace_id = $1::UUID AND role = 'owner')",
    )
    .bind(LEGACY_WORKSPACE_ID)
    .fetch_one(&mut connection)
    .await?;
    assert_eq!(legacy_records, (1, 1, 1));

    let ownership_rows = sqlx::query_as::<_, (String, i64, i64)>(
        "SELECT table_name, owned_rows, total_rows FROM ( \
           SELECT 'trading_accounts' table_name, COUNT(*) FILTER (WHERE workspace_id = $1::UUID) owned_rows, COUNT(*) total_rows FROM trading_accounts \
           UNION ALL SELECT 'strategy_runs', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM strategy_runs \
           UNION ALL SELECT 'order_intents', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM order_intents \
           UNION ALL SELECT 'fills', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM fills \
           UNION ALL SELECT 'positions', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM positions \
           UNION ALL SELECT 'closed_trades', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM closed_trades \
           UNION ALL SELECT 'equity_snapshots', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM equity_snapshots \
           UNION ALL SELECT 'ledger_entries', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM ledger_entries \
           UNION ALL SELECT 'event_log', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM event_log \
           UNION ALL SELECT 'app_state_snapshots', COUNT(*) FILTER (WHERE workspace_id = $1::UUID), COUNT(*) FROM app_state_snapshots \
         ) ownership ORDER BY table_name",
    )
    .bind(LEGACY_WORKSPACE_ID)
    .fetch_all(&mut connection)
    .await?;
    assert!(ownership_rows
        .iter()
        .all(|(_, owned_rows, total_rows)| *total_rows > 0 && owned_rows == total_rows));
    Ok(())
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn leaves_control_plane_empty_when_there_is_no_legacy_private_data() -> anyhow::Result<()> {
    let mut connection = isolated_schema("workspace_backfill_empty").await?;
    let mut transaction = connection.begin().await?;
    sqlx::raw_sql(WORKSPACE_EXPAND)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;

    let legacy_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM users WHERE id = '00000000-0000-4000-8000-000000000001'::UUID",
    )
    .fetch_one(&mut connection)
    .await?;
    assert_eq!(legacy_count, 0);
    Ok(())
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn refuses_to_guess_when_multiple_legacy_scopes_exist() -> anyhow::Result<()> {
    let mut connection = isolated_schema("workspace_backfill_ambiguous").await?;
    sqlx::query(
        "INSERT INTO trading_accounts \
         (tenant_id, account_id, account_version, created_at_ms, updated_at_ms) \
         VALUES ('tenant-a', 'paper', 0, 1, 1), ('tenant-b', 'paper', 0, 1, 1)",
    )
    .execute(&mut connection)
    .await?;

    let mut transaction = connection.begin().await?;
    let error = sqlx::raw_sql(WORKSPACE_EXPAND)
        .execute(&mut *transaction)
        .await
        .unwrap_err();
    transaction.rollback().await?;
    assert!(error.to_string().contains("ambiguous legacy ownership"));

    let legacy_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM users WHERE id = '00000000-0000-4000-8000-000000000001'::UUID",
    )
    .fetch_one(&mut connection)
    .await?;
    assert_eq!(legacy_count, 0);
    Ok(())
}

async fn isolated_schema(name: &str) -> anyhow::Result<PgConnection> {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL")?;
    let mut connection = PgConnection::connect(&database_url).await?;
    let setup = format!(
        "DROP SCHEMA IF EXISTS {name} CASCADE; CREATE SCHEMA {name}; SET search_path TO {name}"
    );
    sqlx::raw_sql(&setup).execute(&mut connection).await?;
    sqlx::raw_sql(BASELINE).execute(&mut connection).await?;
    sqlx::raw_sql(CONTROL_PLANE)
        .execute(&mut connection)
        .await?;
    Ok(connection)
}

async fn seed_complete_legacy_account(connection: &mut PgConnection) -> anyhow::Result<()> {
    sqlx::raw_sql(
        "INSERT INTO trading_accounts VALUES ('default', 'paper', 7, 10, 20); \
         INSERT INTO strategy_versions VALUES \
           ('v-test', 'build-test', 'Test', 'Test strategy', 'active', '{}'::JSONB, 'hash-test', 10, 20); \
         INSERT INTO strategy_runs VALUES \
           ('default:paper:run-1', 'v-test', 'build-test', 'hash-test', 'paper', 10000, 10125, 100, 25, 5, 0.02, 'active', 10, NULL, 'maker-taker', 'none', '{}'::JSONB); \
         INSERT INTO order_intents \
           (client_intent_id, run_id, version_code, strategy_build_id, config_hash, symbol, side, action, score, primary_signal, reason, tags_json, status, created_at_ms) \
         VALUES ('intent-1', 'default:paper:run-1', 'v-test', 'build-test', 'hash-test', 'BTC-USDT-SWAP', 'long', 'open', 90, 'trend', 'test', '[]'::JSONB, 'accepted', 11); \
         INSERT INTO fills \
           (trade_id, order_intent_id, run_id, version_code, strategy_build_id, symbol, side, action, price, quantity, fee, slippage, filled_at_ms) \
         VALUES (1, 1, 'default:paper:run-1', 'v-test', 'build-test', 'BTC-USDT-SWAP', 'long', 'open', 50000, 0.01, 1.25, 0.5, 12); \
         INSERT INTO positions \
           (position_key, run_id, version_code, strategy_build_id, symbol, side, entry_price, mark_price, margin, leverage, quantity, unrealized_pnl, stop_loss, take_profit, primary_signal, reason, tags_json, status, opened_at_ms) \
         VALUES ('default:paper:position-1', 'default:paper:run-1', 'v-test', 'build-test', 'BTC-USDT-SWAP', 'long', 50000, 51000, 25, 20, 0.01, 10, 49000, 53000, 'trend', 'test', '[]'::JSONB, 'open', 12); \
         INSERT INTO closed_trades \
           (closed_position_id, run_id, version_code, strategy_build_id, symbol, side, entry_price, exit_price, margin, leverage, quantity, gross_pnl, fee, net_pnl, primary_signal, tags_json, exit_reason, hold_seconds, opened_at_ms, closed_at_ms) \
         VALUES (2, 'default:paper:run-1', 'v-test', 'build-test', 'ETH-USDT-SWAP', 'short', 3000, 2900, 20, 10, 0.1, 10, 0.8, 9.2, 'trend', '[]'::JSONB, 'take_profit', 60, 10, 70); \
         INSERT INTO equity_snapshots \
           (run_id, version_code, strategy_build_id, timestamp_ms, equity, realized_pnl, unrealized_pnl, drawdown, open_positions_count) \
         VALUES ('default:paper:run-1', 'v-test', 'build-test', 70, 10125, 100, 25, 0.02, 1); \
         INSERT INTO ledger_entries \
           (tenant_id, account_id, run_id, version_code, strategy_build_id, trade_id, entry_type, amount, created_at_ms) \
         VALUES ('default', 'paper', 'default:paper:run-1', 'v-test', 'build-test', 1, 'fee', -1.25, 12); \
         INSERT INTO event_log \
           (tenant_id, account_id, account_version, event_type, run_id, version_code, strategy_build_id, aggregate_type, aggregate_id, payload_json, created_at_ms) \
         VALUES ('default', 'paper', 7, 'paper_open', 'default:paper:run-1', 'v-test', 'build-test', 'paper_account', 'paper', '{\"balance\":10125}'::JSONB, 12); \
         INSERT INTO app_state_snapshots \
           (tenant_id, account_id, snapshot_key, run_id, version_code, strategy_build_id, config_hash, payload_json, created_at_ms) \
         VALUES ('default', 'paper', 'paper_state', 'default:paper:run-1', 'v-test', 'build-test', 'hash-test', '{\"balance\":10125,\"positions\":1}'::JSONB, 70);",
    )
    .execute(connection)
    .await?;
    Ok(())
}

async fn business_snapshot(connection: &mut PgConnection) -> anyhow::Result<Value> {
    let Json(snapshot) = sqlx::query_scalar::<_, Json<Value>>(
        "SELECT jsonb_build_object( \
           'account_version', (SELECT account_version FROM trading_accounts LIMIT 1), \
           'current_equity', (SELECT current_equity FROM strategy_runs LIMIT 1), \
           'fill', (SELECT jsonb_build_array(price, quantity, fee) FROM fills LIMIT 1), \
           'position', (SELECT jsonb_build_array(entry_price, mark_price, unrealized_pnl, stop_loss, take_profit) FROM positions LIMIT 1), \
           'closed', (SELECT jsonb_build_array(gross_pnl, fee, net_pnl, exit_reason) FROM closed_trades LIMIT 1), \
           'equity', (SELECT jsonb_build_array(equity, realized_pnl, unrealized_pnl) FROM equity_snapshots LIMIT 1), \
           'ledger', (SELECT jsonb_build_array(entry_type, amount) FROM ledger_entries LIMIT 1), \
           'event', (SELECT payload_json FROM event_log LIMIT 1), \
           'snapshot', (SELECT payload_json FROM app_state_snapshots LIMIT 1) \
         )",
    )
    .fetch_one(connection)
    .await?;
    Ok(snapshot)
}
