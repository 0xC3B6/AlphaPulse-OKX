use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};
use chrono::Utc;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    authorization::{
        AuthenticatedUser, AuthorizationContext, QuotaSnapshot, QuotaUsage, UserPreferences,
        WorkspaceAccess,
    },
    config::{AppConfig, AppEnvironment},
    control_plane::{PlatformRole, UserStatus, WorkspaceStatus},
    entitlements::{EntitlementRepository, EntitlementValue},
    http::errors::{ApiError, ApiErrorCode, REQUEST_ID_HEADER},
    session::{session_cookie_name, SessionError, SessionPolicy, SessionStore},
    tenancy::{MembershipRole, WorkspaceContext},
};

const CSRF_HEADER: &str = "x-csrf-token";

#[derive(Clone, PartialEq, Eq)]
pub struct RequestMetadata {
    pub request_id: String,
    pub csrf_token: String,
    pub session_created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountSecurity {
    pub username: Option<String>,
    pub password_change_required: bool,
    pub email: Option<String>,
    pub email_verified: bool,
}

impl std::fmt::Debug for RequestMetadata {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RequestMetadata")
            .field("request_id", &self.request_id)
            .field("csrf_token", &"[REDACTED]")
            .field("session_created_at_ms", &self.session_created_at_ms)
            .finish()
    }
}

#[derive(Clone)]
pub struct RequestAuthServices {
    pool: PgPool,
    sessions: SessionStore,
    production: bool,
}

impl RequestAuthServices {
    pub fn new(pool: PgPool, redis: redis::Client, config: &AppConfig) -> Self {
        Self {
            pool,
            sessions: SessionStore::new(
                redis,
                "ap:auth",
                SessionPolicy {
                    idle_timeout_ms: config.session_idle_timeout_ms,
                    absolute_timeout_ms: config.session_absolute_timeout_ms,
                },
            ),
            production: config.environment == AppEnvironment::Production,
        }
    }

    async fn load_authorization(
        &self,
        user_id: crate::tenancy::UserId,
        workspace_id: crate::tenancy::WorkspaceId,
        now_ms: i64,
        request_id: &str,
    ) -> Result<AuthorizationContext, ApiError> {
        type ContextRow = (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let row = sqlx::query_as::<_, ContextRow>(
            "SELECT users.display_name, users.status, users.suspended_reason, \
                    COALESCE(contact_email.email, identity.email), \
                    workspaces.name, workspaces.status, workspaces.suspended_reason, \
                    memberships.role, memberships.status, preferences.locale, \
                    preferences.theme, preferences.timezone \
             FROM users \
             CROSS JOIN workspaces \
             LEFT JOIN LATERAL ( \
                 SELECT email FROM identities WHERE identities.user_id = users.id \
                 ORDER BY last_login_at_ms DESC NULLS LAST, created_at_ms DESC LIMIT 1 \
             ) identity ON TRUE \
             LEFT JOIN user_contact_emails contact_email ON contact_email.user_id = users.id \
             LEFT JOIN memberships ON memberships.user_id = users.id \
                 AND memberships.workspace_id = workspaces.id \
             LEFT JOIN user_preferences preferences ON preferences.user_id = users.id \
             WHERE users.id = $1 AND workspaces.id = $2",
        )
        .bind(user_id.as_uuid())
        .bind(workspace_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| upstream_error(request_id))?
        .ok_or_else(|| ApiError::new(ApiErrorCode::AuthRequired, request_id))?;

        let user_status =
            UserStatus::from_database(&row.1).map_err(|_| upstream_error(request_id))?;
        if user_status == UserStatus::Suspended {
            let mut error = ApiError::new(ApiErrorCode::AccountSuspended, request_id);
            if let Some(reason) = &row.2 {
                error = error.with_detail("reason", reason.clone());
            }
            return Err(error);
        }
        if user_status != UserStatus::Active {
            return Err(ApiError::new(ApiErrorCode::AuthRequired, request_id));
        }
        let workspace_status =
            WorkspaceStatus::from_database(&row.5).map_err(|_| upstream_error(request_id))?;
        if workspace_status == WorkspaceStatus::Deleted {
            return Err(ApiError::new(ApiErrorCode::WorkspaceForbidden, request_id));
        }
        let membership_role = match (row.7.as_deref(), row.8.as_deref()) {
            (Some(role), Some("active")) => Some(
                MembershipRole::from_database(role).ok_or_else(|| upstream_error(request_id))?,
            ),
            _ => None,
        };
        let platform_roles = sqlx::query_scalar::<_, String>(
            "SELECT role FROM platform_roles WHERE user_id = $1 ORDER BY role",
        )
        .bind(user_id.as_uuid())
        .fetch_all(&self.pool)
        .await
        .map_err(|_| upstream_error(request_id))?
        .into_iter()
        .map(|role| PlatformRole::from_database(&role).map_err(|_| upstream_error(request_id)))
        .collect::<Result<Vec<_>, _>>()?;
        if membership_role.is_none() && platform_roles.is_empty() {
            return Err(ApiError::new(ApiErrorCode::WorkspaceForbidden, request_id));
        }

        let entitlements = EntitlementRepository::new(self.pool.clone())
            .resolve(workspace_id, now_ms)
            .await
            .map_err(|_| upstream_error(request_id))?;
        let max_active_strategies = if membership_role.is_some() {
            let mut transaction = self
                .pool
                .begin()
                .await
                .map_err(|_| upstream_error(request_id))?;
            sqlx::query("SELECT set_config('app.workspace_id', $1, true)")
                .bind(workspace_id.to_string())
                .execute(&mut *transaction)
                .await
                .map_err(|_| upstream_error(request_id))?;
            let used = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM strategy_runs \
                 WHERE workspace_id = $1 AND status = 'running'",
            )
            .bind(workspace_id.as_uuid())
            .fetch_one(&mut *transaction)
            .await
            .map_err(|_| upstream_error(request_id))?;
            transaction
                .commit()
                .await
                .map_err(|_| upstream_error(request_id))?;
            entitlements
                .values
                .get("max_active_strategies")
                .and_then(EntitlementValue::as_i64)
                .map(|limit| {
                    let limit = limit.max(0);
                    QuotaUsage {
                        limit,
                        used,
                        remaining: limit.saturating_sub(used).max(0),
                    }
                })
        } else {
            None
        };

        Ok(AuthorizationContext {
            user: AuthenticatedUser {
                id: user_id,
                display_name: row.0,
                email: row.3.unwrap_or_default(),
                status: user_status,
                suspended_reason: row.2,
            },
            workspace: WorkspaceAccess {
                id: workspace_id,
                name: row.4,
                status: workspace_status,
                suspended_reason: row.6,
                membership_role,
            },
            preferences: UserPreferences {
                locale: row.9.unwrap_or_else(|| "zh".to_string()),
                theme: row.10.unwrap_or_else(|| "system".to_string()),
                timezone: row.11.unwrap_or_else(|| "Asia/Shanghai".to_string()),
            },
            platform_roles,
            entitlements,
            quotas: QuotaSnapshot {
                max_active_strategies,
            },
        })
    }

