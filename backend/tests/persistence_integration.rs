use std::collections::BTreeMap;

use alphapulse_okx_backend::{
    auto_strategy::{evaluate_auto_strategy_observed_at, AutoStrategyConfig},
    config::AppConfig,
    domain::{Direction, Score, SymbolSnapshot},
    observability::{PositionContextEvent, PositionContextEventKind, StrategyCandidateEvent},
    paper::{PaperOrderRequest, PaperSide, PaperState},
    persistence::{PersistedOrderIntent, PersistedTransition, PersistenceLayer},
    risk_safety::AccountScope,
    server,
    state::RadarState,
    strategy_identity::{StrategyIdentity, StrategyRunMode, INITIAL_RUN_ID},
    tenancy::WorkspaceId,
};
use redis::AsyncCommands;
use sqlx::Acquire;
use std::str::FromStr;

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn initialize_records_sqlx_migration_history() {
    let config = test_config(true);
    let database_url = config.database_url.clone().unwrap();
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();

    persistence.initialize().await.unwrap();

    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let applied_migrations: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = TRUE")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(applied_migrations >= 8);
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn baseline_and_shadow_keep_independent_restart_checkpoints() {
    let config = test_config(false);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.3/session_execution_guard"])
        .await
        .unwrap();

    let baseline = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    let shadow_config = AutoStrategyConfig {
        take_profit_margin_pct: 0.80,
        ..AutoStrategyConfig::default()
    };
    let shadow_identity = StrategyIdentity::research_variant_from_config(
        "v0.1.3",
        "session_execution_guard",
        "session-guard-integration-build",
        &shadow_config,
    );
    let shadow_run_id = "v0.1.3-session-guard-integration-1";
    let mut shadow = PaperState::fresh_isolated(
        shadow_identity.clone(),
        shadow_run_id,
        StrategyRunMode::ShadowPaper,
    )
    .unwrap();
    shadow
        .open(
            PaperOrderRequest::manual("ETH-USDT-SWAP", PaperSide::Long, 100.0, 1.0),
            1_000.0,
            10_000.0,
            10,
        )
        .unwrap();

    persistence
        .persist_checkpoint(
            &baseline,
            &baseline.snapshot(&BTreeMap::<String, f64>::new()),
            10,
        )
        .await
        .unwrap();
    persistence
        .persist_strategy_run_registration(
            &shadow,
            &shadow.snapshot(&BTreeMap::from([("ETH-USDT-SWAP".to_string(), 1_000.0)])),
            &shadow_config,
            11,
        )
        .await
        .unwrap();

    let restored_baseline = persistence
        .load_paper_state_for_run(&StrategyIdentity::restored_v3(), baseline.run_id())
        .await
        .unwrap()
        .expect("baseline checkpoint");
    let restored_shadow = persistence
        .load_paper_state_for_run(&shadow_identity, shadow_run_id)
        .await
        .unwrap()
        .expect("shadow checkpoint");
    assert_eq!(restored_baseline.run_mode(), StrategyRunMode::ActivePaper);
    assert!(restored_baseline.open_position_inst_ids().is_empty());
    assert_eq!(restored_shadow.run_mode(), StrategyRunMode::ShadowPaper);
    assert_eq!(
        restored_shadow.open_position_inst_ids(),
        vec!["ETH-USDT-SWAP"]
    );
    let restored_runs = persistence.load_shadow_strategy_runs().await.unwrap();
    assert_eq!(restored_runs.len(), 1);
    assert_eq!(restored_runs[0].state.run_id(), shadow_run_id);
    assert_eq!(restored_runs[0].config, shadow_config);

    let restarted = server::initialize_state(&config).await.unwrap();
    let restarted_runs = restarted.strategy_run_snapshots().await;
    assert_eq!(restarted_runs.len(), 2);
    assert_eq!(restarted_runs[0].experiment_key, "v0.1.3/baseline");
    assert!(restarted_runs[0].positions.is_empty());
    assert_eq!(
        restarted_runs[1].experiment_key,
        "v0.1.3/session_execution_guard"
    );
    assert_eq!(restarted_runs[1].run_id, shadow_run_id);
    assert_eq!(restarted_runs[1].positions.len(), 1);

    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    let current_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM account_state_current \
         WHERE tenant_id = $1 AND account_id = $2 AND run_id = ANY($3)",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .bind(vec![
        persistence.database_run_id(baseline.run_id()),
        persistence.database_run_id(shadow_run_id),
    ])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(current_count, 2);

    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.3/session_execution_guard"])
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn workspace_scopes_keep_the_same_logical_strategy_run_isolated() {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REDIS_URL", redis_url.as_str()),
    ]);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let left_workspace = WorkspaceId::from_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap();
    let right_workspace = WorkspaceId::from_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap();
    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    for (workspace_id, name) in [(left_workspace, "RLS Left"), (right_workspace, "RLS Right")] {
        sqlx::query(
            "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) \
             VALUES ($1, 'personal', 'active', $2, 0, 0) \
             ON CONFLICT (id) DO UPDATE SET status = 'active', suspended_reason = NULL",
        )
        .bind(workspace_id.as_uuid())
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }
    let left = persistence.for_workspace(AccountScope::for_workspace(left_workspace));
    let right = persistence.for_workspace(AccountScope::for_workspace(right_workspace));
    left.purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    right
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let paper = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    let snapshot = paper.snapshot(&BTreeMap::<String, f64>::new());

    left.persist_checkpoint(&paper, &snapshot, 1).await.unwrap();
    right
        .persist_checkpoint(&paper, &snapshot, 1)
        .await
        .unwrap();

    assert!(left
        .load_paper_state_for_run(&StrategyIdentity::restored_v3(), INITIAL_RUN_ID)
        .await
        .unwrap()
        .is_some());
    assert!(right
        .load_paper_state_for_run(&StrategyIdentity::restored_v3(), INITIAL_RUN_ID)
        .await
        .unwrap()
        .is_some());

    // The compose test role is a PostgreSQL superuser, which intentionally
    // bypasses RLS. Reassign one real private table to a non-superuser owner
    // and assume that role to prove `FORCE ROW LEVEL SECURITY` also constrains
    // the application table owner.
    sqlx::raw_sql(
        "DO $$ BEGIN \
         IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'alphapulse_rls_test_owner') THEN \
           CREATE ROLE alphapulse_rls_test_owner NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT; \
         END IF; \
         END $$; \
         ALTER TABLE account_state_current OWNER TO alphapulse_rls_test_owner",
    )
    .execute(&pool)
    .await
    .unwrap();
    let hidden_count = visible_account_state_count(&pool, None).await;
    assert_eq!(hidden_count, 0);

    let left_count = visible_account_state_count(&pool, Some(left_workspace)).await;
    let right_count = visible_account_state_count(&pool, Some(right_workspace)).await;
    assert_eq!(left_count, 1);
    assert_eq!(right_count, 1);
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn transition_locks_account_advances_version_and_writes_ledger() {
    let config = test_config(true);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    let scope = persistence.account_scope();
    let version_before = sqlx::query_scalar::<_, i64>(
        "SELECT account_version FROM trading_accounts WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(scope.storage_tenant_id())
    .bind(scope.storage_account_id())
    .fetch_optional(&pool)
    .await
    .unwrap()
    .unwrap_or(0);

    let mut candidate = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    let order = automatic(
        "LEDGER-USDT-SWAP",
        PaperSide::Long,
        98.5,
        102.0,
        "trend_long",
    );
    let trade = candidate.open(order.clone(), 100.0, 10_000.0, 10).unwrap();
    let snapshot = candidate.snapshot(&BTreeMap::from([("LEDGER-USDT-SWAP".to_string(), 100.0)]));
    persistence
        .persist_transition(&PersistedTransition {
            event_type: "paper_open".to_string(),
            intent: Some(PersistedOrderIntent::accepted_open(
                &candidate, &order, &trade, 90,
            )),
            candidate_events: Vec::new(),
            position_context_events: Vec::new(),
            state: candidate,
            snapshot,
            committed_at_ms: 10,
        })
        .await
        .unwrap();

    let version_after: i64 = sqlx::query_scalar(
        "SELECT account_version FROM trading_accounts WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(scope.storage_tenant_id())
    .bind(scope.storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(version_after, version_before + 1);
    let ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ledger_entries WHERE tenant_id = $1 AND account_id = $2 AND run_id = $3",
    )
    .bind(scope.storage_tenant_id())
    .bind(scope.storage_account_id())
    .bind(persistence.database_run_id(INITIAL_RUN_ID))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ledger_count, 1);
    let logged_version: i64 = sqlx::query_scalar(
        "SELECT account_version FROM domain_event_log WHERE tenant_id = $1 AND account_id = $2 ORDER BY id DESC LIMIT 1",
    )
    .bind(scope.storage_tenant_id())
    .bind(scope.storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(logged_version, version_after);
    let backup: (i64, String) = sqlx::query_as(
        "SELECT account_version, event_type FROM account_state_backups \
         WHERE tenant_id = $1 AND account_id = $2 ORDER BY id DESC LIMIT 1",
    )
    .bind(scope.storage_tenant_id())
    .bind(scope.storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(backup, (version_after, "paper_open".to_string()));
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn scan_updates_one_current_state_and_equity_buckets_without_audit_noise() {
    let config = test_config(true);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    let paper = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    let snapshot = paper.snapshot(&BTreeMap::<String, f64>::new());

    for committed_at_ms in [60_000, 120_000, 180_000] {
        persistence
            .persist_transition(&PersistedTransition {
                event_type: "scan_checkpoint".to_string(),
                intent: None,
                candidate_events: Vec::new(),
                position_context_events: Vec::new(),
                state: paper.clone(),
                snapshot: snapshot.clone(),
                committed_at_ms,
            })
            .await
            .unwrap();
    }

    let current_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM account_state_current WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(current_count, 1);
    let candle_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM equity_candles WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(candle_count, 5);
    let event_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM domain_event_log WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(event_count, 0);
    let backup_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM account_state_backups WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(backup_count, 0);
    let legacy_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM equity_snapshots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(legacy_count, 0);
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn observability_events_are_bucketed_and_keyed_by_experiment_run() {
    let config = test_config(true);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    let identity = StrategyIdentity::restored_v3();
    let mut observed_symbol = symbol("OBS-USDT-SWAP", 100.0);
    observed_symbol.trend_score = Score {
        value: 92,
        direction: Direction::Long,
        reasons: vec!["integration signal".to_string()],
    };
    let mut paper = PaperState::fresh_restored_v3(identity.clone());
    let empty_snapshot = paper.snapshot(&BTreeMap::<String, f64>::new());
    let candidate = evaluate_auto_strategy_observed_at(
        &observed_symbol,
        &empty_snapshot,
        AutoStrategyConfig::default(),
        600_000,
    )
    .candidate
    .unwrap();
    let candidate_event = StrategyCandidateEvent::new(
        &identity,
        paper.run_id(),
        &observed_symbol,
        &empty_snapshot,
        None,
        candidate,
        600_000,
    );
    paper
        .open(
            automatic("OBS-USDT-SWAP", PaperSide::Long, 98.5, 102.0, "trend_long"),
            100.0,
            10_000.0,
            590_000,
        )
        .unwrap();
    let prices = BTreeMap::from([("OBS-USDT-SWAP".to_string(), 101.0)]);
    let snapshot = paper.snapshot(&prices);
    let position_event = PositionContextEvent::new(
        &identity,
        paper.run_id(),
        &snapshot.positions[0],
        &observed_symbol,
        &snapshot,
        None,
        PositionContextEventKind::Checkpoint,
        600_000,
    );

    for committed_at_ms in [600_000, 601_000] {
        persistence
            .persist_transition(&PersistedTransition {
                event_type: "scan_checkpoint".to_string(),
                intent: None,
                candidate_events: vec![candidate_event.clone()],
                position_context_events: vec![position_event.clone()],
                state: paper.clone(),
                snapshot: snapshot.clone(),
                committed_at_ms,
            })
            .await
            .unwrap();
    }

    let database_run_id = persistence.database_run_id(INITIAL_RUN_ID);
    let candidate_row: (i64, String, String, String) = sqlx::query_as(
        "SELECT observation_count, disposition, experiment_key, run_id \
         FROM strategy_candidate_events WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(candidate_row.0, 2);
    assert_eq!(candidate_row.1, "selected");
    assert_eq!(candidate_row.2, "v0.1.3/baseline");
    assert_eq!(candidate_row.3, database_run_id);

    let position_row: (i64, String, String) = sqlx::query_as(
        "SELECT observation_count, event_kind, experiment_key \
         FROM position_context_events WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(position_row.0, 2);
    assert_eq!(position_row.1, "checkpoint");
    assert_eq!(position_row.2, "v0.1.3/baseline");
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn critical_recovery_points_keep_only_the_latest_one_hundred_backups() {
    let config = test_config(true);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    let paper = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    let snapshot = paper.snapshot(&BTreeMap::<String, f64>::new());

    for committed_at_ms in 1..=105 {
        persistence
            .persist_checkpoint(&paper, &snapshot, committed_at_ms)
            .await
            .unwrap();
    }

    let backup_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM account_state_backups WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(backup_count, 100);
    let current_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM account_state_current WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(current_count, 1);
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn restart_restores_balance_positions_protection_history_and_ids() {
    let config = test_config(true);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();

    let identity = StrategyIdentity::restored_v3();
    let mut original = PaperState::fresh_restored_v3(identity.clone());
    original
        .open(
            automatic(
                "BTC-USDT-SWAP",
                PaperSide::Long,
                49_250.0,
                51_000.0,
                "trend_long",
            ),
            50_000.0,
            10_000.0,
            1,
        )
        .unwrap();
    original
        .close_with_meta("BTC-USDT-SWAP", 51_000.0, 2, "auto", "take profit")
        .unwrap();
    original
        .open(
            automatic(
                "ETH-USDT-SWAP",
                PaperSide::Long,
                985.0,
                1_020.0,
                "pattern_long",
            ),
            1_000.0,
            10_000.0,
            3,
        )
        .unwrap();
    let prices = BTreeMap::from([
        (
            "BTC-USDT-SWAP".to_string(),
            symbol("BTC-USDT-SWAP", 51_000.0),
        ),
        (
            "ETH-USDT-SWAP".to_string(),
            symbol("ETH-USDT-SWAP", 1_000.0),
        ),
    ]);
    let original_snapshot = original.snapshot(&prices);
    persistence
        .persist_checkpoint(&original, &original_snapshot, 100)
        .await
        .unwrap();
    persistence
        .persist_recovery_point(&original, "service_start", 101)
        .await
        .unwrap();
    persistence.clear_cache().await.unwrap();

    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    let recovery_event: String = sqlx::query_scalar(
        "SELECT event_type FROM account_state_backups WHERE tenant_id = $1 AND account_id = $2 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recovery_event, "service_start");
    let candle_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM equity_candles WHERE tenant_id = $1 AND account_id = $2",
    )
    .bind(persistence.account_scope().storage_tenant_id())
    .bind(persistence.account_scope().storage_account_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(candle_count, 5);

    let equity_curves = persistence
        .load_equity_curves(&identity, original.run_id())
        .await
        .unwrap();
    assert_eq!(equity_curves["1d"].len(), 1);
    assert_persisted_decimal_eq(
        equity_curves["1d"][0].close_equity,
        original_snapshot.equity,
    );
    assert_persisted_decimal_eq(
        equity_curves["1d"][0].unrealized_pnl,
        original_snapshot.unrealized_pnl,
    );

    let restored = persistence
        .load_paper_state(&identity)
        .await
        .unwrap()
        .expect("persisted state");
    let restored_snapshot = restored.snapshot(&prices);

    assert_eq!(
        restored_snapshot.realized_pnl,
        original_snapshot.realized_pnl
    );
    assert_eq!(restored_snapshot.total_fees, original_snapshot.total_fees);
    assert_eq!(restored.next_trade_id(), original.next_trade_id());
    assert_eq!(restored_snapshot.positions[0].stop_loss, Some(985.0));
    assert_eq!(restored_snapshot.positions[0].take_profit, Some(1_020.0));
    assert_eq!(
        restored_snapshot.position_history.len(),
        original_snapshot.position_history.len()
    );
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn default_account_migrates_legacy_equity_snapshots_after_scoping_upgrade() {
    let config = test_config(false);
    let database_url = config.database_url.clone().unwrap();
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();

    let identity = StrategyIdentity::restored_v3();
    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let bucket_start_ms = chrono::Utc::now()
        .timestamp_millis()
        .div_euclid(10 * 60_000)
        * 10
        * 60_000;
    let legacy_open_ms = bucket_start_ms + 100;
    let legacy_close_ms = bucket_start_ms + 200;
    let current_state_ms = bucket_start_ms + 300;
    let mut transaction = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.workspace_id', $1, true)")
        .bind(persistence.account_scope().workspace_id().to_string())
        .execute(&mut *transaction)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO equity_snapshots \
         (run_id, version_code, strategy_build_id, timestamp_ms, equity, realized_pnl, \
          unrealized_pnl, drawdown, open_positions_count) \
         VALUES ($1, $2, $3, $4, 9990, 0, -10, 10, 1), \
                ($1, $2, $3, $5, 9991, 0, -9, 9, 1)",
    )
    .bind(INITIAL_RUN_ID)
    .bind(&identity.version_code)
    .bind(&identity.strategy_build_id)
    .bind(legacy_open_ms)
    .bind(legacy_close_ms)
    .execute(&mut *transaction)
    .await
    .unwrap();
    transaction.commit().await.unwrap();

    let paper = PaperState::fresh_restored_v3(identity.clone());
    let scoped_snapshot = paper.snapshot(&BTreeMap::<String, f64>::new());
    persistence
        .persist_checkpoint(&paper, &scoped_snapshot, current_state_ms)
        .await
        .unwrap();

    let curves = persistence
        .load_equity_curves(&identity, paper.run_id())
        .await
        .unwrap();
    assert_eq!(curves["1d"].len(), 1);
    assert_persisted_decimal_eq(curves["1d"][0].open_equity, 9_990.0);
    assert_persisted_decimal_eq(curves["1d"][0].close_equity, scoped_snapshot.equity);

    let isolated = PersistenceLayer::connect_required(&config)
        .await
        .unwrap()
        .for_workspace(AccountScope::for_workspace(
            WorkspaceId::from_str("cccccccc-cccc-4ccc-8ccc-cccccccccccc").unwrap(),
        ));
    let isolated_curves = isolated
        .load_equity_curves(&identity, paper.run_id())
        .await
        .unwrap();
    assert!(isolated_curves.is_empty());
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn failed_fill_rolls_back_intent_position_and_checkpoint() {
    let config = test_config(true);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let pool = sqlx::PgPool::connect(config.database_url.as_deref().unwrap())
        .await
        .unwrap();
    sqlx::query(
        "CREATE OR REPLACE FUNCTION fail_test_fill() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'forced fill failure'; END; $$ LANGUAGE plpgsql",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER fail_test_fill BEFORE INSERT ON fills FOR EACH ROW EXECUTE FUNCTION fail_test_fill()")
        .execute(&pool)
        .await
        .unwrap();

    let mut candidate = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    let order = automatic(
        "ROLLBACK-USDT-SWAP",
        PaperSide::Long,
        98.5,
        102.0,
        "trend_long",
    );
    let trade = candidate.open(order.clone(), 100.0, 10_000.0, 10).unwrap();
    let snapshot = candidate.snapshot(&BTreeMap::from([("ROLLBACK-USDT-SWAP".to_string(), 100.0)]));
    let transition = PersistedTransition {
        event_type: "paper_open".to_string(),
        intent: Some(PersistedOrderIntent::accepted_open(
            &candidate, &order, &trade, 90,
        )),
        candidate_events: Vec::new(),
        position_context_events: Vec::new(),
        state: candidate,
        snapshot,
        committed_at_ms: 10,
    };
    assert!(persistence.persist_transition(&transition).await.is_err());

    sqlx::query("DROP TRIGGER fail_test_fill ON fills")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION fail_test_fill()")
        .execute(&pool)
        .await
        .unwrap();
    for table in [
        "order_intents",
        "fills",
        "positions",
        "account_state_current",
        "account_state_backups",
        "equity_candles",
    ] {
        let count: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0, "{table} was not rolled back");
    }
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn clearing_redis_can_be_rebuilt_from_committed_dashboard() {
    let config = test_config(true);
    let redis_url = config.redis_url.clone().unwrap();
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    let paper = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    persistence
        .persist_checkpoint(&paper, &paper.snapshot(&BTreeMap::<String, f64>::new()), 20)
        .await
        .unwrap();
    let state = RadarState::with_persistence(persistence.clone(), paper);
    let dashboard = state.snapshot().await;
    persistence.clear_cache().await.unwrap();
    persistence.rebuild_cache(&dashboard).await.unwrap();

    let client = redis::Client::open(redis_url).unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let payload: String = connection
        .get(persistence.account_scope().redis_key("dashboard:snapshot"))
        .await
        .unwrap();
    let cached: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(cached["paper"]["initial_balance"], 10_000.0);
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn redis_failure_does_not_undo_postgres_transition() {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REDIS_URL", "redis://127.0.0.1:1/"),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ]);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await
        .unwrap();
    let paper = PaperState::fresh_restored_v3(StrategyIdentity::restored_v3());
    persistence
        .persist_checkpoint(&paper, &paper.snapshot(&BTreeMap::<String, f64>::new()), 30)
        .await
        .unwrap();
    let state = RadarState::with_persistence(persistence.clone(), paper);
    assert!(persistence
        .rebuild_cache(&state.snapshot().await)
        .await
        .is_err());
    assert!(persistence
        .load_paper_state(&StrategyIdentity::restored_v3())
        .await
        .unwrap()
        .is_some());
}

#[tokio::test]
#[ignore = "requires a deliberately unavailable PostgreSQL endpoint"]
async fn server_initialization_fails_before_scanner_when_postgres_is_down() {
    let config = AppConfig::from_env_pairs([
        (
            "ALPHAPULSE_DATABASE_URL",
            "postgres://alphapulse:alphapulse@127.0.0.1:1/alphapulse",
        ),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ]);
    assert!(server::initialize_state(&config).await.is_err());
}

fn test_config(with_redis: bool) -> AppConfig {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let mut pairs = vec![
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ];
    if with_redis {
        pairs.push(("ALPHAPULSE_REDIS_URL", redis_url.as_str()));
    }
    AppConfig::from_env_pairs(pairs)
}

async fn visible_account_state_count(
    pool: &sqlx::PgPool,
    workspace_id: Option<WorkspaceId>,
) -> i64 {
    let mut connection = pool.acquire().await.unwrap();
    sqlx::raw_sql("SET ROLE alphapulse_rls_test_owner")
        .execute(&mut *connection)
        .await
        .unwrap();
    let mut transaction = connection.begin().await.unwrap();
    if let Some(workspace_id) = workspace_id {
        sqlx::query("SELECT set_config('app.workspace_id', $1, true)")
            .bind(workspace_id.to_string())
            .execute(&mut *transaction)
            .await
            .unwrap();
    }
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM account_state_current")
        .fetch_one(&mut *transaction)
        .await
        .unwrap();
    transaction.commit().await.unwrap();
    sqlx::raw_sql("RESET ROLE")
        .execute(&mut *connection)
        .await
        .unwrap();
    count
}

fn automatic(
    inst_id: &str,
    side: PaperSide,
    stop_loss: f64,
    take_profit: f64,
    primary_signal: &str,
) -> PaperOrderRequest {
    PaperOrderRequest::automatic(
        inst_id,
        side,
        300.0,
        20.0,
        stop_loss,
        take_profit,
        None,
        primary_signal,
        "persistence integration fixture",
        vec!["persistence".to_string()],
    )
}

fn symbol(inst_id: &str, price: f64) -> SymbolSnapshot {
    SymbolSnapshot {
        inst_id: inst_id.to_string(),
        price,
        change_5m_pct: 0.0,
        change_15m_pct: 0.0,
        change_1h_pct: 0.0,
        amplitude_24h_pct: 0.0,
        trend_score: Score {
            value: 0,
            direction: Direction::Neutral,
            reasons: Vec::new(),
        },
        range_score: Score {
            value: 0,
            direction: Direction::Neutral,
            reasons: Vec::new(),
        },
        pool_tags: vec!["integration".to_string()],
        trigger_reason: String::new(),
        funding_rate: None,
        scalping_metrics: Default::default(),
        fvgs: Vec::new(),
        levels: Vec::new(),
        pattern_signals: Vec::new(),
        updated_at_ms: 1,
    }
}

fn assert_persisted_decimal_eq(actual: f64, expected: f64) {
    // Persistence normalizes f64 values to eight decimal places before binding NUMERIC columns.
    assert!(
        (actual - expected).abs() <= 1e-8,
        "persisted value {actual} differs from expected {expected}"
    );
}
