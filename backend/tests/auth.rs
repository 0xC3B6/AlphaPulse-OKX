use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

use alphapulse_okx_backend::{
    config::AppEnvironment,
    config::{AppConfig, AuthMode, ConfigError},
    control_plane::{InvitationCode, InvitationTokenDigest},
    http::auth::AuthServices,
    http::{admin::AdminServices, local_auth::LocalAuthServices, middleware::RequestAuthServices},
    oidc::{
        OidcAuthorization, OidcError, OidcFlowRecord, OidcFlowStore, OidcLoginService,
        OidcProvider, RedisOidcFlowStore, VerifiedIdentity,
    },
    persistence::PersistenceLayer,
};
use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

#[test]
fn development_keeps_auth_opt_in() {
    let config = AppConfig::default();
    assert_eq!(config.auth_mode, AuthMode::Disabled);
    assert_eq!(config.validate(), Ok(()));
}

#[test]
fn production_refuses_to_start_without_complete_authentication_and_storage_config() {
    let disabled = AppConfig::from_env_pairs([("ALPHAPULSE_ENV", "production")]);
    assert_eq!(
        disabled.validate(),
        Err(ConfigError::ProductionRequiresAuthentication)
    );

    let missing_redis = production_pairs(&[("ALPHAPULSE_REDIS_URL", "")]);
    assert_eq!(
        missing_redis.validate(),
        Err(ConfigError::Missing("ALPHAPULSE_REDIS_URL"))
    );

    let insecure = production_pairs(&[("ALPHAPULSE_PUBLIC_BASE_URL", "http://app.example.test")]);
    assert_eq!(
        insecure.validate(),
        Err(ConfigError::InsecureUrl("ALPHAPULSE_PUBLIC_BASE_URL"))
    );

    let mismatch = production_pairs(&[(
        "ALPHAPULSE_OIDC_CALLBACK_URL",
        "https://callback.example.test/auth/callback",
    )]);
    assert_eq!(
        mismatch.validate(),
        Err(ConfigError::CallbackOriginMismatch)
    );
}

#[test]
fn production_accepts_local_password_auth_with_bootstrap_admin_password() {
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_ENV", "production"),
        ("ALPHAPULSE_AUTH_MODE", "local"),
        ("ALPHAPULSE_PUBLIC_BASE_URL", "https://app.example.test"),
        (
            "ALPHAPULSE_DATABASE_URL",
            "postgres://user:pass@127.0.0.1/app",
        ),
        ("ALPHAPULSE_REDIS_URL", "redis://127.0.0.1:6379/0"),
        (
            "ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD",
            "test-only-bootstrap-password",
        ),
    ]);

    assert_eq!(config.auth_mode, AuthMode::Local);
    assert_eq!(config.validate(), Ok(()));

    let missing_password = AppConfig::from_env_pairs([
        ("ALPHAPULSE_ENV", "production"),
        ("ALPHAPULSE_AUTH_MODE", "local"),
        ("ALPHAPULSE_PUBLIC_BASE_URL", "https://app.example.test"),
        (
            "ALPHAPULSE_DATABASE_URL",
            "postgres://user:pass@127.0.0.1/app",
        ),
        ("ALPHAPULSE_REDIS_URL", "redis://127.0.0.1:6379/0"),
    ]);
    assert_eq!(
        missing_password.validate(),
        Err(ConfigError::Missing("ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD"))
    );

    let weak_password = AppConfig::from_env_pairs([
        ("ALPHAPULSE_ENV", "production"),
        ("ALPHAPULSE_AUTH_MODE", "local"),
        ("ALPHAPULSE_PUBLIC_BASE_URL", "https://app.example.test"),
        (
            "ALPHAPULSE_DATABASE_URL",
            "postgres://user:pass@127.0.0.1/app",
        ),
        ("ALPHAPULSE_REDIS_URL", "redis://127.0.0.1:6379/0"),
        ("ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD", "too-short"),
    ]);
    assert_eq!(
        weak_password.validate(),
        Err(ConfigError::WeakBootstrapAdminPassword)
    );
}

#[test]
fn production_accepts_provider_neutral_oidc_configuration() {
    let config = production_pairs(&[]);
    assert_eq!(config.auth_mode, AuthMode::Oidc);
    assert_eq!(config.validate(), Ok(()));
    assert_eq!(config.session_idle_timeout_ms, 24 * 60 * 60 * 1_000);
    assert_eq!(
        config.session_absolute_timeout_ms,
        30 * 24 * 60 * 60 * 1_000
    );
}

