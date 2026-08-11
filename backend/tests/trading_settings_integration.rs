use std::{collections::BTreeMap, str::FromStr};

use alphapulse_okx_backend::{
    authorization::{
        AuthenticatedUser, AuthorizationContext, QuotaSnapshot, UserPreferences, WorkspaceAccess,
    },
    config::AppConfig,
    control_plane::{ControlPlaneRepository, NewPersonalWorkspace, UserStatus, WorkspaceStatus},
    entitlements::{EntitlementSnapshot, EntitlementStatus},
    http::{middleware::RequestMetadata, trading_settings::router},
    persistence::PersistenceLayer,
    tenancy::{MembershipRole, UserId, WorkspaceContext, WorkspaceId},
    trading_settings::{TradingSettingsChanges, TradingSettingsError, TradingSettingsRepository},
};
use axum::{
    body::{to_bytes, Body},
    extract::Extension,
    http::{Request, StatusCode},
    Router,
};
use tower::ServiceExt;
use uuid::Uuid;

const USER_ID: &str = "11111111-1111-4111-8111-111111111111";
const WORKSPACE_ID: &str = "22222222-2222-4222-8222-222222222222";

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn stores_workspace_defaults_updates_and_audit_events() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let context = provision_owner(&pool).await;
    let repository = TradingSettingsRepository::new(pool.clone());

    let defaults = repository
        .get_or_create(context, 1_721_520_000_000)
        .await
        .unwrap();
    assert_eq!(defaults.initial_balance, 10_000.0);
    assert_eq!(defaults.default_leverage, 10.0);
    assert_eq!(defaults.max_open_positions, 5);

    let updated = repository
        .update(
            context,
            TradingSettingsChanges {
                initial_balance: 25_000.0,
                default_leverage: 12.0,
                max_open_positions: 3,
            },
            1_721_520_100_000,
            Some("settings-request-1"),
        )
        .await
        .unwrap();
    assert_eq!(updated.initial_balance, 25_000.0);
    assert_eq!(updated.default_leverage, 12.0);
    assert_eq!(updated.max_open_positions, 3);
    assert_eq!(updated.updated_by, Some(context.user_id()));

    let audit: (String, String, serde_json::Value) = sqlx::query_as(
        "SELECT action, request_id, metadata_json FROM audit_events \
         WHERE workspace_id = $1 ORDER BY created_at_ms DESC LIMIT 1",
    )
    .bind(context.workspace_id().as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "workspace.trading_settings.update");
    assert_eq!(audit.1, "settings-request-1");
    assert_eq!(audit.2["max_open_positions"], 3);

    sqlx::query(
        "INSERT INTO fills \
         (trade_id, run_id, version_code, strategy_build_id, symbol, side, action, price, \
          quantity, fee, slippage, filled_at_ms, workspace_id) \
         VALUES (1, 'settings-run', 'settings-version', 'settings-build', 'BTC-USDT-SWAP', \
                 'long', 'open', 60000, 0.01, 0.1, 0, $1, $2)",
    )
    .bind(1_721_520_200_000_i64)
    .bind(context.workspace_id().as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        repository
            .find(context.workspace_id())
            .await
            .unwrap()
            .unwrap()
            .initial_balance_locked
    );
    assert!(matches!(
        repository
            .update(
                context,
                TradingSettingsChanges {
                    initial_balance: 30_000.0,
                    default_leverage: 8.0,
                    max_open_positions: 2,
                },
                1_721_520_300_000,
                Some("settings-request-locked"),
            )
            .await,
        Err(TradingSettingsError::InitialBalanceLocked)
    ));
    let leverage_only = repository
        .update(
            context,
            TradingSettingsChanges {
                initial_balance: 25_000.0,
                default_leverage: 8.0,
                max_open_positions: 2,
            },
            1_721_520_400_000,
            Some("settings-request-risk-defaults"),
        )
        .await
        .unwrap();
    assert_eq!(leverage_only.initial_balance, 25_000.0);
    assert_eq!(leverage_only.default_leverage, 8.0);
    assert_eq!(leverage_only.max_open_positions, 2);
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn viewer_cannot_change_trading_settings() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let owner = provision_owner(&pool).await;
    let viewer = WorkspaceContext::new(
        owner.user_id(),
        owner.workspace_id(),
        MembershipRole::Viewer,
    );
    let repository = TradingSettingsRepository::new(pool);

    assert!(matches!(
        repository
            .update(
                viewer,
                TradingSettingsChanges::default(),
                1_721_520_100_000,
                None,
            )
            .await,
        Err(TradingSettingsError::Forbidden)
    ));
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn workspace_context_drives_the_trading_settings_api() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let context = provision_owner(&pool).await;
    let app = api_app(TradingSettingsRepository::new(pool), context);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/trading")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings["initial_balance"], 10_000.0);
    assert_eq!(settings["default_leverage"], 10.0);
    assert_eq!(settings["max_open_positions"], 5);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings/trading")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"initial_balance":15000,"default_leverage":9,"max_open_positions":4}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let invalid = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings/trading")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"initial_balance":15000,"default_leverage":9,"max_open_positions":6}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let body = to_bytes(invalid.into_body(), 16 * 1024).await.unwrap();
    let error: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["error"]["code"], "INVALID_REQUEST");
    assert_eq!(error["error"]["details"]["field"], "max_open_positions");
}

