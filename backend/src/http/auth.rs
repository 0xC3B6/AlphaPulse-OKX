use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    audit::{AuditOutcome, AuditRepository, NewAuditEvent},
    config::{AppConfig, AppEnvironment},
    control_plane::{InvitationCode, InvitationTokenDigest},
    http::middleware::resolve_request_id,
    oidc::{OidcLoginService, PendingInviteStore, VerifiedIdentity},
    session::{session_cookie_name as configured_session_cookie_name, SessionPolicy, SessionStore},
    tenancy::{UserId, WorkspaceId},
};

const PENDING_COOKIE_PRODUCTION: &str = "__Host-alphapulse_pending_invite";
const PENDING_COOKIE_DEVELOPMENT: &str = "alphapulse_pending_invite";
const LEGACY_USER_ID: &str = "00000000-0000-4000-8000-000000000001";

#[derive(Clone)]
pub struct AuthServices {
    repository: AuthRepository,
    login: Arc<OidcLoginService>,
    pending_invites: PendingInviteStore,
    sessions: SessionStore,
    audit: AuditRepository,
    production: bool,
    beta_entitlement_days: i64,
    session_max_age_secs: i64,
}

impl AuthServices {
    pub fn new(
        pool: PgPool,
        redis: redis::Client,
        login: Arc<OidcLoginService>,
        config: &AppConfig,
    ) -> Self {
        let production = config.environment == AppEnvironment::Production;
        Self {
            repository: AuthRepository { pool: pool.clone() },
            login,
            pending_invites: PendingInviteStore::new(redis.clone(), "ap:auth", 10 * 60 * 1_000),
            sessions: SessionStore::new(
                redis,
                "ap:auth",
                SessionPolicy {
                    idle_timeout_ms: config.session_idle_timeout_ms,
                    absolute_timeout_ms: config.session_absolute_timeout_ms,
                },
            ),
            production,
            beta_entitlement_days: config.beta_entitlement_days,
            session_max_age_secs: config.session_absolute_timeout_ms / 1_000,
            audit: AuditRepository::new(pool),
        }
    }
}

pub fn router(services: Arc<AuthServices>) -> Router {
    Router::new()
        .route("/api/auth/invitations/redeem", post(exchange_invitation))
        .route("/auth/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/api/auth/logout", post(logout))
        .with_state(services)
}

#[derive(Deserialize)]
struct RedeemInvitationRequest {
    invitation_code: String,
}

async fn exchange_invitation(
    State(services): State<Arc<AuthServices>>,
    headers: HeaderMap,
    Json(request): Json<RedeemInvitationRequest>,
) -> Result<Response, AuthHttpError> {
    let now_ms = Utc::now().timestamp_millis();
    let invitation_code = InvitationCode::parse(&request.invitation_code)
        .map_err(|_| AuthHttpError::InvalidInvitation)?;
    let invitation_id = services
        .repository
        .validate_invitation_code(&invitation_code, now_ms)
        .await?;
    let handle = services
        .pending_invites
        .create(invitation_id, now_ms)
        .await?;
    let cookies = [pending_cookie(&services, &handle, 600)];
    if accepts_json(&headers) {
        return Ok(response_with_cookies(
            Json(RedeemInvitationResponse {
                login_path: "/auth/login",
            })
            .into_response(),
            &cookies,
        ));
    }
    Ok(redirect_with_cookies("/auth/login", &cookies))
}

#[derive(Debug, Serialize)]
struct RedeemInvitationResponse {
    login_path: &'static str,
}

async fn login(
    State(services): State<Arc<AuthServices>>,
    headers: HeaderMap,
) -> Result<Response, AuthHttpError> {
    let pending = cookie_value(&headers, pending_cookie_name(&services));
    let authorization_url = services
        .login
        .begin(pending, Utc::now().timestamp_millis())
        .await?;
    Ok(Redirect::to(&authorization_url).into_response())
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: String,
    state: String,
}

