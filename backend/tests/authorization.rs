use std::{collections::BTreeMap, sync::Arc};

use alphapulse_okx_backend::{
    authorization::{
        AuthenticatedUser, AuthorizationContext, AuthorizationFailure, Capability, QuotaSnapshot,
        QuotaUsage, UserPreferences, WorkspaceAccess,
    },
    config::AppConfig,
    control_plane::{
        ControlPlaneRepository, NewPersonalWorkspace, PlatformRole, UserStatus, WorkspaceStatus,
    },
    entitlements::{
        EntitlementRepository, EntitlementSnapshot, EntitlementStatus, EntitlementValue,
        ManualSubscriptionGrant,
    },
    http::{
        bootstrap,
        errors::{ApiError, ApiErrorCode},
        middleware::{authenticate_request, RequestAuthServices},
    },
    persistence::PersistenceLayer,
    session::{SessionPolicy, SessionStore},
    tenancy::{MembershipRole, UserId, WorkspaceId},
};
use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    middleware::from_fn_with_state,
    response::IntoResponse,
    routing::post,
    Router,
};
use chrono::Utc;
use tower::ServiceExt;
use uuid::Uuid;

#[test]
fn owner_receives_workspace_capabilities_when_beta_is_active() {
    let context = context(
        Some(MembershipRole::Owner),
        vec![],
        EntitlementStatus::Active,
    );
    assert_eq!(context.authorize(Capability::PaperRead, None), Ok(()));
    assert_eq!(context.authorize(Capability::PaperTrade, None), Ok(()));
    assert_eq!(context.authorize(Capability::StrategyRun, None), Ok(()));
}

#[test]
fn platform_admin_has_no_implicit_private_workspace_access() {
    let context = context(
        None,
        vec![PlatformRole::PlatformAdmin],
        EntitlementStatus::Active,
    );
    assert_eq!(
        context.authorize(Capability::AdminInvitesManage, None),
        Ok(())
    );
    assert_eq!(
        context.authorize(Capability::PaperRead, None),
        Err(AuthorizationFailure::WorkspaceForbidden)
    );
}

#[test]
fn suspended_user_is_rejected_before_capability_checks() {
    let mut context = context(
        Some(MembershipRole::Owner),
        vec![],
        EntitlementStatus::Active,
    );
    context.user.status = UserStatus::Suspended;
    context.user.suspended_reason = Some("security review".to_string());
    assert_eq!(
        context.authorize(Capability::MarketRead, None),
        Err(AuthorizationFailure::AccountSuspended {
            reason: Some("security review".to_string())
        })
    );
}

#[test]
fn suspended_workspace_blocks_product_but_keeps_account_recovery() {
    let mut context = context(
        Some(MembershipRole::Owner),
        vec![],
        EntitlementStatus::Active,
    );
    context.workspace.status = WorkspaceStatus::Suspended;
    assert_eq!(
        context.authorize(Capability::PaperRead, None),
        Err(AuthorizationFailure::WorkspaceForbidden)
    );
    assert_eq!(context.authorize(Capability::AccountManage, None), Ok(()));
}

#[test]
fn missing_membership_is_not_replaced_by_a_browser_workspace_id() {
    let context = context(None, vec![], EntitlementStatus::Active);
    assert_eq!(
        context.authorize(Capability::MarketRead, Some(WorkspaceId::new())),
        Err(AuthorizationFailure::WorkspaceForbidden)
    );
}

#[test]
fn role_without_a_capability_is_forbidden() {
    let context = context(
        Some(MembershipRole::Viewer),
        vec![],
        EntitlementStatus::Active,
    );
    assert_eq!(
        context.authorize(Capability::PaperTrade, None),
        Err(AuthorizationFailure::CapabilityForbidden {
            capability: Capability::PaperTrade
        })
    );
}

#[test]
fn expired_entitlement_blocks_new_strategy_actions_but_not_reads() {
    let context = context(
        Some(MembershipRole::Owner),
        vec![],
        EntitlementStatus::Expired,
    );
    assert_eq!(context.authorize(Capability::StrategyRead, None), Ok(()));
    assert_eq!(
        context.authorize(Capability::StrategyRun, None),
        Err(AuthorizationFailure::PlanRequired {
            entitlement: "can_run_strategy"
        })
    );
}

#[test]
fn quota_exhaustion_is_distinct_from_missing_plan() {
    let mut context = context(
        Some(MembershipRole::Owner),
        vec![],
        EntitlementStatus::Active,
    );
    context.quotas.max_active_strategies = Some(QuotaUsage {
        limit: 1,
        used: 1,
        remaining: 0,
    });
    assert_eq!(
        context.authorize(Capability::StrategyRun, None),
        Err(AuthorizationFailure::QuotaExceeded {
            quota: "max_active_strategies",
            limit: 1,
            used: 1
        })
    );
}