    pub async fn load_account_security(
        &self,
        user_id: crate::tenancy::UserId,
        request_id: &str,
    ) -> Result<AccountSecurity, ApiError> {
        let credentials = sqlx::query_as::<_, (String, bool)>(
            "SELECT username, must_change_password FROM local_credentials WHERE user_id = $1",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| upstream_error(request_id))?;
        let contact = sqlx::query_as::<_, (String, bool)>(
            "SELECT email, verified FROM user_contact_emails WHERE user_id = $1",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| upstream_error(request_id))?;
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
}

pub async fn authenticate_request(
    State(services): State<Arc<RequestAuthServices>>,
    mut request: Request,
    next: Next,
) -> Response {
    let request_id = resolve_request_id(request.headers());
    let Some(session_token) =
        cookie_value(request.headers(), session_cookie_name(services.production))
    else {
        return ApiError::new(ApiErrorCode::AuthRequired, request_id).into_response();
    };
    let require_csrf = requires_csrf(request.method());
    let csrf_header = request
        .headers()
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok());
    let now_ms = Utc::now().timestamp_millis();
    let session = match services
        .sessions
        .authenticate(&session_token, csrf_header, require_csrf, now_ms)
        .await
    {
        Ok(session) => session,
        Err(SessionError::NotFound | SessionError::Expired) => {
            return ApiError::new(ApiErrorCode::AuthRequired, request_id).into_response();
        }
        Err(SessionError::CsrfMismatch) => {
            return ApiError::new(ApiErrorCode::CapabilityForbidden, request_id)
                .with_detail("security_check", "csrf")
                .into_response();
        }
        Err(SessionError::Backend(_)) => return upstream_error(&request_id).into_response(),
    };
    let authorization = match services
        .load_authorization(session.user_id, session.workspace_id, now_ms, &request_id)
        .await
    {
        Ok(context) => context,
        Err(error) => return error.into_response(),
    };
    let csrf_token = services.sessions.csrf_token(&session_token);
    request.extensions_mut().insert(authorization.user.clone());
    request.extensions_mut().insert(authorization.clone());
    request.extensions_mut().insert(RequestMetadata {
        request_id: request_id.clone(),
        csrf_token,
        session_created_at_ms: session.created_at_ms,
    });
    if let Some(role) = authorization.workspace.membership_role {
        request.extensions_mut().insert(WorkspaceContext::new(
            authorization.user.id,
            authorization.workspace.id,
            role,
        ));
    }
    let mut response = next.run(request).await;
    if let Ok(value) = request_id.parse() {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    response
}

pub fn resolve_request_id(headers: &HeaderMap) -> String {
    headers
        .get(&REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 128
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string())
}

fn requires_csrf(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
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

fn upstream_error(request_id: &str) -> ApiError {
    ApiError::new(ApiErrorCode::UpstreamUnavailable, request_id)
}