async fn callback(
    State(services): State<Arc<AuthServices>>,
    Query(query): Query<CallbackQuery>,
    headers: HeaderMap,
) -> Result<Response, AuthHttpError> {
    let request_id = resolve_request_id(&headers);
    let now_ms = Utc::now().timestamp_millis();
    let (identity, pending_handle) = services
        .login
        .complete(&query.code, &query.state, now_ms)
        .await?;
    let invitation_id = match pending_handle.as_deref() {
        Some(handle) => Some(
            services
                .pending_invites
                .take(handle, now_ms)
                .await?
                .invitation_id,
        ),
        None => None,
    };
    let context = services
        .repository
        .login_or_provision(
            &identity,
            invitation_id,
            now_ms,
            services.beta_entitlement_days,
            &request_id,
        )
        .await?;
    let credentials = services
        .sessions
        .create(context.user_id, context.workspace_id, now_ms)
        .await?;
    if services
        .audit
        .append(NewAuditEvent {
            event_id: Uuid::new_v4(),
            actor_user_id: Some(context.user_id),
            workspace_id: Some(context.workspace_id),
            action: "auth.login".to_string(),
            target_type: "session".to_string(),
            target_id: None,
            outcome: AuditOutcome::Success,
            reason: None,
            request_id: Some(request_id),
            metadata: Default::default(),
            created_at_ms: now_ms,
        })
        .await
        .is_err()
    {
        let _ = services.sessions.revoke(&credentials.session_token).await;
        return Err(AuthHttpError::Internal);
    }
    Ok(redirect_with_cookies(
        "/",
        &[
            session_cookie(
                &services,
                &credentials.session_token,
                services.session_max_age_secs,
            ),
            clear_cookie(pending_cookie_name(&services), services.production),
        ],
    ))
}

async fn logout(
    State(services): State<Arc<AuthServices>>,
    headers: HeaderMap,
) -> Result<Response, AuthHttpError> {
    let request_id = resolve_request_id(&headers);
    if let Some(token) = cookie_value(&headers, session_cookie_name(&services)) {
        let csrf = headers
            .get("x-csrf-token")
            .and_then(|value| value.to_str().ok());
        let session = services
            .sessions
            .authenticate(&token, csrf, true, Utc::now().timestamp_millis())
            .await?;
        services.sessions.revoke(&token).await?;
        if services
            .audit
            .append(NewAuditEvent {
                event_id: Uuid::new_v4(),
                actor_user_id: Some(session.user_id),
                workspace_id: Some(session.workspace_id),
                action: "auth.logout".to_string(),
                target_type: "session".to_string(),
                target_id: None,
                outcome: AuditOutcome::Success,
                reason: None,
                request_id: Some(request_id),
                metadata: Default::default(),
                created_at_ms: Utc::now().timestamp_millis(),
            })
            .await
            .is_err()
        {
            tracing::error!("failed to persist logout audit event");
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&clear_cookie(
            session_cookie_name(&services),
            services.production,
        ))
        .map_err(|_| AuthHttpError::Internal)?,
    );
    Ok(response)
}

#[derive(Debug, Clone, Copy)]
struct LoginContext {
    user_id: UserId,
    workspace_id: WorkspaceId,
}

#[derive(Clone)]
struct AuthRepository {
    pool: PgPool,
}

