use std::sync::Arc;

use axum::{
    extract::{Extension, State},
    http::StatusCode,
    middleware::from_fn_with_state,
    routing::get,
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    authorization::{AuthorizationContext, Capability},
    control_plane::{InvitationCode, InvitationTokenDigest},
    http::{
        errors::{ApiError, ApiErrorCode},
        middleware::{authenticate_request, RequestAuthServices, RequestMetadata},
    },
    tenancy::{UserId, WorkspaceId},
};

const DEFAULT_INVITATION_EXPIRY_DAYS: i64 = 7;
const MAX_INVITATION_EXPIRY_DAYS: i64 = 30;
const ADMIN_LIST_LIMIT: i64 = 100;
const MILLIS_PER_DAY: i64 = 24 * 60 * 60 * 1_000;

/// Platform administration deliberately exposes account-directory metadata only.
/// It never queries workspace, paper-trading, password, or contact-email contents.
#[derive(Clone)]
pub struct AdminServices {
    pool: PgPool,
}

impl AdminServices {
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn list_users(&self) -> Result<Vec<AdminUserSummary>, AdminError> {
        type UserRow = (
            Uuid,
            String,
            String,
            i64,
            Option<String>,
            Option<i64>,
            bool,
            bool,
        );
        let rows = sqlx::query_as::<_, UserRow>(
            "SELECT users.id, users.display_name, users.status, users.created_at_ms, \
                    local_credentials.username, local_credentials.last_login_at_ms, \
                    user_contact_emails.user_id IS NOT NULL OR COALESCE(identity.email_bound, FALSE), \
                    COALESCE(user_contact_emails.verified, identity.email_verified, FALSE) \
             FROM users \
             LEFT JOIN local_credentials ON local_credentials.user_id = users.id \
             LEFT JOIN user_contact_emails ON user_contact_emails.user_id = users.id \
             LEFT JOIN LATERAL ( \
                 SELECT TRUE AS email_bound, email_verified FROM identities \
                 WHERE identities.user_id = users.id \
                 ORDER BY last_login_at_ms DESC NULLS LAST, created_at_ms DESC LIMIT 1 \
             ) identity ON TRUE \
             WHERE users.status <> 'pending_claim' \
             ORDER BY users.created_at_ms DESC, users.id DESC LIMIT $1",
        )
        .bind(ADMIN_LIST_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| AdminUserSummary {
                id: row.0,
                display_name: row.1,
                status: row.2,
                created_at_ms: row.3,
                username: row.4,
                last_login_at_ms: row.5,
                email_bound: row.6,
                email_verified: row.7,
            })
            .collect())
    }

    async fn list_invitations(
        &self,
        now_ms: i64,
    ) -> Result<Vec<AdminInvitationSummary>, AdminError> {
        type InvitationRow = (Uuid, String, i64, i64, Option<i64>);
        let rows = sqlx::query_as::<_, InvitationRow>(
            "SELECT id, \
                    CASE WHEN status = 'pending' AND expires_at_ms <= $1 \
                         THEN 'expired' ELSE status END, \
                    expires_at_ms, created_at_ms, consumed_at_ms \
             FROM invitations \
             WHERE claim_workspace_id IS NULL AND grant_platform_admin = FALSE \
             ORDER BY created_at_ms DESC, id DESC LIMIT $2",
        )
        .bind(now_ms)
        .bind(ADMIN_LIST_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| AdminInvitationSummary {
                id: row.0,
                status: row.1,
                expires_at_ms: row.2,
                created_at_ms: row.3,
                consumed_at_ms: row.4,
            })
            .collect())
    }

    async fn create_invitation(
        &self,
        actor_user_id: UserId,
        workspace_id: WorkspaceId,
        request_id: &str,
        expires_in_days: Option<i64>,
    ) -> Result<AdminInvitationCreated, AdminError> {
        let expires_in_days = expires_in_days.unwrap_or(DEFAULT_INVITATION_EXPIRY_DAYS);
        if !(1..=MAX_INVITATION_EXPIRY_DAYS).contains(&expires_in_days) {
            return Err(AdminError::InvalidInvitationExpiry);
        }
        let now_ms = Utc::now().timestamp_millis();
        let expires_at_ms = now_ms.saturating_add(expires_in_days * MILLIS_PER_DAY);

        for _ in 0..3 {
            let code = InvitationCode::generate();
            match self
                .insert_invitation(
                    &code,
                    actor_user_id,
                    workspace_id,
                    request_id,
                    now_ms,
                    expires_at_ms,
                )
                .await
            {
                Ok(invitation) => {
                    return Ok(AdminInvitationCreated {
                        code: code.as_str().to_string(),
                        invitation,
                    });
                }
                Err(AdminError::InvitationCodeCollision) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(AdminError::InvitationCodeCollision)
    }

    async fn insert_invitation(
        &self,
        code: &InvitationCode,
        actor_user_id: UserId,
        workspace_id: WorkspaceId,
        request_id: &str,
        now_ms: i64,
        expires_at_ms: i64,
    ) -> Result<AdminInvitationSummary, AdminError> {
        let invitation_id = Uuid::new_v4();
        let digest = InvitationTokenDigest::from_invitation_code(code);
        let mut transaction = self.pool.begin().await?;
        let insert = sqlx::query(
            "INSERT INTO invitations \
             (id, token_hash, status, created_by, expires_at_ms, created_at_ms, \
              claim_workspace_id, grant_platform_admin) \
             VALUES ($1, $2, 'pending', $3, $4, $5, NULL, FALSE)",
        )
        .bind(invitation_id)
        .bind(digest.as_bytes().as_slice())
        .bind(actor_user_id.as_uuid())
        .bind(expires_at_ms)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await;
        if let Err(error) = insert {
            if error
                .as_database_error()
                .is_some_and(|database_error| database_error.is_unique_violation())
            {
                return Err(AdminError::InvitationCodeCollision);
            }
            return Err(AdminError::Database(error));
        }
        sqlx::query(
            "INSERT INTO audit_events \
             (id, actor_user_id, workspace_id, action, target_type, target_id, outcome, \
              request_id, created_at_ms) \
             VALUES ($1, $2, $3, 'admin.invitation.created', 'invitation', $4, 'success', \
                     $5, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(actor_user_id.as_uuid())
        .bind(workspace_id.as_uuid())
        .bind(invitation_id.to_string())
        .bind(request_id)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(AdminInvitationSummary {
            id: invitation_id,
            status: "pending".to_string(),
            expires_at_ms,
            created_at_ms: now_ms,
            consumed_at_ms: None,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct AdminUserSummary {
    pub id: Uuid,
    pub display_name: String,
    pub status: String,
    pub created_at_ms: i64,
    pub username: Option<String>,
    pub last_login_at_ms: Option<i64>,
    pub email_bound: bool,
    pub email_verified: bool,
}

#[derive(Debug, Serialize)]
pub struct AdminInvitationSummary {
    pub id: Uuid,
    pub status: String,
    pub expires_at_ms: i64,
    pub created_at_ms: i64,
    pub consumed_at_ms: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct AdminInvitationCreated {
    pub code: String,
    pub invitation: AdminInvitationSummary,
}

#[derive(Debug, Deserialize)]
struct CreateInvitationRequest {
    expires_in_days: Option<i64>,
}

pub fn protected_router(services: Arc<AdminServices>, auth: Arc<RequestAuthServices>) -> Router {
    Router::new()
        .route("/api/admin/users", get(list_users))
        .route(
            "/api/admin/invitations",
            get(list_invitations).post(create_invitation),
        )
        .with_state(services)
        .route_layer(from_fn_with_state(auth, authenticate_request))
}

async fn list_users(
    State(services): State<Arc<AdminServices>>,
    Extension(authorization): Extension<AuthorizationContext>,
    Extension(metadata): Extension<RequestMetadata>,
) -> Result<Json<Vec<AdminUserSummary>>, ApiError> {
    authorization
        .authorize(Capability::AdminUsersSuspend, None)
        .map_err(|failure| ApiError::from_authorization(failure, &metadata.request_id))?;
    services
        .list_users()
        .await
        .map(Json)
        .map_err(|error| error.into_api(&metadata.request_id))
}

async fn list_invitations(
    State(services): State<Arc<AdminServices>>,
    Extension(authorization): Extension<AuthorizationContext>,
    Extension(metadata): Extension<RequestMetadata>,
) -> Result<Json<Vec<AdminInvitationSummary>>, ApiError> {
    authorization
        .authorize(Capability::AdminInvitesManage, None)
        .map_err(|failure| ApiError::from_authorization(failure, &metadata.request_id))?;
    services
        .list_invitations(Utc::now().timestamp_millis())
        .await
        .map(Json)
        .map_err(|error| error.into_api(&metadata.request_id))
}

async fn create_invitation(
    State(services): State<Arc<AdminServices>>,
    Extension(authorization): Extension<AuthorizationContext>,
    Extension(metadata): Extension<RequestMetadata>,
    Json(request): Json<CreateInvitationRequest>,
) -> Result<(StatusCode, Json<AdminInvitationCreated>), ApiError> {
    authorization
        .authorize(Capability::AdminInvitesManage, None)
        .map_err(|failure| ApiError::from_authorization(failure, &metadata.request_id))?;
    services
        .create_invitation(
            authorization.user.id,
            authorization.workspace.id,
            &metadata.request_id,
            request.expires_in_days,
        )
        .await
        .map(|created| (StatusCode::CREATED, Json(created)))
        .map_err(|error| error.into_api(&metadata.request_id))
}

#[derive(Debug, thiserror::Error)]
enum AdminError {
    #[error("invitation expiry must be between one and thirty days")]
    InvalidInvitationExpiry,
    #[error("invitation code collision")]
    InvitationCodeCollision,
    #[error("admin database operation failed")]
    Database(#[from] sqlx::Error),
}

impl AdminError {
    fn into_api(self, request_id: &str) -> ApiError {
        match self {
            Self::InvalidInvitationExpiry => {
                ApiError::new(ApiErrorCode::InvalidRequest, request_id)
                    .with_detail("field", "expires_in_days")
            }
            Self::InvitationCodeCollision | Self::Database(_) => {
                ApiError::new(ApiErrorCode::UpstreamUnavailable, request_id)
            }
        }
    }
}