#[tokio::test]
async fn oidc_flow_binds_state_nonce_pkce_and_pending_invitation_once() {
    let provider = Arc::new(FakeProvider::default());
    let store = Arc::new(MemoryFlowStore::default());
    let service = OidcLoginService::new(provider.clone(), store, 10_000);

    let redirect = service
        .begin(Some("pending-invite-handle".to_string()), 1_000)
        .await
        .unwrap();
    assert_eq!(
        redirect,
        "https://identity.example.test/authorize?state=state-1"
    );
    assert!(matches!(
        service.complete("code-1", "wrong-state", 1_001).await,
        Err(OidcError::InvalidState)
    ));

    let (identity, pending_invite) = service.complete("code-1", "state-1", 1_001).await.unwrap();
    assert_eq!(identity.subject, "subject-1");
    assert_eq!(pending_invite.as_deref(), Some("pending-invite-handle"));
    assert_eq!(
        provider.exchange.lock().await.as_ref().unwrap(),
        &(
            "code-1".to_string(),
            "verifier-1".to_string(),
            "nonce-1".to_string()
        )
    );
    assert!(matches!(
        service.complete("code-1", "state-1", 1_002).await,
        Err(OidcError::InvalidState)
    ));
}

fn production_pairs(overrides: &[(&'static str, &'static str)]) -> AppConfig {
    let mut pairs = vec![
        ("ALPHAPULSE_ENV", "production"),
        ("ALPHAPULSE_AUTH_MODE", "oidc"),
        ("ALPHAPULSE_PUBLIC_BASE_URL", "https://app.example.test"),
        ("ALPHAPULSE_OIDC_ISSUER", "https://identity.example.test"),
        ("ALPHAPULSE_OIDC_CLIENT_ID", "client-id"),
        ("ALPHAPULSE_OIDC_CLIENT_SECRET", "test-only-secret"),
        (
            "ALPHAPULSE_OIDC_CALLBACK_URL",
            "https://app.example.test/auth/callback",
        ),
        (
            "ALPHAPULSE_DATABASE_URL",
            "postgres://user:pass@127.0.0.1/app",
        ),
        ("ALPHAPULSE_REDIS_URL", "redis://127.0.0.1:6379/0"),
    ];
    for (key, value) in overrides {
        if let Some(pair) = pairs.iter_mut().find(|pair| pair.0 == *key) {
            pair.1 = value;
        } else {
            pairs.push((key, value));
        }
    }
    AppConfig::from_env_pairs(pairs)
}

struct FakeProvider {
    exchange: Mutex<Option<(String, String, String)>>,
    sequence: AtomicUsize,
    state_prefix: String,
    identity: VerifiedIdentity,
}

impl Default for FakeProvider {
    fn default() -> Self {
        Self::new("state", "subject-1", "owner@example.test")
    }
}

impl FakeProvider {
    fn new(state_prefix: &str, subject: &str, email: &str) -> Self {
        Self {
            exchange: Mutex::new(None),
            sequence: AtomicUsize::new(0),
            state_prefix: state_prefix.to_string(),
            identity: VerifiedIdentity {
                issuer: "https://identity.example.test".to_string(),
                subject: subject.to_string(),
                email: email.to_string(),
                email_verified: true,
                display_name: "Owner".to_string(),
            },
        }
    }

    fn with_email_verified(mut self, email_verified: bool) -> Self {
        self.identity.email_verified = email_verified;
        self
    }
}

#[async_trait]
impl OidcProvider for FakeProvider {
    fn authorization_request(&self) -> Result<OidcAuthorization, OidcError> {
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let state = format!("{}-{sequence}", self.state_prefix);
        Ok(OidcAuthorization {
            authorization_url: format!("https://identity.example.test/authorize?state={state}"),
            state,
            nonce: format!("nonce-{sequence}"),
            pkce_verifier: format!("verifier-{sequence}"),
        })
    }

    async fn exchange_code(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<VerifiedIdentity, OidcError> {
        *self.exchange.lock().await = Some((
            code.to_string(),
            pkce_verifier.to_string(),
            nonce.to_string(),
        ));
        Ok(self.identity.clone())
    }
}

#[derive(Default)]
struct MemoryFlowStore {
    records: Mutex<HashMap<String, OidcFlowRecord>>,
}

#[async_trait]
impl OidcFlowStore for MemoryFlowStore {
    async fn put(&self, state: &str, record: &OidcFlowRecord) -> Result<(), OidcError> {
        self.records
            .lock()
            .await
            .insert(state.to_string(), record.clone());
        Ok(())
    }

