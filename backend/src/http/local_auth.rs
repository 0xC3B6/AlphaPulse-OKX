use std::sync::Arc;

use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{Extension, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    audit::{AuditOutcome, AuditRepository, NewAuditEvent},
    authorization::AuthorizationContext,
    config::{AppConfig, AppEnvironment},
    control_plane::{InvitationCode, InvitationTokenDigest},
    http::middleware::{
        authenticate_request, resolve_request_id, AccountSecurity, RequestAuthServices,
        RequestMetadata,
    },
    session::{session_cookie_name as configured_session_cookie_name, SessionPolicy, SessionStore},
    tenancy::{UserId, WorkspaceId},
};

const ADMIN_USERNAME: &str = "admin";
const LEGACY_USER_ID: &str = "00000000-0000-4000-8000-000000000001";
const LEGACY_WORKSPACE_ID: &str = "00000000-0000-4000-8000-000000000002";

#[derive(Clone)]
pub struct LocalAuthServices {
    pool: PgPool,
    sessions: SessionStore,
    audit: AuditRepository,
    production: bool,
    beta_entitlement_days: i64,
    session_max_age_secs: i64,
}

impl LocalAuthServices {
    pub fn new(pool: PgPool, redis: redis::Client, config: &AppConfig) -> Self {
        let production = config.environment == AppEnvironment::Production;
        Self {
            pool: pool.clone(),
            sessions: SessionStore::new(
                redis,
                "ap:auth",
                SessionPolicy {
                    idle_timeout_ms: config.session_idle_timeout_ms,
                    absolute_timeout_ms: config.session_absolute_timeout_ms,
                },
            ),
            audit: AuditRepository::new(pool),
            production,
            beta_entitlement_days: config.beta_entitlement_days,
            session_max_age_secs: config.session_absolute_timeout_ms / 1_000,
        }
    }