#[test]
fn resource_workspace_must_match_the_server_derived_context() {
    let context = context(
        Some(MembershipRole::Owner),
        vec![],
        EntitlementStatus::Active,
    );
    assert_eq!(
        context.authorize(Capability::PaperRead, Some(WorkspaceId::new())),
        Err(AuthorizationFailure::WorkspaceForbidden)
    );
}

#[tokio::test]
async fn standard_errors_expose_stable_codes_keys_request_ids_and_safe_details() {
    for code in ApiErrorCode::ALL {
        let response = ApiError::new(code, "request-123")
            .with_detail("safe", true)
            .into_response();
        assert_eq!(response.status(), code.status());
        assert_eq!(response.headers()["x-request-id"], "request-123");
        let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], code.as_str());
        assert_eq!(value["error"]["message_key"], code.message_key());
        assert_eq!(value["error"]["request_id"], "request-123");
        assert_eq!(value["error"]["details"]["safe"], true);
    }
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn middleware_derives_workspace_capabilities_entitlements_and_csrf_from_the_session() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let redis = isolated_redis().await;
    let config = AppConfig::from_env_pairs([("ALPHAPULSE_ENV", "production")]);
    let control = ControlPlaneRepository::new(pool.clone());
    let user_id = UserId::new();
    let workspace_id = WorkspaceId::new();
    let now_ms = Utc::now().timestamp_millis();
    control
        .provision_personal_workspace(NewPersonalWorkspace {
            user_id,
            workspace_id,
            identity_id: Uuid::new_v4(),
            issuer: "https://identity.example.test".to_string(),
            subject: "authorization-owner".to_string(),
            email: "authorization-owner@example.test".to_string(),
            email_verified: false,
            display_name: "Authorization Owner".to_string(),
            locale: "ja".to_string(),
            workspace_name: "Authorization Workspace".to_string(),
            now_ms,
        })
        .await
        .unwrap();
    EntitlementRepository::new(pool.clone())
        .grant_manual_subscription(ManualSubscriptionGrant {
            subscription_id: Uuid::new_v4(),
            workspace_id,
            plan_code: "beta".to_string(),
            starts_at_ms: now_ms - 1_000,
            ends_at_ms: now_ms + 90 * 24 * 60 * 60 * 1_000,
            granted_by: user_id,
            now_ms,
        })
        .await
        .unwrap();
    let session_store = SessionStore::new(redis.clone(), "ap:auth", SessionPolicy::default());
    let credentials = session_store
        .create(user_id, workspace_id, now_ms)
        .await
        .unwrap();
    let services = Arc::new(RequestAuthServices::new(
        pool.clone(),
        redis.clone(),
        &config,
    ));
    let app = bootstrap::router(services.clone());

    let unauthenticated = request(&app, "GET", "/api/bootstrap", None, None).await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(error_code(unauthenticated).await, "AUTH_REQUIRED");

    let cookie = format!("__Host-alphapulse_session={}", credentials.session_token);
    let response = request(
        &app,
        "GET",
        &format!("/api/bootstrap?workspace_id={}", WorkspaceId::new()),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["x-request-id"], "test-request");
    let body = response_json(response).await;
    assert_eq!(body["user"]["id"], user_id.to_string());
    assert_eq!(body["workspace"]["id"], workspace_id.to_string());
    assert_eq!(body["membership"]["role"], "owner");
    assert_eq!(body["preferences"]["locale"], "ja");
    assert_eq!(body["entitlement"]["plan_code"], "beta");
    assert_eq!(body["csrf_token"], credentials.csrf_token);
    assert!(body["capabilities"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("paper.read")));

    let write_app = Router::new()
        .route("/write", post(|| async { StatusCode::NO_CONTENT }))
        .route_layer(from_fn_with_state(services.clone(), authenticate_request));
    let missing_csrf = request(&write_app, "POST", "/write", Some(&cookie), None).await;
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(error_code(missing_csrf).await, "CAPABILITY_FORBIDDEN");
    assert_eq!(
        request(
            &write_app,
            "POST",
            "/write",
            Some(&cookie),
            Some(&credentials.csrf_token),
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );

    sqlx::query(
        "UPDATE workspace_subscriptions SET starts_at_ms = $2, ends_at_ms = $3 \
         WHERE workspace_id = $1",
    )
    .bind(workspace_id.as_uuid())
    .bind(now_ms - 100 * 24 * 60 * 60 * 1_000)
    .bind(now_ms - 8 * 24 * 60 * 60 * 1_000)
    .execute(&pool)
    .await
    .unwrap();
    let expired =
        response_json(request(&app, "GET", "/api/bootstrap", Some(&cookie), None).await).await;
    assert_eq!(expired["product_availability"]["paper_mode"], "read_only");
    assert_eq!(
        expired["product_availability"]["strategy_actions_enabled"],
        false
    );

    control
        .set_workspace_status(
            workspace_id,
            WorkspaceStatus::Suspended,
            Some("maintenance"),
            now_ms + 1,
        )
        .await
        .unwrap();
    let suspended_workspace =
        response_json(request(&app, "GET", "/api/bootstrap", Some(&cookie), None).await).await;
    assert_eq!(
        suspended_workspace["product_availability"]["workspace_suspended"],
        true
    );
    assert_eq!(
        suspended_workspace["product_availability"]["paper_mode"],
        "unavailable"
    );
    control
        .set_workspace_status(workspace_id, WorkspaceStatus::Active, None, now_ms + 2)
        .await
        .unwrap();

    control
        .set_user_status(
            user_id,
            UserStatus::Suspended,
            Some("security review"),
            now_ms + 3,
        )
        .await
        .unwrap();
    let suspended_user = request(&app, "GET", "/api/bootstrap", Some(&cookie), None).await;
    assert_eq!(suspended_user.status(), StatusCode::FORBIDDEN);
    assert_eq!(error_code(suspended_user).await, "ACCOUNT_SUSPENDED");
    control
        .set_user_status(user_id, UserStatus::Active, None, now_ms + 4)
        .await
        .unwrap();

    sqlx::query("DELETE FROM memberships WHERE user_id = $1 AND workspace_id = $2")
        .bind(user_id.as_uuid())
        .bind(workspace_id.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let missing_membership = request(&app, "GET", "/api/bootstrap", Some(&cookie), None).await;
    assert_eq!(missing_membership.status(), StatusCode::FORBIDDEN);
    assert_eq!(error_code(missing_membership).await, "WORKSPACE_FORBIDDEN");

    control
        .grant_platform_role(user_id, PlatformRole::PlatformAdmin, user_id, now_ms + 5)
        .await
        .unwrap();
    let admin =
        response_json(request(&app, "GET", "/api/bootstrap", Some(&cookie), None).await).await;
    assert!(admin["membership"].is_null());
    assert!(admin["quotas"]["max_active_strategies"].is_null());
    let admin_capabilities = admin["capabilities"].as_array().unwrap();
    assert!(admin_capabilities.contains(&serde_json::json!("admin.invites.manage")));
    assert!(!admin_capabilities.contains(&serde_json::json!("paper.read")));

    session_store.clear_namespace().await.unwrap();
}

fn context(
    membership_role: Option<MembershipRole>,
    platform_roles: Vec<PlatformRole>,
    entitlement_status: EntitlementStatus,
) -> AuthorizationContext {
    let user_id = UserId::new();
    let workspace_id = WorkspaceId::new();
    AuthorizationContext {
        user: AuthenticatedUser {
            id: user_id,
            display_name: "Owner".to_string(),
            email: "owner@example.test".to_string(),
            status: UserStatus::Active,
            suspended_reason: None,
        },
        workspace: WorkspaceAccess {
            id: workspace_id,
            name: "Owner Workspace".to_string(),
            status: WorkspaceStatus::Active,
            suspended_reason: None,
            membership_role,
        },
        preferences: UserPreferences {
            locale: "zh".to_string(),
            theme: "system".to_string(),
            timezone: "Asia/Shanghai".to_string(),
        },
        platform_roles,
        entitlements: EntitlementSnapshot {
            plan_code: Some("beta".to_string()),
            status: entitlement_status,
            ends_at_ms: Some(9_999_999_999_999),
            values: BTreeMap::from([
                (
                    "can_paper_trade".to_string(),
                    EntitlementValue::Boolean(true),
                ),
                (
                    "can_run_strategy".to_string(),
                    EntitlementValue::Boolean(true),
                ),
                (
                    "alerts_enabled".to_string(),
                    EntitlementValue::Boolean(true),
                ),
                (
                    "max_active_strategies".to_string(),
                    EntitlementValue::Integer(1),
                ),
            ]),
        },
        quotas: QuotaSnapshot {
            max_active_strategies: Some(QuotaUsage {
                limit: 1,
                used: 0,
                remaining: 1,
            }),
        },
    }
}

async fn request(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-request-id", "test-request");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        request = request.header("x-csrf-token", csrf);
    }
    app.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn response_json(response: axum::response::Response) -> serde_json::Value {
    let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

async fn error_code(response: axum::response::Response) -> String {
    response_json(response).await["error"]["code"]
        .as_str()
        .unwrap()
        .to_string()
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
        "TRUNCATE audit_events, usage_events, subscription_overrides, workspace_subscriptions, \
         data_requests, legal_acceptances, invitations, platform_roles, memberships, \
         user_notification_preferences, user_preferences, identities, workspaces, users \
         RESTART IDENTITY CASCADE",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn isolated_redis() -> redis::Client {
    let raw_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let mut url = url::Url::parse(&raw_url).unwrap();
    url.set_path("/14");
    let client = redis::Client::open(url.as_str()).unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let _: () = redis::cmd("FLUSHDB")
        .query_async(&mut connection)
        .await
        .unwrap();
    client
}
