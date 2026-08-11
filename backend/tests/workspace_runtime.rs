use std::{str::FromStr, time::Duration};

use alphapulse_okx_backend::{
    config::AppConfig,
    domain::{Direction, Score, SymbolSnapshot},
    paper::{PaperOrderRequest, PaperSide},
    persistence::PersistenceLayer,
    tenancy::WorkspaceId,
    workspace_runtime::WorkspaceRuntimeRegistry,
};

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn loaded_workspaces_share_market_prices_but_isolate_paper_runtime_and_events() {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REDIS_URL", redis_url.as_str()),
    ]);
    let persistence = PersistenceLayer::connect_required(&config).await.unwrap();
    persistence.initialize().await.unwrap();
    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let left_workspace = WorkspaceId::from_str("dddddddd-dddd-4ddd-8ddd-dddddddddddd").unwrap();
    let right_workspace = WorkspaceId::from_str("eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee").unwrap();
    for (workspace_id, name) in [
        (left_workspace, "Runtime Left"),
        (right_workspace, "Runtime Right"),
    ] {
        sqlx::query(
            "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) VALUES ($1, 'personal', 'active', $2, 0, 0) ON CONFLICT (id) DO UPDATE SET status = 'active', suspended_reason = NULL",
        )
        .bind(workspace_id.as_uuid())
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }

    let registry = WorkspaceRuntimeRegistry::new(persistence.clone());
    let left = registry.get_or_load(left_workspace).await.unwrap();
    let right = registry.get_or_load(right_workspace).await.unwrap();
    registry.set_websocket_connected(true).await;
    registry
        .upsert_symbol(symbol("BTC-USDT-SWAP", 60_000.0, 1_000))
        .await;

    assert_eq!(
        registry.market_snapshot().await.price_for("BTC-USDT-SWAP"),
        Some(60_000.0)
    );
    assert_eq!(left.snapshot().await.symbols[0].price, 60_000.0);
    assert_eq!(right.snapshot().await.symbols[0].price, 60_000.0);
    assert_eq!(left.paper_snapshot().await.available_balance, 10_000.0);
    assert_eq!(right.paper_snapshot().await.available_balance, 10_000.0);
    assert_ne!(
        left.snapshot().await.risk.scope.workspace_id,
        right.snapshot().await.risk.scope.workspace_id
    );

    let mut left_events = left.subscribe();
    let mut right_events = right.subscribe();
    left.open_paper_order(PaperOrderRequest::manual(
        "BTC-USDT-SWAP",
        PaperSide::Long,
        100.0,
        1.0,
    ))
    .await
    .unwrap();

    let left_event = tokio::time::timeout(Duration::from_secs(1), left_events.recv())
        .await
        .expect("left workspace emits its private update")
        .unwrap();
    assert!(matches!(
        left_event,
        alphapulse_okx_backend::state::BackendEvent::PaperUpdated { .. }
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), right_events.recv())
            .await
            .is_err()
    );
    assert_eq!(left.paper_snapshot().await.positions.len(), 1);
    assert!(right.paper_snapshot().await.positions.is_empty());
    assert!(registry.evict_idle_before(i64::MAX).await.is_empty());
    drop(right);
    assert_eq!(
        registry.evict_idle_before(i64::MAX).await,
        vec![right_workspace]
    );
    assert_eq!(registry.loaded_workspace_ids().await, vec![left_workspace]);
    registry.get_or_load(right_workspace).await.unwrap();
    assert!(
        registry
            .set_auto_strategy_scheduled(right_workspace, true)
            .await
    );
    assert!(registry.evict_idle_before(i64::MAX).await.is_empty());
    assert!(
        registry
            .set_auto_strategy_scheduled(right_workspace, false)
            .await
    );
    assert_eq!(
        registry.evict_idle_before(i64::MAX).await,
        vec![right_workspace]
    );

    persistence
        .for_workspace(
            alphapulse_okx_backend::risk_safety::AccountScope::for_workspace(left_workspace),
        )
        .purge_strategy_data(&["v0.1.3", "v0.1.3/session_execution_guard"])
        .await
        .unwrap();
    persistence
        .for_workspace(
            alphapulse_okx_backend::risk_safety::AccountScope::for_workspace(right_workspace),
        )
        .purge_strategy_data(&["v0.1.3", "v0.1.3/session_execution_guard"])
        .await
        .unwrap();
    sqlx::query("DELETE FROM trading_accounts WHERE workspace_id = ANY($1)")
        .bind(vec![left_workspace.as_uuid(), right_workspace.as_uuid()])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM workspaces WHERE id = ANY($1)")
        .bind(vec![left_workspace.as_uuid(), right_workspace.as_uuid()])
        .execute(&pool)
        .await
        .unwrap();
}

fn symbol(inst_id: &str, price: f64, updated_at_ms: i64) -> SymbolSnapshot {
    SymbolSnapshot {
        inst_id: inst_id.to_string(),
        price,
        change_5m_pct: 0.0,
        change_15m_pct: 0.0,
        change_1h_pct: 0.0,
        amplitude_24h_pct: 0.0,
        trend_score: Score {
            value: 70,
            direction: Direction::Long,
            reasons: vec!["runtime test".to_string()],
        },
        range_score: Score {
            value: 65,
            direction: Direction::Long,
            reasons: vec!["runtime test".to_string()],
        },
        pool_tags: Vec::new(),
        trigger_reason: String::new(),
        funding_rate: None,
        scalping_metrics: Default::default(),
        fvgs: Vec::new(),
        levels: Vec::new(),
        pattern_signals: Vec::new(),
        updated_at_ms,
    }
}