    pub async fn ensure_bootstrap_admin(&self, password: &str) -> Result<(), LocalAuthError> {
        validate_password(password)?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM local_credentials WHERE lower(username) = lower($1))",
        )
        .bind(ADMIN_USERNAME)
        .fetch_one(&self.pool)
        .await?;
        if exists {
            return Ok(());
        }

        let password_hash = hash_password(password)?;
        let now_ms = Utc::now().timestamp_millis();
        let user_id = UserId::new();
        let legacy_user_id =
            Uuid::parse_str(LEGACY_USER_ID).map_err(|_| LocalAuthError::Internal)?;
        let legacy_workspace_id = WorkspaceId::from_uuid(
            Uuid::parse_str(LEGACY_WORKSPACE_ID).map_err(|_| LocalAuthError::Internal)?,
        );
        let mut transaction = self.pool.begin().await?;
        let owner = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT memberships.user_id, users.status FROM memberships \
             JOIN users ON users.id = memberships.user_id \
             WHERE memberships.workspace_id = $1 AND memberships.role = 'owner' \
               AND memberships.status = 'active' FOR UPDATE",
        )
        .bind(legacy_workspace_id.as_uuid())
        .fetch_optional(&mut *transaction)
        .await?;
        let workspace_id = if owner == Some((legacy_user_id, "pending_claim".to_string())) {
            sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
                .bind(legacy_workspace_id.as_uuid())
                .bind(legacy_user_id)
                .execute(&mut *transaction)
                .await?;
            legacy_workspace_id
        } else {
            let workspace_id = WorkspaceId::new();
            sqlx::query(
                "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) \
                 VALUES ($1, 'personal', 'active', 'Admin Workspace', $2, $2)",
            )
            .bind(workspace_id.as_uuid())
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
            workspace_id
        };
        insert_local_user(
            &mut transaction,
            NewLocalUser {
                user_id,
                workspace_id,
                username: ADMIN_USERNAME,
                password_hash: &password_hash,
                must_change_password: true,
                grant_platform_admin: true,
                now_ms,
                beta_entitlement_days: self.beta_entitlement_days,
            },
        )
        .await?;
        transaction.commit().await?;
        self.audit
            .append(NewAuditEvent {
                event_id: Uuid::new_v4(),
                actor_user_id: Some(user_id),
                workspace_id: Some(workspace_id),
                action: "auth.bootstrap_admin.created".to_string(),
                target_type: "local_credential".to_string(),
                target_id: Some(ADMIN_USERNAME.to_string()),
                outcome: AuditOutcome::Success,
                reason: None,
                request_id: None,
                metadata: Default::default(),
                created_at_ms: now_ms,
            })
            .await
            .map_err(|_| LocalAuthError::Internal)?;
        Ok(())
    }

    async fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<LoginContext, LocalAuthError> {
        let username = normalize_username(username)?;
        let row = sqlx::query_as::<_, (Uuid, Uuid, String, String, String)>(
            "SELECT users.id, memberships.workspace_id, local_credentials.password_hash, \
                    users.status, workspaces.status \
             FROM local_credentials \
             JOIN users ON users.id = local_credentials.user_id \
             JOIN memberships ON memberships.user_id = users.id \
                AND memberships.role = 'owner' AND memberships.status = 'active' \
             JOIN workspaces ON workspaces.id = memberships.workspace_id \
             WHERE lower(local_credentials.username) = lower($1) LIMIT 1",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await?;
        let Some((user_id, workspace_id, password_hash, user_status, workspace_status)) = row
        else {
            return Err(LocalAuthError::InvalidCredentials);
        };
        if !verify_password(&password_hash, password) {
            return Err(LocalAuthError::InvalidCredentials);
        }
        if user_status != "active" || workspace_status != "active" {
            return Err(LocalAuthError::AccountUnavailable);
        }
        sqlx::query("UPDATE local_credentials SET last_login_at_ms = $2, updated_at_ms = $2 WHERE user_id = $1")
            .bind(user_id)
            .bind(Utc::now().timestamp_millis())
            .execute(&self.pool)
            .await?;
        Ok(LoginContext {
            user_id: user_id.into(),
            workspace_id: workspace_id.into(),
        })
    }

    async fn register(
        &self,
        request: RegisterRequest,
        request_id: &str,
    ) -> Result<LoginContext, LocalAuthError> {
        let invitation_code = InvitationCode::parse(&request.invitation_code)
            .map_err(|_| LocalAuthError::InvalidInvitation)?;
        let username = normalize_username(&request.username)?;
        validate_password(&request.password)?;
        let password_hash = hash_password(&request.password)?;
        let now_ms = Utc::now().timestamp_millis();
        let digest = InvitationTokenDigest::from_invitation_code(&invitation_code);
        let mut transaction = self.pool.begin().await?;
        let invitation = sqlx::query_as::<_, (Uuid, String, i64, Option<Uuid>, bool)>(
            "SELECT id, status, expires_at_ms, claim_workspace_id, grant_platform_admin \
             FROM invitations WHERE token_hash = $1 FOR UPDATE",
        )
        .bind(digest.as_bytes().as_slice())
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or(LocalAuthError::InvalidInvitation)?;
        if invitation.1 != "pending" || invitation.2 <= now_ms {
            return Err(LocalAuthError::InvalidInvitation);
        }
        let user_id = UserId::new();
        let workspace_id = invitation.3.map(WorkspaceId::from_uuid).unwrap_or_default();
        if invitation.3.is_some() {
            claim_legacy_workspace(&mut transaction, workspace_id).await?;
        } else {
            sqlx::query(
                "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) \
                 VALUES ($1, 'personal', 'active', $2, $3, $3)",
            )
            .bind(workspace_id.as_uuid())
            .bind(format!("{username} Workspace"))
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
        }
        insert_local_user(
            &mut transaction,
            NewLocalUser {
                user_id,
                workspace_id,
                username: &username,
                password_hash: &password_hash,
                must_change_password: false,
                grant_platform_admin: invitation.4,
                now_ms,
                beta_entitlement_days: self.beta_entitlement_days,
            },
        )
        .await?;
        sqlx::query(
            "UPDATE invitations SET status = 'accepted', accepted_by = $2, consumed_at_ms = $3 \
             WHERE id = $1",
        )
        .bind(invitation.0)
        .bind(user_id.as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events \
             (id, actor_user_id, workspace_id, action, target_type, target_id, outcome, \
              request_id, metadata_json, created_at_ms) \
             VALUES ($1, $2, $3, 'auth.invitation.register', 'invitation', $4, 'success', \
                     $5, '{}'::JSONB, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(user_id.as_uuid())
        .bind(workspace_id.as_uuid())
        .bind(invitation.0.to_string())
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

    async fn account_security(&self, user_id: UserId) -> Result<AccountSecurity, LocalAuthError> {
        let credentials = sqlx::query_as::<_, (String, bool)>(
            "SELECT username, must_change_password FROM local_credentials WHERE user_id = $1",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&self.pool)
        .await?;
        let contact = sqlx::query_as::<_, (String, bool)>(
            "SELECT email, verified FROM user_contact_emails WHERE user_id = $1",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&self.pool)
        .await?;
        let (email, email_verified) = contact
            .map(|(email, verified)| (Some(email), verified))
            .unwrap_or((None, false));
        Ok(AccountSecurity {
            username: credentials.as_ref().map(|(username, _)| username.clone()),
            password_change_required: credentials.as_ref().is_some_and(|(_, required)| *required),
            email,
            email_verified,
        })
    }

    async fn change_password(
        &self,
        user_id: UserId,
        request: ChangePasswordRequest,
        request_id: &str,
    ) -> Result<(), LocalAuthError> {
        validate_password(&request.new_password)?;
        let current = sqlx::query_scalar::<_, String>(
            "SELECT password_hash FROM local_credentials WHERE user_id = $1",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(LocalAuthError::PasswordUnavailable)?;
        if !verify_password(&current, &request.current_password) {
            return Err(LocalAuthError::InvalidCredentials);
        }
        let password_hash = hash_password(&request.new_password)?;
        let now_ms = Utc::now().timestamp_millis();
        sqlx::query(
            "UPDATE local_credentials SET password_hash = $2, must_change_password = FALSE, \
             password_changed_at_ms = $3, updated_at_ms = $3 WHERE user_id = $1",
        )
        .bind(user_id.as_uuid())
        .bind(password_hash)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        self.audit
            .append(NewAuditEvent {
                event_id: Uuid::new_v4(),
                actor_user_id: Some(user_id),
                workspace_id: None,
                action: "account.password.changed".to_string(),
                target_type: "local_credential".to_string(),
                target_id: None,
                outcome: AuditOutcome::Success,
                reason: None,
                request_id: Some(request_id.to_string()),
                metadata: Default::default(),
                created_at_ms: now_ms,
            })
            .await
            .map_err(|_| LocalAuthError::Internal)?;
        Ok(())
    }

    async fn bind_email(
        &self,
        user_id: UserId,
        email: &str,
        request_id: &str,
    ) -> Result<(), LocalAuthError> {
        let email = normalize_email(email)?;
        let now_ms = Utc::now().timestamp_millis();
        sqlx::query(
            "INSERT INTO user_contact_emails (user_id, email, verified, bound_at_ms, updated_at_ms) \
             VALUES ($1, $2, FALSE, $3, $3) \
             ON CONFLICT (user_id) DO UPDATE SET email = EXCLUDED.email, verified = FALSE, \
                 bound_at_ms = EXCLUDED.bound_at_ms, updated_at_ms = EXCLUDED.updated_at_ms",
        )
        .bind(user_id.as_uuid())
        .bind(email)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        self.audit
            .append(NewAuditEvent {
                event_id: Uuid::new_v4(),
                actor_user_id: Some(user_id),
                workspace_id: None,
                action: "account.email.bound_unverified".to_string(),
                target_type: "contact_email".to_string(),
                target_id: None,
                outcome: AuditOutcome::Success,
                reason: None,
                request_id: Some(request_id.to_string()),
                metadata: Default::default(),
                created_at_ms: now_ms,
            })
            .await
            .map_err(|_| LocalAuthError::Internal)?;
        Ok(())
    }
}

pub fn router(services: Arc<LocalAuthServices>, requests: Arc<RequestAuthServices>) -> Router {
    let public = Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/register", post(register))
        .route("/api/auth/logout", post(logout))
        .with_state(services.clone());
    let protected = Router::new()
        .route("/api/account/security", get(account_security))
        .route("/api/account/password", put(change_password))
        .route("/api/account/email", put(bind_email))
        .with_state(services)
        .route_layer(from_fn_with_state(requests, authenticate_request));
    public.merge(protected)
}

#[derive(Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct RegisterRequest {
    invitation_code: String,
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize)]
struct BindEmailRequest {
    email: String,
}

#[derive(Serialize)]
struct LoginResponse {
    account_security: AccountSecurity,
}

async fn login(
    State(services): State<Arc<LocalAuthServices>>,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Response, LocalAuthError> {
    let request_id = resolve_request_id(&headers);
    let context = services
        .authenticate(&request.username, &request.password)
        .await?;
    let now_ms = Utc::now().timestamp_millis();
    let credentials = services
        .sessions
        .create(context.user_id, context.workspace_id, now_ms)
        .await?;
    let security = services.account_security(context.user_id).await?;
    services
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
        .map_err(|_| LocalAuthError::Internal)?;
    Ok(response_with_cookie(
        Json(LoginResponse {
            account_security: security,
        })
        .into_response(),
        session_cookie(&services, &credentials.session_token),
    ))
}

async fn register(
    State(services): State<Arc<LocalAuthServices>>,
    headers: HeaderMap,
    Json(request): Json<RegisterRequest>,
) -> Result<Response, LocalAuthError> {
    let request_id = resolve_request_id(&headers);
    let context = services.register(request, &request_id).await?;
    let now_ms = Utc::now().timestamp_millis();
    let credentials = services
        .sessions
        .create(context.user_id, context.workspace_id, now_ms)
        .await?;
    let security = services.account_security(context.user_id).await?;
    Ok(response_with_cookie(
        (
            StatusCode::CREATED,
            Json(LoginResponse {
                account_security: security,
            }),
        )
            .into_response(),
        session_cookie(&services, &credentials.session_token),
    ))
}

async fn logout(
    State(services): State<Arc<LocalAuthServices>>,
    headers: HeaderMap,
) -> Result<Response, LocalAuthError> {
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
        let _ = services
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
            .await;
    }
    Ok(response_with_cookie(
        StatusCode::NO_CONTENT.into_response(),
        clear_session_cookie(&services),
    ))
}

async fn account_security(
    State(services): State<Arc<LocalAuthServices>>,
    Extension(context): Extension<AuthorizationContext>,
) -> Result<Json<AccountSecurity>, LocalAuthError> {
    Ok(Json(services.account_security(context.user.id).await?))
}

async fn change_password(
    State(services): State<Arc<LocalAuthServices>>,
    Extension(context): Extension<AuthorizationContext>,
    Extension(metadata): Extension<RequestMetadata>,
    Json(request): Json<ChangePasswordRequest>,
) -> Result<Response, LocalAuthError> {
    // The request middleware has already checked both the session cookie and
    // CSRF token before this handler runs. Revoke every existing session only
    // after the current password has been verified, then issue one fresh
    // session for the browser that completed the change.
    services
        .change_password(context.user.id, request, &metadata.request_id)
        .await?;
    services.sessions.revoke_all(context.user.id).await?;
    let credentials = services
        .sessions
        .create(
            context.user.id,
            context.workspace.id,
            Utc::now().timestamp_millis(),
        )
        .await?;
    let security = services.account_security(context.user.id).await?;
    Ok(response_with_cookie(
        Json(security).into_response(),
        session_cookie(&services, &credentials.session_token),
    ))
}

async fn bind_email(
    State(services): State<Arc<LocalAuthServices>>,
    Extension(context): Extension<AuthorizationContext>,
    Extension(metadata): Extension<RequestMetadata>,
    Json(request): Json<BindEmailRequest>,
) -> Result<Json<AccountSecurity>, LocalAuthError> {
    services
        .bind_email(context.user.id, &request.email, &metadata.request_id)
        .await?;
    Ok(Json(services.account_security(context.user.id).await?))
}

async fn claim_legacy_workspace(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace_id: WorkspaceId,
) -> Result<(), LocalAuthError> {
    let legacy_user_id = Uuid::parse_str(LEGACY_USER_ID).map_err(|_| LocalAuthError::Internal)?;
    let owner = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT memberships.user_id, users.status FROM memberships \
         JOIN users ON users.id = memberships.user_id \
         WHERE memberships.workspace_id = $1 AND memberships.role = 'owner' \
           AND memberships.status = 'active' FOR UPDATE",
    )
    .bind(workspace_id.as_uuid())
    .fetch_optional(&mut **transaction)
    .await?;
    if owner != Some((legacy_user_id, "pending_claim".to_string())) {
        return Err(LocalAuthError::WorkspaceAlreadyClaimed);
    }
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
        .bind(workspace_id.as_uuid())
        .bind(legacy_user_id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

async fn insert_local_user(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: NewLocalUser<'_>,
) -> Result<(), LocalAuthError> {
    let NewLocalUser {
        user_id,
        workspace_id,
        username,
        password_hash,
        must_change_password,
        grant_platform_admin,
        now_ms,
        beta_entitlement_days,
    } = user;
    sqlx::query(
        "INSERT INTO users (id, status, display_name, default_locale, created_at_ms, updated_at_ms) \
         VALUES ($1, 'active', $2, 'zh', $3, $3)",
    )
    .bind(user_id.as_uuid())
    .bind(username)
    .bind(now_ms)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO local_credentials \
         (user_id, username, password_hash, must_change_password, created_at_ms, updated_at_ms) \
         VALUES ($1, $2, $3, $4, $5, $5)",
    )
    .bind(user_id.as_uuid())
    .bind(username)
    .bind(password_hash)
    .bind(must_change_password)
    .bind(now_ms)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO user_preferences (user_id, locale, updated_at_ms) VALUES ($1, 'zh', $2)",
    )
    .bind(user_id.as_uuid())
    .bind(now_ms)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO user_notification_preferences (user_id, updated_at_ms) VALUES ($1, $2)",
    )
    .bind(user_id.as_uuid())
    .bind(now_ms)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO memberships \
         (workspace_id, user_id, role, status, created_at_ms, updated_at_ms) \
         VALUES ($1, $2, 'owner', 'active', $3, $3)",
    )
    .bind(workspace_id.as_uuid())
    .bind(user_id.as_uuid())
    .bind(now_ms)
    .execute(&mut **transaction)
    .await?;
    if grant_platform_admin {
        sqlx::query(
            "INSERT INTO platform_roles (user_id, role, granted_by, granted_at_ms) \
             VALUES ($1, 'platform_admin', $1, $2)",
        )
        .bind(user_id.as_uuid())
        .bind(now_ms)
        .execute(&mut **transaction)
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
         SELECT $1, $2, 'beta', 'manual', 'active', $3, $4, $5, $3, $3 \
         WHERE NOT EXISTS (SELECT 1 FROM workspace_subscriptions \
                           WHERE workspace_id = $2 AND status IN ('active', 'grace'))",
    )
    .bind(Uuid::new_v4())
    .bind(workspace_id.as_uuid())
    .bind(now_ms)
    .bind(ends_at_ms)
    .bind(user_id.as_uuid())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

