use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{types::Json, PgPool};
use uuid::Uuid;

use crate::tenancy::{UserId, WorkspaceId};

#[derive(Debug, thiserror::Error)]
pub enum EntitlementError {
    #[error("entitlement record already exists")]
    Conflict,
    #[error("invalid entitlement value")]
    InvalidValue,
    #[error("entitlement database operation failed")]
    Database(#[source] sqlx::Error),
}

impl EntitlementError {
    fn database(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .is_some_and(|database_error| database_error.is_unique_violation())
        {
            Self::Conflict
        } else {
            Self::Database(error)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EntitlementValue {
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
}

impl EntitlementValue {
    pub fn from_json(value: Value) -> Result<Self, EntitlementError> {
        match value {
            Value::Bool(value) => Ok(Self::Boolean(value)),
            Value::Number(value) => {
                if let Some(value) = value.as_i64() {
                    Ok(Self::Integer(value))
                } else {
                    value
                        .as_f64()
                        .map(Self::Number)
                        .ok_or(EntitlementError::InvalidValue)
                }
            }
            Value::String(value) => Ok(Self::Text(value)),
            _ => Err(EntitlementError::InvalidValue),
        }
    }

    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(value) => Some(*value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntitlementStatus {
    Inactive,
    Active,
    Grace,
    Expired,
}

impl EntitlementStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Grace => "grace",
            Self::Expired => "expired",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanSummary {
    pub code: String,
    pub name: String,
    pub status: String,
    pub grace_period_days: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EntitlementSnapshot {
    pub plan_code: Option<String>,
    pub status: EntitlementStatus,
    pub ends_at_ms: Option<i64>,
    pub values: BTreeMap<String, EntitlementValue>,
}

#[derive(Debug, Clone)]
pub struct ManualSubscriptionGrant {
    pub subscription_id: Uuid,
    pub workspace_id: WorkspaceId,
    pub plan_code: String,
    pub starts_at_ms: i64,
    pub ends_at_ms: i64,
    pub granted_by: UserId,
    pub now_ms: i64,
}

#[derive(Debug, Clone)]
pub struct NewEntitlementOverride {
    pub override_id: Uuid,
    pub workspace_id: WorkspaceId,
    pub entitlement_key: String,
    pub value: Value,
    pub starts_at_ms: i64,
    pub ends_at_ms: i64,
    pub reason: String,
    pub created_by: UserId,
    pub now_ms: i64,
}

#[derive(Debug, Clone)]
pub struct NewUsageEvent {
    pub event_id: Uuid,
    pub workspace_id: WorkspaceId,
    pub event_type: String,
    pub quantity: i64,
    pub idempotency_key: String,
    pub occurred_at_ms: i64,
}

#[derive(Clone)]
pub struct EntitlementRepository {
    pool: PgPool,
}

impl EntitlementRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn find_plan(&self, code: &str) -> Result<Option<PlanSummary>, EntitlementError> {
        let row = sqlx::query_as::<_, (String, String, String, i32)>(
            "SELECT code, name, status, grace_period_days FROM plans WHERE code = $1",
        )
        .bind(code)
        .fetch_optional(&self.pool)
        .await
        .map_err(EntitlementError::database)?;
        Ok(row.map(|row| PlanSummary {
            code: row.0,
            name: row.1,
            status: row.2,
            grace_period_days: row.3,
        }))
    }

    pub async fn grant_manual_subscription(
        &self,
        grant: ManualSubscriptionGrant,
    ) -> Result<(), EntitlementError> {
        sqlx::query(
            "INSERT INTO workspace_subscriptions \
             (id, workspace_id, plan_code, source, status, starts_at_ms, ends_at_ms, \
              granted_by, created_at_ms, updated_at_ms) \
             VALUES ($1, $2, $3, 'manual', 'active', $4, $5, $6, $7, $7)",
        )
        .bind(grant.subscription_id)
        .bind(grant.workspace_id.as_uuid())
        .bind(&grant.plan_code)
        .bind(grant.starts_at_ms)
        .bind(grant.ends_at_ms)
        .bind(grant.granted_by.as_uuid())
        .bind(grant.now_ms)
        .execute(&self.pool)
        .await
        .map_err(EntitlementError::database)?;
        Ok(())
    }

    pub async fn add_override(
        &self,
        entitlement_override: NewEntitlementOverride,
    ) -> Result<(), EntitlementError> {
        EntitlementValue::from_json(entitlement_override.value.clone())?;
        sqlx::query(
            "INSERT INTO subscription_overrides \
             (id, workspace_id, entitlement_key, value_json, starts_at_ms, ends_at_ms, \
              reason, created_by, created_at_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(entitlement_override.override_id)
        .bind(entitlement_override.workspace_id.as_uuid())
        .bind(&entitlement_override.entitlement_key)
        .bind(Json(entitlement_override.value))
        .bind(entitlement_override.starts_at_ms)
        .bind(entitlement_override.ends_at_ms)
        .bind(&entitlement_override.reason)
        .bind(entitlement_override.created_by.as_uuid())
        .bind(entitlement_override.now_ms)
        .execute(&self.pool)
        .await
        .map_err(EntitlementError::database)?;
        Ok(())
    }

    pub async fn resolve(
        &self,
        workspace_id: WorkspaceId,
        now_ms: i64,
    ) -> Result<EntitlementSnapshot, EntitlementError> {
        let subscription = sqlx::query_as::<_, (String, String, i64, i32)>(
            "SELECT subscription.plan_code, subscription.status, subscription.ends_at_ms, \
                    plan.grace_period_days \
             FROM workspace_subscriptions subscription \
             JOIN plans plan ON plan.code = subscription.plan_code \
             WHERE subscription.workspace_id = $1 \
               AND subscription.starts_at_ms <= $2 \
               AND subscription.status <> 'cancelled' \
             ORDER BY subscription.starts_at_ms DESC LIMIT 1",
        )
        .bind(workspace_id.as_uuid())
        .bind(now_ms)
        .fetch_optional(&self.pool)
        .await
        .map_err(EntitlementError::database)?;

        let Some((plan_code, stored_status, ends_at_ms, grace_period_days)) = subscription else {
            return Ok(EntitlementSnapshot {
                plan_code: None,
                status: EntitlementStatus::Inactive,
                ends_at_ms: None,
                values: BTreeMap::new(),
            });
        };

        let entitlement_rows = sqlx::query_as::<_, (String, Json<Value>)>(
            "SELECT entitlement_key, value_json FROM plan_entitlements WHERE plan_code = $1",
        )
        .bind(&plan_code)
        .fetch_all(&self.pool)
        .await
        .map_err(EntitlementError::database)?;
        let mut values = entitlement_rows
            .into_iter()
            .map(|(key, Json(value))| Ok((key, EntitlementValue::from_json(value)?)))
            .collect::<Result<BTreeMap<_, _>, EntitlementError>>()?;

        let override_rows = sqlx::query_as::<_, (String, Json<Value>)>(
            "SELECT entitlement_key, value_json FROM subscription_overrides \
             WHERE workspace_id = $1 AND starts_at_ms <= $2 AND ends_at_ms > $2 \
             ORDER BY created_at_ms ASC",
        )
        .bind(workspace_id.as_uuid())
        .bind(now_ms)
        .fetch_all(&self.pool)
        .await
        .map_err(EntitlementError::database)?;
        for (key, Json(value)) in override_rows {
            values.insert(key, EntitlementValue::from_json(value)?);
        }

        let grace_ends_at_ms = ends_at_ms.saturating_add(
            i64::from(grace_period_days)
                .saturating_mul(24)
                .saturating_mul(60)
                .saturating_mul(60)
                .saturating_mul(1_000),
        );
        let status = if stored_status == "expired" || now_ms > grace_ends_at_ms {
            EntitlementStatus::Expired
        } else if stored_status == "grace" || now_ms > ends_at_ms {
            EntitlementStatus::Grace
        } else {
            EntitlementStatus::Active
        };

        Ok(EntitlementSnapshot {
            plan_code: Some(plan_code),
            status,
            ends_at_ms: Some(ends_at_ms),
            values,
        })
    }

    pub async fn record_usage(&self, usage: NewUsageEvent) -> Result<bool, EntitlementError> {
        let result = sqlx::query(
            "INSERT INTO usage_events \
             (id, workspace_id, event_type, quantity, idempotency_key, occurred_at_ms, created_at_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $6) \
             ON CONFLICT (workspace_id, idempotency_key) DO NOTHING",
        )
        .bind(usage.event_id)
        .bind(usage.workspace_id.as_uuid())
        .bind(&usage.event_type)
        .bind(usage.quantity)
        .bind(&usage.idempotency_key)
        .bind(usage.occurred_at_ms)
        .execute(&self.pool)
        .await
        .map_err(EntitlementError::database)?;
        Ok(result.rows_affected() == 1)
    }
}