    async fn take(&self, state: &str, now_ms: i64) -> Result<OidcFlowRecord, OidcError> {
        let record = self
            .records
            .lock()
            .await
            .remove(state)
            .ok_or(OidcError::InvalidState)?;
        if now_ms >= record.expires_at_ms {
            return Err(OidcError::InvalidState);
        }
        Ok(record)
    }
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn invite_code_registration_is_one_time_atomic_and_not_email_bound() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let redis = isolated_redis().await;
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_ENV", "production"),
        ("ALPHAPULSE_SESSION_ABSOLUTE_DAYS", "7"),
    ]);
    assert_eq!(config.environment, AppEnvironment::Production);

    let now_ms = Utc::now().timestamp_millis();
    let expired_code = "ABCD-EF23-GHJK-LMNP";
    let expired_id = insert_invitation(
        &pool,
        expired_code,
        None,
        "pending",
        now_ms - 20_000,
        now_ms - 10_000,
    )
    .await;
    let revoked_code = "QRST-UVWX-YZ23-4567";
    insert_invitation(
        &pool,
        revoked_code,
        None,
        "revoked",
        now_ms - 1_000,
        now_ms + 60_000,
    )
    .await;

    let owner_provider = Arc::new(
        FakeProvider::new("owner-state", "owner-subject", "owner@example.test")
            .with_email_verified(false),
    );
    let other_provider = Arc::new(FakeProvider::new(
        "other-state",
        "other-subject",
        "owner@example.test",
    ));
    let owner_app = auth_app(&pool, &redis, owner_provider, &config);
    let other_app = auth_app(&pool, &redis, other_provider, &config);

    assert_eq!(
        redeem_invitation(&owner_app, expired_code).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM invitations WHERE id = $1")
            .bind(expired_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        "expired"
    );
    assert_eq!(
        redeem_invitation(&owner_app, revoked_code).await.status(),
        StatusCode::FORBIDDEN
    );

    let invitation_code = "89AB-CDEF-GHJK-LMNP";
    let invitation_id = insert_invitation(
        &pool,
        invitation_code,
        None,
        "pending",
        now_ms - 1_000,
        now_ms + 60_000,
    )
    .await;
    let json_invite_response = redeem_invitation_json(&owner_app, invitation_code).await;
    assert_eq!(json_invite_response.status(), StatusCode::OK);
    assert!(json_invite_response
        .headers()
        .get(header::LOCATION)
        .is_none());
    let json_invite_cookie =
        response_cookie(&json_invite_response, "__Host-alphapulse_pending_invite")
            .expect("JSON invitation exchange must set an opaque pending cookie");
    assert!(!json_invite_cookie.contains(invitation_code));
    let json_invite_body = to_bytes(json_invite_response.into_body(), 16 * 1024)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&json_invite_body).unwrap(),
        serde_json::json!({ "login_path": "/auth/login" })
    );
    let (owner_state, owner_invite_cookie) = begin_invited_login(&owner_app, invitation_code).await;
    let (other_state, _) = begin_invited_login(&other_app, invitation_code).await;
    assert!(owner_invite_cookie.starts_with("__Host-alphapulse_pending_invite="));

    let owner_callback = get(
        &owner_app,
        &format!("/auth/callback?code=owner-code&state={owner_state}"),
        None,
    )
    .await;
    assert_eq!(owner_callback.status(), StatusCode::SEE_OTHER);
    let session_cookie = response_cookie(&owner_callback, "__Host-alphapulse_session")
        .expect("callback must set a production session cookie");
    assert!(session_cookie.contains("; Secure"));
    assert!(session_cookie.contains("; HttpOnly"));
    assert!(session_cookie.contains("; SameSite=Lax"));
    assert!(session_cookie.contains("; Path=/"));
    assert!(session_cookie.contains("; Max-Age=604800"));
    assert!(!session_cookie.contains("Domain="));
    assert!(!session_cookie.contains(invitation_code));
    let session_cookie_pair = session_cookie.split(';').next().unwrap();
    let session_token = session_cookie_pair.split_once('=').unwrap().1;
    let session_key = format!(
        "ap:auth:session:{:x}",
        Sha256::digest(session_token.as_bytes())
    );
    let mut redis_connection = redis.get_multiplexed_async_connection().await.unwrap();
    assert!(redis::cmd("EXISTS")
        .arg(&session_key)
        .query_async::<_, bool>(&mut redis_connection)
        .await
        .unwrap());
    let logout_response = post(
        &owner_app,
        "/api/auth/logout",
        Some(session_cookie_pair),
        Some(&session_store_csrf(session_token)),
    )
    .await;
    assert_eq!(logout_response.status(), StatusCode::NO_CONTENT);
    let cleared_session = response_cookie(&logout_response, "__Host-alphapulse_session")
        .expect("logout must clear the session cookie");
    assert!(cleared_session.contains("Max-Age=0"));
    assert!(!redis::cmd("EXISTS")
        .arg(&session_key)
        .query_async::<_, bool>(&mut redis_connection)
        .await
        .unwrap());
    let audit_actions = sqlx::query_scalar::<_, String>(
        "SELECT action FROM audit_events WHERE actor_user_id IS NOT NULL ORDER BY created_at_ms, action",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(audit_actions.contains(&"auth.invitation.redeem".to_string()));
    assert!(audit_actions.contains(&"auth.login".to_string()));
    assert!(audit_actions.contains(&"auth.logout".to_string()));

    let losing_callback = get(
        &other_app,
        &format!("/auth/callback?code=other-code&state={other_state}"),
        None,
    )
    .await;
    assert_eq!(losing_callback.status(), StatusCode::FORBIDDEN);

    let provisioned: (i64, i64, i64, i64, String) = sqlx::query_as(
        "SELECT \
           (SELECT COUNT(*) FROM users), \
           (SELECT COUNT(*) FROM identities), \
           (SELECT COUNT(*) FROM workspaces), \
           (SELECT COUNT(*) FROM memberships WHERE role = 'owner' AND status = 'active'), \
           (SELECT status FROM invitations WHERE id = $1)",
    )
    .bind(invitation_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(provisioned, (1, 1, 1, 1, "accepted".to_string()));
    assert!(!sqlx::query_scalar::<_, bool>(
        "SELECT email_verified FROM identities WHERE subject = 'owner-subject'",
    )
    .fetch_one(&pool)
    .await
    .unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM workspace_subscriptions \
             WHERE plan_code = 'beta' AND status = 'active'",
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );

    assert_eq!(
        get(&owner_app, &format!("/invite/{invitation_code}"), None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(
            &owner_app,
            &format!("/auth/callback?code=replay&state={owner_state}"),
            None,
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );

    let second_code = "QRST-UVWX-YZ23-4568";
    let second_id = insert_invitation(
        &pool,
        second_code,
        None,
        "pending",
        now_ms - 1_000,
        now_ms + 60_000,
    )
    .await;
    let (second_state, _) = begin_invited_login(&other_app, second_code).await;
    assert_eq!(
        get(
            &other_app,
            &format!("/auth/callback?code=second-user&state={second_state}"),
            None,
        )
        .await
        .status(),
        StatusCode::SEE_OTHER
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM invitations WHERE id = $1")
            .bind(second_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        "accepted"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
            .fetch_one(&pool)
            .await
            .unwrap(),
        2
    );

    let existing_login = get(&owner_app, "/auth/login", None).await;
    assert_eq!(existing_login.status(), StatusCode::SEE_OTHER);
    let existing_state = redirect_state(&existing_login);
    assert_eq!(
        get(
            &owner_app,
            &format!("/auth/callback?code=returning&state={existing_state}"),
            None,
        )
        .await
        .status(),
        StatusCode::SEE_OTHER
    );
    assert!(sqlx::query_scalar::<_, Option<i64>>(
        "SELECT last_login_at_ms FROM identities WHERE subject = 'owner-subject'",
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .is_some());
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn local_admin_password_rotation_email_binding_and_invitation_registration_are_isolated() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let redis = isolated_redis().await;
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_ENV", "production"),
        ("ALPHAPULSE_AUTH_MODE", "local"),
        ("ALPHAPULSE_PUBLIC_BASE_URL", "https://app.example.test"),
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REDIS_URL", redis_url.as_str()),
        (
            "ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD",
            "bootstrap-password-123",
        ),
        ("ALPHAPULSE_SESSION_ABSOLUTE_DAYS", "7"),
    ]);
    assert_eq!(config.validate(), Ok(()));

    let services = Arc::new(LocalAuthServices::new(pool.clone(), redis.clone(), &config));
    services
        .ensure_bootstrap_admin("bootstrap-password-123")
        .await
        .unwrap();
    let app = local_auth_app(&pool, &redis, &config, services);

    let login = json_request(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        serde_json::json!({
            "username": "ADMIN",
            "password": "bootstrap-password-123"
        }),
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);
    let old_cookie = response_cookie(&login, "__Host-alphapulse_session")
        .expect("local login must set a secure session cookie");
    assert!(old_cookie.contains("; Secure"));
    assert!(old_cookie.contains("; HttpOnly"));
    let old_cookie_pair = old_cookie.split(';').next().unwrap().to_string();
    let old_token = old_cookie_pair.split_once('=').unwrap().1.to_string();
    let login_body = to_bytes(login.into_body(), 16 * 1024).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&login_body).unwrap()["account_security"]
            ["password_change_required"],
        true
    );

    let bootstrap = get(&app, "/api/bootstrap", Some(&old_cookie_pair)).await;
    assert_eq!(bootstrap.status(), StatusCode::OK);
    let bootstrap_body = to_bytes(bootstrap.into_body(), 16 * 1024).await.unwrap();
    let bootstrap: serde_json::Value = serde_json::from_slice(&bootstrap_body).unwrap();
    assert_eq!(bootstrap["account_security"]["username"], "admin");
    assert_eq!(
        bootstrap["account_security"]["password_change_required"],
        true
    );
    assert_eq!(bootstrap["csrf_token"], session_store_csrf(&old_token));

    let changed = json_request(
        &app,
        Method::PUT,
        "/api/account/password",
        Some(&old_cookie_pair),
        Some(&session_store_csrf(&old_token)),
        serde_json::json!({
            "current_password": "bootstrap-password-123",
            "new_password": "updated-password-456"
        }),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let new_cookie = response_cookie(&changed, "__Host-alphapulse_session")
        .expect("password rotation must issue a fresh session cookie");
    let new_cookie_pair = new_cookie.split(';').next().unwrap().to_string();
    let new_token = new_cookie_pair.split_once('=').unwrap().1.to_string();
    assert_ne!(new_token, old_token);
    assert_eq!(
        get(&app, "/api/bootstrap", Some(&old_cookie_pair))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let refreshed_bootstrap = get(&app, "/api/bootstrap", Some(&new_cookie_pair)).await;
    let refreshed_body = to_bytes(refreshed_bootstrap.into_body(), 16 * 1024)
        .await
        .unwrap();
    let refreshed: serde_json::Value = serde_json::from_slice(&refreshed_body).unwrap();
    assert_eq!(
        refreshed["account_security"]["password_change_required"],
        false
    );
    assert_eq!(refreshed["csrf_token"], session_store_csrf(&new_token));

    let bound_email = json_request(
        &app,
        Method::PUT,
        "/api/account/email",
        Some(&new_cookie_pair),
        Some(&session_store_csrf(&new_token)),
        serde_json::json!({ "email": "Admin@Example.Test" }),
    )
    .await;
    assert_eq!(bound_email.status(), StatusCode::OK);
    let bound_email_body = to_bytes(bound_email.into_body(), 16 * 1024).await.unwrap();
    let bound_email: serde_json::Value = serde_json::from_slice(&bound_email_body).unwrap();
    assert_eq!(bound_email["email"], "admin@example.test");
    assert_eq!(bound_email["email_verified"], false);

    assert_eq!(
        json_request(
            &app,
            Method::POST,
            "/api/admin/invitations",
            Some(&new_cookie_pair),
            None,
            serde_json::json!({ "expires_in_days": 7 }),
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        json_request(
            &app,
            Method::POST,
            "/api/admin/invitations",
            Some(&new_cookie_pair),
            Some(&session_store_csrf(&new_token)),
            serde_json::json!({ "expires_in_days": 31 }),
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let created_invitation = json_request(
        &app,
        Method::POST,
        "/api/admin/invitations",
        Some(&new_cookie_pair),
        Some(&session_store_csrf(&new_token)),
        serde_json::json!({ "expires_in_days": 10 }),
    )
    .await;
    assert_eq!(created_invitation.status(), StatusCode::CREATED);
    let created_invitation_body = to_bytes(created_invitation.into_body(), 16 * 1024)
        .await
        .unwrap();
    let created_invitation: serde_json::Value =
        serde_json::from_slice(&created_invitation_body).unwrap();
    let created_code = created_invitation["code"].as_str().unwrap();
    assert!(InvitationCode::parse(created_code).is_ok());
    assert_eq!(created_invitation["invitation"]["status"], "pending");
    let created_id =
        Uuid::parse_str(created_invitation["invitation"]["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, Vec<u8>>("SELECT token_hash FROM invitations WHERE id = $1")
            .bind(created_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        Sha256::digest(created_code.as_bytes()).to_vec()
    );
    assert_eq!(
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT created_by FROM invitations WHERE id = $1")
            .bind(created_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        Some(Uuid::parse_str(refreshed["user"]["id"].as_str().unwrap()).unwrap())
    );

    let users = get(&app, "/api/admin/users", Some(&new_cookie_pair)).await;
    assert_eq!(users.status(), StatusCode::OK);
    let users_body = to_bytes(users.into_body(), 16 * 1024).await.unwrap();
    let users_text = String::from_utf8(users_body.to_vec()).unwrap();
    assert!(!users_text.contains("admin@example.test"));
    let users: serde_json::Value = serde_json::from_str(&users_text).unwrap();
    assert!(users.as_array().unwrap().iter().any(|user| {
        user["username"] == "admin"
            && user["email_bound"] == true
            && user["email_verified"] == false
    }));

    let invitations = get(&app, "/api/admin/invitations", Some(&new_cookie_pair)).await;
    assert_eq!(invitations.status(), StatusCode::OK);
    let invitations_body = to_bytes(invitations.into_body(), 16 * 1024).await.unwrap();
    let invitations_text = String::from_utf8(invitations_body.to_vec()).unwrap();
    assert!(!invitations_text.contains(created_code));
    assert!(serde_json::from_str::<serde_json::Value>(&invitations_text)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|invitation| invitation["id"] == created_id.to_string()));

    let invitation_code = "ABCD-EF23-GHJK-LMNP";
    let invitation_id = insert_invitation(
        &pool,
        invitation_code,
        None,
        "pending",
        Utc::now().timestamp_millis() - 1_000,
        Utc::now().timestamp_millis() + 60_000,
    )
    .await;
    let registered = json_request(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        None,
        serde_json::json!({
            "invitation_code": invitation_code,
            "username": "member_1",
            "password": "member-password-123"
        }),
    )
    .await;
    assert_eq!(registered.status(), StatusCode::CREATED);
    let member_cookie = response_cookie(&registered, "__Host-alphapulse_session")
        .expect("local registration must create a session");
    let member_cookie_pair = member_cookie.split(';').next().unwrap().to_string();
    let member_token = member_cookie_pair.split_once('=').unwrap().1.to_string();
    let registration_body = to_bytes(registered.into_body(), 16 * 1024).await.unwrap();
    let registration: serde_json::Value = serde_json::from_slice(&registration_body).unwrap();
    assert_eq!(registration["account_security"]["username"], "member_1");
    assert_eq!(
        registration["account_security"]["password_change_required"],
        false
    );
    assert_eq!(
        json_request(
            &app,
            Method::POST,
            "/api/auth/register",
            None,
            None,
            serde_json::json!({
                "invitation_code": invitation_code,
                "username": "member_2",
                "password": "member-password-123"
            }),
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM invitations WHERE id = $1")
            .bind(invitation_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        "accepted"
    );
    assert_eq!(
        get(&app, "/api/admin/users", Some(&member_cookie_pair))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        get(&app, "/api/admin/invitations", Some(&member_cookie_pair))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        json_request(
            &app,
            Method::POST,
            "/api/admin/invitations",
            Some(&member_cookie_pair),
            Some(&session_store_csrf(&member_token)),
            serde_json::json!({ "expires_in_days": 7 }),
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );

    let audit_actions = sqlx::query_scalar::<_, String>(
        "SELECT action FROM audit_events ORDER BY created_at_ms, action",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for action in [
        "auth.bootstrap_admin.created",
        "auth.login",
        "account.password.changed",
        "account.email.bound_unverified",
        "admin.invitation.created",
        "auth.invitation.register",
    ] {
        assert!(
            audit_actions.contains(&action.to_string()),
            "missing {action}"
        );
    }
}

fn local_auth_app(
    pool: &sqlx::PgPool,
    redis: &redis::Client,
    config: &AppConfig,
    services: Arc<LocalAuthServices>,
) -> Router {
    let requests = Arc::new(RequestAuthServices::new(
        pool.clone(),
        redis.clone(),
        config,
    ));
    alphapulse_okx_backend::http::local_auth::router(services, requests.clone())
        .merge(alphapulse_okx_backend::http::bootstrap::router(
            requests.clone(),
        ))
        .merge(alphapulse_okx_backend::http::admin::protected_router(
            Arc::new(AdminServices::new(pool.clone())),
            requests,
        ))
}

fn auth_app(
    pool: &sqlx::PgPool,
    redis: &redis::Client,
    provider: Arc<FakeProvider>,
    config: &AppConfig,
) -> Router {
    let flow_store = Arc::new(RedisOidcFlowStore::new(redis.clone(), "ap:auth"));
    let login = Arc::new(OidcLoginService::new(provider, flow_store, 600_000));
    alphapulse_okx_backend::http::auth::router(Arc::new(AuthServices::new(
        pool.clone(),
        redis.clone(),
        login,
        config,
    )))
}

async fn begin_invited_login(app: &Router, invitation_code: &str) -> (String, String) {
    let invite_response = redeem_invitation(app, invitation_code).await;
    assert_eq!(invite_response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        invite_response.headers().get(header::LOCATION).unwrap(),
        "/auth/login"
    );
    let cookie = response_cookie(&invite_response, "__Host-alphapulse_pending_invite")
        .expect("invitation exchange must set an opaque pending cookie");
    assert!(!cookie.contains(invitation_code));
    let cookie_pair = cookie.split(';').next().unwrap().to_string();
    let login_response = get(app, "/auth/login", Some(&cookie_pair)).await;
    assert_eq!(login_response.status(), StatusCode::SEE_OTHER);
    (redirect_state(&login_response), cookie)
}

async fn redeem_invitation(app: &Router, invitation_code: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/invitations/redeem")
                .header("content-type", "application/json")
                .header("x-request-id", "auth-test-request")
                .body(Body::from(format!(
                    r#"{{"invitation_code":"{invitation_code}"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn redeem_invitation_json(app: &Router, invitation_code: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/invitations/redeem")
                .header("accept", "application/json")
                .header("content-type", "application/json")
                .header("x-request-id", "auth-test-request")
                .body(Body::from(format!(
                    r#"{{"invitation_code":"{invitation_code}"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap()
}

fn redirect_state(response: &axum::response::Response) -> String {
    let location = response
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    url::Url::parse(location)
        .unwrap()
        .query_pairs()
        .find_map(|(key, value)| (key == "state").then(|| value.into_owned()))
        .unwrap()
}

fn response_cookie(response: &axum::response::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with(&format!("{name}=")))
        .map(str::to_string)
}

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> axum::response::Response {
    let mut request = Request::builder()
        .method("GET")
        .uri(uri)
        .header("x-request-id", "auth-test-request");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    app.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn post(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method("POST")
        .uri(uri)
        .header("x-request-id", "auth-test-request");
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

async fn json_request(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: serde_json::Value,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("x-request-id", "auth-test-request");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        request = request.header("x-csrf-token", csrf);
    }
    app.clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

fn session_store_csrf(session_token: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("alphapulse.csrf.v1:{session_token}").as_bytes())
    )
}

async fn insert_invitation(
    pool: &sqlx::PgPool,
    token: &str,
    email: Option<&str>,
    status: &str,
    created_at_ms: i64,
    expires_at_ms: i64,
) -> Uuid {
    let invitation_id = Uuid::new_v4();
    let invitation_code = InvitationCode::parse(token).unwrap();
    let digest = InvitationTokenDigest::from_invitation_code(&invitation_code);
    sqlx::query(
        "INSERT INTO invitations \
         (id, token_hash, email, status, created_by, expires_at_ms, created_at_ms) \
         VALUES ($1, $2, $3, $4, NULL, $5, $6)",
    )
    .bind(invitation_id)
    .bind(digest.as_bytes().as_slice())
    .bind(email)
    .bind(status)
    .bind(expires_at_ms)
    .bind(created_at_ms)
    .execute(pool)
    .await
    .unwrap();
    invitation_id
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
    url.set_path("/15");
    let client = redis::Client::open(url.as_str()).unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let _: () = redis::cmd("FLUSHDB")
        .query_async(&mut connection)
        .await
        .unwrap();
    client
}