struct NewLocalUser<'a> {
    user_id: UserId,
    workspace_id: WorkspaceId,
    username: &'a str,
    password_hash: &'a str,
    must_change_password: bool,
    grant_platform_admin: bool,
    now_ms: i64,
    beta_entitlement_days: i64,
}

#[derive(Debug, Clone, Copy)]
struct LoginContext {
    user_id: UserId,
    workspace_id: WorkspaceId,
}

#[derive(Debug, thiserror::Error)]
pub enum LocalAuthError {
    #[error("authentication is temporarily unavailable")]
    Internal,
    #[error("username or password is incorrect")]
    InvalidCredentials,
    #[error("account is unavailable")]
    AccountUnavailable,
    #[error("invitation is invalid or expired")]
    InvalidInvitation,
    #[error("this workspace has already been claimed")]
    WorkspaceAlreadyClaimed,
    #[error("username must be 3-32 characters using letters, numbers, underscores, or hyphens")]
    InvalidUsername,
    #[error("password must be at least 12 characters")]
    WeakPassword,
    #[error("username is already in use")]
    UsernameTaken,
    #[error("email address is invalid")]
    InvalidEmail,
    #[error("email address is already bound to another account")]
    EmailTaken,
    #[error("this account does not use a local password")]
    PasswordUnavailable,
}

