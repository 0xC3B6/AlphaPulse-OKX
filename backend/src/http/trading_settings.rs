use std::sync::Arc;

use axum::{
    extract::{Extension, State},
    middleware::from_fn_with_state,
    routing::get,
    Json, Router,
};
use chrono::Utc;

use crate::{
    authorization::{AuthorizationContext, Capability},
    http::{
        errors::{ApiError, ApiErrorCode},
        middleware::{authenticate_request, RequestAuthServices, RequestMetadata},
    },
    tenancy::WorkspaceContext,
    trading_settings::{
        TradingSettingsChanges, TradingSettingsError, TradingSettingsRepository,
        WorkspaceTradingSettings,
    },
};

pub fn router(repository: TradingSettingsRepository) -> Router {
    Router::new()
        .route(
            "/api/settings/trading",
            get(get_settings).put(update_settings),
        )
        .with_state(repository)
}

pub fn protected_router(
    repository: TradingSettingsRepository,
    auth: Arc<RequestAuthServices>,
) -> Router {
    router(repository).route_layer(from_fn_with_state(auth, authenticate_request))
}

async fn get_settings(
    State(repository): State<TradingSettingsRepository>,
    Extension(authorization): Extension<AuthorizationContext>,
    Extension(workspace): Extension<WorkspaceContext>,
    Extension(metadata): Extension<RequestMetadata>,
) -> Result<Json<WorkspaceTradingSettings>, ApiError> {
    authorization
        .authorize(Capability::PaperRead, Some(workspace.workspace_id()))
        .map_err(|failure| ApiError::from_authorization(failure, &metadata.request_id))?;
    repository
        .get_or_create(workspace, Utc::now().timestamp_millis())
        .await
        .map(Json)
        .map_err(|error| settings_error(error, &metadata.request_id))
}

async fn update_settings(
    State(repository): State<TradingSettingsRepository>,
    Extension(authorization): Extension<AuthorizationContext>,
    Extension(workspace): Extension<WorkspaceContext>,
    Extension(metadata): Extension<RequestMetadata>,
    Json(changes): Json<TradingSettingsChanges>,
) -> Result<Json<WorkspaceTradingSettings>, ApiError> {
    authorization
        .authorize(Capability::WorkspaceManage, Some(workspace.workspace_id()))
        .map_err(|failure| ApiError::from_authorization(failure, &metadata.request_id))?;
    repository
        .update(
            workspace,
            changes,
            Utc::now().timestamp_millis(),
            Some(&metadata.request_id),
        )
        .await
        .map(Json)
        .map_err(|error| settings_error(error, &metadata.request_id))
}

fn settings_error(error: TradingSettingsError, request_id: &str) -> ApiError {
    match error {
        TradingSettingsError::InvalidInitialBalance => {
            ApiError::new(ApiErrorCode::InvalidRequest, request_id)
                .with_detail("field", "initial_balance")
        }
        TradingSettingsError::InvalidLeverage => {
            ApiError::new(ApiErrorCode::InvalidRequest, request_id)
                .with_detail("field", "default_leverage")
        }
        TradingSettingsError::InvalidMaxOpenPositions => {
            ApiError::new(ApiErrorCode::InvalidRequest, request_id)
                .with_detail("field", "max_open_positions")
        }
        TradingSettingsError::InitialBalanceLocked => {
            ApiError::new(ApiErrorCode::VersionConflict, request_id)
                .with_detail("reason", "initial_balance_locked")
        }
        TradingSettingsError::Forbidden => {
            ApiError::capability_forbidden(Capability::WorkspaceManage, request_id)
        }
        TradingSettingsError::InvalidStoredSettings | TradingSettingsError::Database(_) => {
            ApiError::new(ApiErrorCode::UpstreamUnavailable, request_id)
        }
    }
}