async fn provision_owner(pool: &sqlx::PgPool) -> WorkspaceContext {
    let user_id = UserId::from_str(USER_ID).unwrap();
    let workspace_id = WorkspaceId::from_str(WORKSPACE_ID).unwrap();
    ControlPlaneRepository::new(pool.clone())
        .provision_personal_workspace(NewPersonalWorkspace {
            user_id,
            workspace_id,
            identity_id: Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
            issuer: "https://identity.example.test".to_string(),
            subject: "settings-owner".to_string(),
            email: "settings-owner@example.test".to_string(),
            email_verified: false,
            display_name: "Settings Owner".to_string(),
            locale: "zh".to_string(),
            workspace_name: "Settings Workspace".to_string(),
            now_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();
    WorkspaceContext::new(user_id, workspace_id, MembershipRole::Owner)
}

fn api_app(repository: TradingSettingsRepository, context: WorkspaceContext) -> Router {
    let authorization = AuthorizationContext {
        user: AuthenticatedUser {
            id: context.user_id(),
            display_name: "Settings Owner".to_string(),
            email: "settings-owner@example.test".to_string(),
            status: UserStatus::Active,
            suspended_reason: None,
        },
        workspace: WorkspaceAccess {
            id: context.workspace_id(),
            name: "Settings Workspace".to_string(),
            status: WorkspaceStatus::Active,
            suspended_reason: None,
            membership_role: Some(context.role()),
        },
        preferences: UserPreferences {
            locale: "zh".to_string(),
            theme: "system".to_string(),
            timezone: "Asia/Shanghai".to_string(),
        },
        platform_roles: Vec::new(),
        entitlements: EntitlementSnapshot {
            plan_code: Some("beta".to_string()),
            status: EntitlementStatus::Active,
            ends_at_ms: Some(9_999_999_999_999),
            values: BTreeMap::new(),
        },
        quotas: QuotaSnapshot::default(),
    };
    router(repository)
        .layer(Extension(RequestMetadata {
            request_id: "settings-api-request".to_string(),
            csrf_token: "test-csrf".to_string(),
            session_created_at_ms: 1_721_520_000_000,
        }))
        .layer(Extension(context))
        .layer(Extension(authorization))
}

async fn migrated_pool() -> sqlx::PgPool {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ]);
    PersistenceLayer::connect_required(&config)
        .await
        .unwrap()
        .initialize()
        .await
        .unwrap();
    sqlx::PgPool::connect(&database_url).await.unwrap()
}

async fn reset_control_plane(pool: &sqlx::PgPool) {
    sqlx::query(
        "TRUNCATE fills, closed_trades, audit_events, workspace_trading_settings, usage_events, \
         subscription_overrides, workspace_subscriptions, data_requests, legal_acceptances, \
         invitations, platform_roles, memberships, user_notification_preferences, \
         user_preferences, identities, workspaces, users RESTART IDENTITY CASCADE",
    )
    .execute(pool)
    .await
    .unwrap();
}