impl From<sqlx::Error> for LocalAuthError {
    fn from(error: sqlx::Error) -> Self {
        match error
            .as_database_error()
            .and_then(|database_error| database_error.constraint())
        {
            Some("local_credentials_username_unique_idx") => Self::UsernameTaken,
            Some("user_contact_emails_unique_idx") => Self::EmailTaken,
            _ => Self::Internal,
        }
    }
}

impl From<crate::session::SessionError> for LocalAuthError {
    fn from(error: crate::session::SessionError) -> Self {
        match error {
            crate::session::SessionError::NotFound
            | crate::session::SessionError::Expired
            | crate::session::SessionError::CsrfMismatch => Self::InvalidCredentials,
            crate::session::SessionError::Backend(_) => Self::Internal,
        }
    }
}

impl IntoResponse for LocalAuthError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidCredentials | Self::AccountUnavailable => StatusCode::UNAUTHORIZED,
            Self::InvalidInvitation => StatusCode::FORBIDDEN,
            Self::WorkspaceAlreadyClaimed | Self::UsernameTaken | Self::EmailTaken => {
                StatusCode::CONFLICT
            }
            Self::InvalidUsername
            | Self::WeakPassword
            | Self::InvalidEmail
            | Self::PasswordUnavailable => StatusCode::BAD_REQUEST,
            Self::Internal => StatusCode::SERVICE_UNAVAILABLE,
        };
        (status, self.to_string()).into_response()
    }
}

