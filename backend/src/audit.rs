use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{types::Json, PgPool};
use uuid::Uuid;

use crate::tenancy::{UserId, WorkspaceId};

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("invalid stored audit outcome: {0}")]
    InvalidStoredOutcome(String),
    #[error("audit database operation failed")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    Success,
    Denied,
    Failure,
}

impl AuditOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Denied => "denied",
            Self::Failure => "failure",
        }
    }

    fn from_database(value: &str) -> Result<Self, AuditError> {
        match value {
            "success" => Ok(Self::Success),
            "denied" => Ok(Self::Denied),
            "failure" => Ok(Self::Failure),
            _ => Err(AuditError::InvalidStoredOutcome(value.to_string())),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewAuditEvent {
    pub event_id: Uuid,
    pub actor_user_id: Option<UserId>,
    pub workspace_id: Option<WorkspaceId>,
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    pub outcome: AuditOutcome,
    pub reason: Option<String>,
    pub request_id: Option<String>,
    pub metadata: BTreeMap<String, Value>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AuditEvent {
    pub id: Uuid,
    pub actor_user_id: Option<UserId>,
    pub workspace_id: Option<WorkspaceId>,
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    pub outcome: AuditOutcome,
    pub reason: Option<String>,
    pub request_id: Option<String>,
    pub metadata: BTreeMap<String, Value>,
    pub created_at_ms: i64,
}

#[derive(Clone)]
pub struct AuditRepository {
    pool: PgPool,
}

impl AuditRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn append(&self, event: NewAuditEvent) -> Result<(), AuditError> {
        sqlx::query(
            "INSERT INTO audit_events \
             (id, actor_user_id, workspace_id, action, target_type, target_id, outcome, \
              reason, request_id, metadata_json, created_at_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(event.event_id)
        .bind(event.actor_user_id.map(UserId::as_uuid))
        .bind(event.workspace_id.map(WorkspaceId::as_uuid))
        .bind(&event.action)
        .bind(&event.target_type)
        .bind(event.target_id.as_deref())
        .bind(event.outcome.as_str())
        .bind(event.reason.as_deref())
        .bind(event.request_id.as_deref())
        .bind(Json(event.metadata))
        .bind(event.created_at_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_for_workspace(
        &self,
        workspace_id: WorkspaceId,
        limit: u32,
    ) -> Result<Vec<AuditEvent>, AuditError> {
        type AuditRow = (
            Uuid,
            Option<Uuid>,
            Option<Uuid>,
            String,
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            Json<BTreeMap<String, Value>>,
            i64,
        );
        let rows = sqlx::query_as::<_, AuditRow>(
            "SELECT id, actor_user_id, workspace_id, action, target_type, target_id, \
                    outcome, reason, request_id, metadata_json, created_at_ms \
             FROM audit_events WHERE workspace_id = $1 \
             ORDER BY created_at_ms DESC, id DESC LIMIT $2",
        )
        .bind(workspace_id.as_uuid())
        .bind(i64::from(limit.clamp(1, 200)))
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(AuditEvent {
                    id: row.0,
                    actor_user_id: row.1.map(UserId::from_uuid),
                    workspace_id: row.2.map(WorkspaceId::from_uuid),
                    action: row.3,
                    target_type: row.4,
                    target_id: row.5,
                    outcome: AuditOutcome::from_database(&row.6)?,
                    reason: row.7,
                    request_id: row.8,
                    metadata: row.9 .0,
                    created_at_ms: row.10,
                })
            })
            .collect()
    }
}