impl AuthRepository {
    async fn validate_invitation_code(
        &self,
        invitation_code: &InvitationCode,
        now_ms: i64,
    ) -> Result<Uuid, AuthHttpError> {
        let digest = InvitationTokenDigest::from_invitation_code(invitation_code);
        sqlx::query(
            "UPDATE invitations SET status = 'expired' \
             WHERE token_hash = $1 AND status = 'pending' AND expires_at_ms <= $2",
        )
        .bind(digest.as_bytes().as_slice())
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM invitations \
             WHERE token_hash = $1 AND status = 'pending' AND expires_at_ms > $2",
        )
        .bind(digest.as_bytes().as_slice())
        .bind(now_ms)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(AuthHttpError::InvalidInvitation)
    }

    async fn login_or_provision(
        &self,
        identity: &VerifiedIdentity,
        invitation_id: Option<Uuid>,
        now_ms: i64,
        beta_entitlement_days: i64,
        request_id: &str,
    ) -> Result<LoginContext, AuthHttpError> {
        if let Some(context) = self.find_existing(identity, now_ms).await? {
            return Ok(context);
        }
        let invitation_id = invitation_id.ok_or(AuthHttpError::InvitationRequired)?;
        self.provision(
            identity,
            invitation_id,
            now_ms,
            beta_entitlement_days,
            request_id,
        )
        .await
    }

    async fn find_existing(
        &self,
        identity: &VerifiedIdentity,
        now_ms: i64,
    ) -> Result<Option<LoginContext>, AuthHttpError> {
        let row = sqlx::query_as::<_, (Uuid, String, Option<Uuid>, Option<String>)>(
            "SELECT users.id, users.status, memberships.workspace_id, workspaces.status \
             FROM identities \
             JOIN users ON users.id = identities.user_id \
             LEFT JOIN memberships ON memberships.user_id = users.id \
               AND memberships.role = 'owner' AND memberships.status = 'active' \
             LEFT JOIN workspaces ON workspaces.id = memberships.workspace_id \
             WHERE identities.issuer = $1 AND identities.subject = $2 LIMIT 1",
        )
        .bind(&identity.issuer)
        .bind(&identity.subject)
        .fetch_optional(&self.pool)
        .await?;
        let Some((user_id, user_status, workspace_id, workspace_status)) = row else {
            return Ok(None);
        };
        if user_status != "active" || workspace_status.as_deref() != Some("active") {
            return Err(AuthHttpError::AccountUnavailable);
        }
        sqlx::query(
            "UPDATE identities SET email = $3, email_verified = $4, last_login_at_ms = $5 \
             WHERE issuer = $1 AND subject = $2",
        )
        .bind(&identity.issuer)
        .bind(&identity.subject)
        .bind(&identity.email)
        .bind(identity.email_verified)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(Some(LoginContext {
            user_id: user_id.into(),
            workspace_id: workspace_id
                .ok_or(AuthHttpError::AccountUnavailable)?
                .into(),
        }))
    }

    async fn provision(
        &self,
        identity: &VerifiedIdentity,
        invitation_id: Uuid,
        now_ms: i64,
        beta_entitlement_days: i64,
        request_id: &str,
    ) -> Result<LoginContext, AuthHttpError> {
        let mut transaction = self.pool.begin().await?;
        let invitation = sqlx::query_as::<_, (String, i64, Option<Uuid>, bool)>(
            "SELECT status, expires_at_ms, claim_workspace_id, grant_platform_admin \
             FROM invitations WHERE id = $1 FOR UPDATE",
        )
        .bind(invitation_id)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or(AuthHttpError::InvalidInvitation)?;
        if invitation.0 != "pending" || invitation.1 <= now_ms {
            return Err(AuthHttpError::InvalidInvitation);
        }
        let user_id = UserId::new();
        let workspace_id = invitation.2.map(WorkspaceId::from_uuid).unwrap_or_default();
        sqlx::query(
            "INSERT INTO users (id, status, display_name, default_locale, created_at_ms, updated_at_ms) \
             VALUES ($1, 'active', $2, 'zh', $3, $3)",
        )
        .bind(user_id.as_uuid())
        .bind(&identity.display_name)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO identities \
             (id, user_id, issuer, subject, email, email_verified, created_at_ms, last_login_at_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(user_id.as_uuid())
        .bind(&identity.issuer)
        .bind(&identity.subject)
        .bind(&identity.email)
        .bind(identity.email_verified)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO user_preferences (user_id, locale, updated_at_ms) VALUES ($1, 'zh', $2)",
        )
        .bind(user_id.as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO user_notification_preferences (user_id, updated_at_ms) VALUES ($1, $2)",
        )
        .bind(user_id.as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;

        if invitation.2.is_some() {
            let legacy_user_id =
                Uuid::parse_str(LEGACY_USER_ID).map_err(|_| AuthHttpError::Internal)?;
            let owner: Option<(Uuid, String)> = sqlx::query_as(
                "SELECT memberships.user_id, users.status FROM memberships \
                 JOIN users ON users.id = memberships.user_id \
                 WHERE memberships.workspace_id = $1 AND memberships.role = 'owner' \
                   AND memberships.status = 'active' FOR UPDATE",
            )
            .bind(workspace_id.as_uuid())
            .fetch_optional(&mut *transaction)
            .await?;
            if owner != Some((legacy_user_id, "pending_claim".to_string())) {
                return Err(AuthHttpError::WorkspaceAlreadyClaimed);
            }
            sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
                .bind(workspace_id.as_uuid())
                .bind(legacy_user_id)
                .execute(&mut *transaction)
                .await?;
        } else {
            sqlx::query(
                "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) \
                 VALUES ($1, 'personal', 'active', $2, $3, $3)",
            )
            .bind(workspace_id.as_uuid())
            .bind(format!("{} Workspace", identity.display_name))
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
        }
        sqlx::query(
            "INSERT INTO memberships \
             (workspace_id, user_id, role, status, created_at_ms, updated_at_ms) \
             VALUES ($1, $2, 'owner', 'active', $3, $3)",
        )
        .bind(workspace_id.as_uuid())
        .bind(user_id.as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        if invitation.3 {
            sqlx::query(
                "INSERT INTO platform_roles (user_id, role, granted_by, granted_at_ms) \
                 VALUES ($1, 'platform_admin', $1, $2)",
            )
            .bind(user_id.as_uuid())
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
        }
        let ends_at_ms = now_ms.saturating_add(
            beta_entitlement_days
                .saturating_mul(24 * 60 * 60)
                .saturating_mul(1_000),
        );
        sqlx::query(
            "INSERT INTO workspace_subscriptions \
             (id, workspace_id, plan_code, source, status, starts_at_ms, ends_at_ms, \
              granted_by, created_at_ms, updated_at_ms) \
             VALUES ($1, $2, 'beta', 'manual', 'active', $3, $4, $5, $3, $3)",
        )
        .bind(Uuid::new_v4())
        .bind(workspace_id.as_uuid())
        .bind(now_ms)
        .bind(ends_at_ms)
        .bind(user_id.as_uuid())
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE invitations SET status = 'accepted', accepted_by = $2, consumed_at_ms = $3 \
             WHERE id = $1",
        )
        .bind(invitation_id)
        .bind(user_id.as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events \
             (id, actor_user_id, workspace_id, action, target_type, target_id, outcome, \
              request_id, metadata_json, created_at_ms) \
             VALUES ($1, $2, $3, 'auth.invitation.redeem', 'invitation', $4, 'success', \
                     $5, '{}'::JSONB, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(user_id.as_uuid())
        .bind(workspace_id.as_uuid())
        .bind(invitation_id.to_string())
        .bind(request_id)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(LoginContext {
            user_id,
            workspace_id,
        })
    }
}

#[derive(Debug, thiserror::Error)]
enum AuthHttpError {
    #[error("authentication is temporarily unavailable")]
    Internal,
    #[error("invitation is invalid or expired")]
    InvalidInvitation,
    #[error("an invitation is required for this account")]
    InvitationRequired,
    #[error("identity was rejected")]
    IdentityRejected,
    #[error("identity conflicts with an existing account")]
    IdentityCollision,
    #[error("authentication callback is invalid or expired")]
    InvalidAuthFlow,
    #[error("account is unavailable")]
    AccountUnavailable,
    #[error("workspace was already claimed")]
    WorkspaceAlreadyClaimed,
}

impl From<sqlx::Error> for AuthHttpError {
    fn from(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .and_then(|error| error.constraint())
            == Some("identities_verified_email_unique_idx")
        {
            return Self::IdentityCollision;
        }
        Self::Internal
    }
}

impl From<crate::oidc::OidcError> for AuthHttpError {
    fn from(error: crate::oidc::OidcError) -> Self {
        match error {
            crate::oidc::OidcError::InvalidState => Self::InvalidAuthFlow,
            crate::oidc::OidcError::UnverifiedEmail => Self::IdentityRejected,
            crate::oidc::OidcError::Configuration
            | crate::oidc::OidcError::Provider(_)
            | crate::oidc::OidcError::Backend(_) => Self::Internal,
        }
    }
}

impl From<crate::session::SessionError> for AuthHttpError {
    fn from(error: crate::session::SessionError) -> Self {
        match error {
            crate::session::SessionError::NotFound
            | crate::session::SessionError::Expired
            | crate::session::SessionError::CsrfMismatch => Self::InvalidAuthFlow,
            crate::session::SessionError::Backend(_) => Self::Internal,
        }
    }
}

impl IntoResponse for AuthHttpError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidInvitation | Self::InvitationRequired => StatusCode::FORBIDDEN,
            Self::IdentityRejected
            | Self::IdentityCollision
            | Self::AccountUnavailable
            | Self::InvalidAuthFlow => StatusCode::UNAUTHORIZED,
            Self::WorkspaceAlreadyClaimed => StatusCode::CONFLICT,
            Self::Internal => StatusCode::SERVICE_UNAVAILABLE,
        };
        (status, self.to_string()).into_response()
    }
}