fn normalize_username(value: &str) -> Result<String, LocalAuthError> {
    let username = value.trim().to_ascii_lowercase();
    let valid = (3..=32).contains(&username.len())
        && username
            .bytes()
            .enumerate()
            .all(|(index, byte)| match byte {
                b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' => index > 0 || byte.is_ascii_alphabetic(),
                _ => false,
            });
    valid
        .then_some(username)
        .ok_or(LocalAuthError::InvalidUsername)
}

fn validate_password(value: &str) -> Result<(), LocalAuthError> {
    ((12..=128).contains(&value.chars().count()) && !value.trim().is_empty())
        .then_some(())
        .ok_or(LocalAuthError::WeakPassword)
}

fn normalize_email(value: &str) -> Result<String, LocalAuthError> {
    let email = value.trim().to_ascii_lowercase();
    let valid = (3..=254).contains(&email.len())
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && !email.chars().any(char::is_whitespace)
        });
    valid.then_some(email).ok_or(LocalAuthError::InvalidEmail)
}

fn hash_password(password: &str) -> Result<String, LocalAuthError> {
    let salt =
        SaltString::encode_b64(Uuid::new_v4().as_bytes()).map_err(|_| LocalAuthError::Internal)?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| LocalAuthError::Internal)
}

fn verify_password(password_hash: &str, password: &str) -> bool {
    PasswordHash::new(password_hash).ok().is_some_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

fn response_with_cookie(mut response: Response, cookie: String) -> Response {
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

fn session_cookie(services: &LocalAuthServices, value: &str) -> String {
    secure_cookie(
        session_cookie_name(services),
        value,
        services.session_max_age_secs,
        services.production,
    )
}

fn clear_session_cookie(services: &LocalAuthServices) -> String {
    secure_cookie(session_cookie_name(services), "", 0, services.production)
}

fn session_cookie_name(services: &LocalAuthServices) -> &'static str {
    configured_session_cookie_name(services.production)
}

fn secure_cookie(name: &str, value: &str, max_age: i64, production: bool) -> String {
    format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
        if production { "; Secure" } else { "" }
    )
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

#[cfg(test)]
mod tests {
    use super::{
        hash_password, normalize_email, normalize_username, validate_password, verify_password,
    };

    #[test]
    fn local_username_rules_canonicalize_without_accepting_unsafe_identifiers() {
        assert_eq!(
            normalize_username(" Admin_User-1 ").unwrap(),
            "admin_user-1"
        );
        for invalid in ["ad", "1admin", "admin name", "admin@example", "管理员"] {
            assert!(
                normalize_username(invalid).is_err(),
                "{invalid} must be rejected"
            );
        }
    }

    #[test]
    fn local_password_rules_require_a_non_blank_twelve_character_secret() {
        assert!(validate_password("0123456789ab").is_ok());
        assert!(validate_password("0123456789a").is_err());
        assert!(validate_password("            ").is_err());
    }

    #[test]
    fn contact_email_is_normalized_but_remains_a_separate_unverified_record() {
        assert_eq!(
            normalize_email(" Admin@Example.Test ").unwrap(),
            "admin@example.test"
        );
        for invalid in ["admin", "admin@example", "admin @example.test"] {
            assert!(
                normalize_email(invalid).is_err(),
                "{invalid} must be rejected"
            );
        }
    }

    #[test]
    fn password_hashes_are_argon2_verified_without_preserving_the_plaintext() {
        let hash = hash_password("a-strong-local-password").unwrap();
        assert_ne!(hash, "a-strong-local-password");
        assert!(verify_password(&hash, "a-strong-local-password"));
        assert!(!verify_password(&hash, "wrong-password"));
    }
}
