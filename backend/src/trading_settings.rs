use rust_decimal::{prelude::ToPrimitive, Decimal};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{types::Json, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::tenancy::{MembershipRole, UserId, WorkspaceContext, WorkspaceId};

pub const DEFAULT_INITIAL_BALANCE: f64 = 10_000.0;
pub const DEFAULT_LEVERAGE: f64 = 10.0;
pub const DEFAULT_MAX_OPEN_POSITIONS: u8 = 5;
pub const MIN_LEVERAGE: f64 = 1.0;
pub const MAX_LEVERAGE: f64 = 50.0;
pub const MIN_OPEN_POSITIONS: u8 = 1;
pub const MAX_OPEN_POSITIONS: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TradingSettingsChanges {
    pub initial_balance: f64,
    pub default_leverage: f64,
    pub max_open_positions: u8,
}

impl Default for TradingSettingsChanges {
    fn default() -> Self {
        Self {
            initial_balance: DEFAULT_INITIAL_BALANCE,
            default_leverage: DEFAULT_LEVERAGE,
            max_open_positions: DEFAULT_MAX_OPEN_POSITIONS,
        }
    }
}

impl TradingSettingsChanges {
    pub fn validate(self) -> Result<Self, TradingSettingsError> {
        if !self.initial_balance.is_finite() || self.initial_balance <= 0.0 {
            return Err(TradingSettingsError::InvalidInitialBalance);
        }
        if !self.default_leverage.is_finite()
            || !(MIN_LEVERAGE..=MAX_LEVERAGE).contains(&self.default_leverage)
        {
            return Err(TradingSettingsError::InvalidLeverage);
        }
        if !(MIN_OPEN_POSITIONS..=MAX_OPEN_POSITIONS).contains(&self.max_open_positions) {
            return Err(TradingSettingsError::InvalidMaxOpenPositions);
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTradingSettings {
    pub workspace_id: WorkspaceId,
    pub initial_balance: f64,
    pub default_leverage: f64,
    pub max_open_positions: u8,
    pub initial_balance_locked: bool,
    pub updated_by: Option<UserId>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl WorkspaceTradingSettings {
    pub fn defaults_for(workspace_id: WorkspaceId, now_ms: i64) -> Self {
        let defaults = TradingSettingsChanges::default();
        Self {
            workspace_id,
            initial_balance: defaults.initial_balance,
            default_leverage: defaults.default_leverage,
            max_open_positions: defaults.max_open_positions,
            initial_balance_locked: false,
            updated_by: None,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TradingSettingsError {
    #[error("initial balance must be a positive finite USDT amount")]
    InvalidInitialBalance,
    #[error("default leverage must be between 1x and 50x")]
    InvalidLeverage,
    #[error("maximum open positions must be between 1 and 5")]
    InvalidMaxOpenPositions,
    #[error("initial balance cannot change after trading history exists")]
    InitialBalanceLocked,
    #[error("the current workspace role cannot change trading settings")]
    Forbidden,
    #[error("stored trading settings are invalid")]
    InvalidStoredSettings,
    #[error("trading settings database operation failed")]
    Database(#[from] sqlx::Error),
}

#[derive(Clone)]
pub struct TradingSettingsRepository {
    pool: PgPool,
}

impl TradingSettingsRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn get_or_create(
        &self,
        context: WorkspaceContext,
        now_ms: i64,
    ) -> Result<WorkspaceTradingSettings, TradingSettingsError> {
        let mut transaction = self.pool.begin().await?;
        set_workspace_scope(&mut transaction, context.workspace_id()).await?;
        sqlx::query(
            "INSERT INTO workspace_trading_settings \
             (workspace_id, initial_balance, default_leverage, max_open_positions, \
              created_at_ms, updated_at_ms) \
             VALUES ($1, 10000, 10, 5, $2, $2) \
             ON CONFLICT (workspace_id) DO NOTHING",
        )
        .bind(context.workspace_id().as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        let settings = find_in_transaction(&mut transaction, context.workspace_id())
            .await?
            .ok_or(TradingSettingsError::InvalidStoredSettings)?;
        transaction.commit().await?;
        Ok(settings)
    }

    pub async fn find(
        &self,
        workspace_id: WorkspaceId,
    ) -> Result<Option<WorkspaceTradingSettings>, TradingSettingsError> {
        let mut transaction = self.pool.begin().await?;
        set_workspace_scope(&mut transaction, workspace_id).await?;
        let settings = find_in_transaction(&mut transaction, workspace_id).await?;
        transaction.commit().await?;
        Ok(settings)
    }

    pub async fn update(
        &self,
        context: WorkspaceContext,
        changes: TradingSettingsChanges,
        now_ms: i64,
        request_id: Option<&str>,
    ) -> Result<WorkspaceTradingSettings, TradingSettingsError> {
        if !matches!(
            context.role(),
            MembershipRole::Owner | MembershipRole::Admin
        ) {
            return Err(TradingSettingsError::Forbidden);
        }
        let changes = changes.validate()?;
        let initial_balance = decimal(changes.initial_balance)?;
        let default_leverage = decimal(changes.default_leverage)?;
        let max_open_positions = i16::from(changes.max_open_positions);
        let mut transaction = self.pool.begin().await?;
        set_workspace_scope(&mut transaction, context.workspace_id()).await?;

        let membership_active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM memberships \
             WHERE workspace_id = $1 AND user_id = $2 AND status = 'active' \
               AND role IN ('owner', 'admin'))",
        )
        .bind(context.workspace_id().as_uuid())
        .bind(context.user_id().as_uuid())
        .fetch_one(&mut *transaction)
        .await?;
        if !membership_active {
            return Err(TradingSettingsError::Forbidden);
        }

        sqlx::query(
            "INSERT INTO workspace_trading_settings \
             (workspace_id, initial_balance, default_leverage, max_open_positions, \
              created_at_ms, updated_at_ms) \
             VALUES ($1, 10000, 10, 5, $2, $2) \
             ON CONFLICT (workspace_id) DO NOTHING",
        )
        .bind(context.workspace_id().as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        let (stored_initial_balance, initial_balance_locked): (Decimal, bool) = sqlx::query_as(
            "SELECT initial_balance, \
                    (EXISTS(SELECT 1 FROM fills WHERE workspace_id = $1) \
                     OR EXISTS(SELECT 1 FROM closed_trades WHERE workspace_id = $1)) \
             FROM workspace_trading_settings WHERE workspace_id = $1 FOR UPDATE",
        )
        .bind(context.workspace_id().as_uuid())
        .fetch_one(&mut *transaction)
        .await?;
        if initial_balance_locked && stored_initial_balance != initial_balance {
            return Err(TradingSettingsError::InitialBalanceLocked);
        }

        sqlx::query(
            "INSERT INTO workspace_trading_settings \
             (workspace_id, initial_balance, default_leverage, max_open_positions, \
              updated_by, created_at_ms, updated_at_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $6) \
             ON CONFLICT (workspace_id) DO UPDATE SET \
               initial_balance = EXCLUDED.initial_balance, \
               default_leverage = EXCLUDED.default_leverage, \
               max_open_positions = EXCLUDED.max_open_positions, \
               updated_by = EXCLUDED.updated_by, \
               updated_at_ms = EXCLUDED.updated_at_ms",
        )
        .bind(context.workspace_id().as_uuid())
        .bind(initial_balance)
        .bind(default_leverage)
        .bind(max_open_positions)
        .bind(context.user_id().as_uuid())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;

        sqlx::query(
            "INSERT INTO audit_events \
             (id, actor_user_id, workspace_id, action, target_type, target_id, outcome, \
              request_id, metadata_json, created_at_ms) \
             VALUES ($1, $2, $3, 'workspace.trading_settings.update', \
                     'workspace_trading_settings', $4, 'success', $5, $6, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(context.user_id().as_uuid())
        .bind(context.workspace_id().as_uuid())
        .bind(context.workspace_id().to_string())
        .bind(request_id)
        .bind(Json(json!({
            "initial_balance": changes.initial_balance,
            "default_leverage": changes.default_leverage,
            "max_open_positions": changes.max_open_positions,
        })))
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;

        transaction.commit().await?;
        self.find(context.workspace_id())
            .await?
            .ok_or(TradingSettingsError::InvalidStoredSettings)
    }
}

async fn set_workspace_scope(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: WorkspaceId,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.workspace_id', $1, true)")
        .bind(workspace_id.to_string())
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

async fn find_in_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: WorkspaceId,
) -> Result<Option<WorkspaceTradingSettings>, TradingSettingsError> {
    type SettingsRow = (Uuid, Decimal, Decimal, i16, Option<Uuid>, i64, i64, bool);
    let row = sqlx::query_as::<_, SettingsRow>(
        "SELECT workspace_id, initial_balance, default_leverage, max_open_positions, \
                updated_by, created_at_ms, updated_at_ms, \
                (EXISTS(SELECT 1 FROM fills \
                        WHERE fills.workspace_id = workspace_trading_settings.workspace_id) \
                 OR EXISTS(SELECT 1 FROM closed_trades \
                           WHERE closed_trades.workspace_id = workspace_trading_settings.workspace_id)) \
                AS initial_balance_locked \
         FROM workspace_trading_settings WHERE workspace_id = $1",
    )
    .bind(workspace_id.as_uuid())
    .fetch_optional(&mut **transaction)
    .await?;
    row.map(settings_from_row).transpose()
}

fn decimal(value: f64) -> Result<Decimal, TradingSettingsError> {
    Decimal::from_f64_retain(value).ok_or(TradingSettingsError::InvalidStoredSettings)
}

fn settings_from_row(
    row: (Uuid, Decimal, Decimal, i16, Option<Uuid>, i64, i64, bool),
) -> Result<WorkspaceTradingSettings, TradingSettingsError> {
    let max_open_positions =
        u8::try_from(row.3).map_err(|_| TradingSettingsError::InvalidStoredSettings)?;
    let settings = WorkspaceTradingSettings {
        workspace_id: WorkspaceId::from_uuid(row.0),
        initial_balance: row
            .1
            .to_f64()
            .ok_or(TradingSettingsError::InvalidStoredSettings)?,
        default_leverage: row
            .2
            .to_f64()
            .ok_or(TradingSettingsError::InvalidStoredSettings)?,
        max_open_positions,
        initial_balance_locked: row.7,
        updated_by: row.4.map(UserId::from_uuid),
        created_at_ms: row.5,
        updated_at_ms: row.6,
    };
    TradingSettingsChanges {
        initial_balance: settings.initial_balance,
        default_leverage: settings.default_leverage,
        max_open_positions: settings.max_open_positions,
    }
    .validate()?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_workspaces_use_confirmed_defaults() {
        assert_eq!(
            TradingSettingsChanges::default(),
            TradingSettingsChanges {
                initial_balance: 10_000.0,
                default_leverage: 10.0,
                max_open_positions: 5,
            }
        );
    }

    #[test]
    fn validates_all_confirmed_boundaries() {
        for max_open_positions in 1..=5 {
            assert!(TradingSettingsChanges {
                max_open_positions,
                ..TradingSettingsChanges::default()
            }
            .validate()
            .is_ok());
        }
        assert!(matches!(
            TradingSettingsChanges {
                max_open_positions: 0,
                ..TradingSettingsChanges::default()
            }
            .validate(),
            Err(TradingSettingsError::InvalidMaxOpenPositions)
        ));
        assert!(matches!(
            TradingSettingsChanges {
                max_open_positions: 6,
                ..TradingSettingsChanges::default()
            }
            .validate(),
            Err(TradingSettingsError::InvalidMaxOpenPositions)
        ));
        assert!(matches!(
            TradingSettingsChanges {
                initial_balance: 0.0,
                ..TradingSettingsChanges::default()
            }
            .validate(),
            Err(TradingSettingsError::InvalidInitialBalance)
        ));
        assert!(matches!(
            TradingSettingsChanges {
                default_leverage: 50.1,
                ..TradingSettingsChanges::default()
            }
            .validate(),
            Err(TradingSettingsError::InvalidLeverage)
        ));
    }

    #[test]
    fn migration_forces_workspace_row_level_security() {
        let migration = include_str!("../migrations/202607210015_workspace_trading_settings.sql");
        assert!(migration.contains("ENABLE ROW LEVEL SECURITY"));
        assert!(migration.contains("FORCE ROW LEVEL SECURITY"));
        assert!(migration.contains("current_setting('app.workspace_id', true)::UUID"));
    }
}