fn redirect_with_cookies(location: &str, cookies: &[String]) -> Response {
    response_with_cookies(Redirect::to(location).into_response(), cookies)
}

fn response_with_cookies(mut response: Response, cookies: &[String]) -> Response {
    for cookie in cookies {
        if let Ok(value) = HeaderValue::from_str(cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

fn accepts_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .any(|media_type| media_type.trim().starts_with("application/json"))
        })
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(cookie_name, value)| (cookie_name == name).then(|| value.to_string()))
}

fn pending_cookie_name(services: &AuthServices) -> &'static str {
    if services.production {
        PENDING_COOKIE_PRODUCTION
    } else {
        PENDING_COOKIE_DEVELOPMENT
    }
}

fn session_cookie_name(services: &AuthServices) -> &'static str {
    configured_session_cookie_name(services.production)
}

fn pending_cookie(services: &AuthServices, value: &str, max_age: i64) -> String {
    secure_cookie(
        pending_cookie_name(services),
        value,
        max_age,
        services.production,
    )
}

fn session_cookie(services: &AuthServices, value: &str, max_age: i64) -> String {
    secure_cookie(
        session_cookie_name(services),
        value,
        max_age,
        services.production,
    )
}

fn secure_cookie(name: &str, value: &str, max_age: i64, production: bool) -> String {
    format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
        if production { "; Secure" } else { "" }
    )
}

fn clear_cookie(name: &str, production: bool) -> String {
    secure_cookie(name, "", 0, production)
}
