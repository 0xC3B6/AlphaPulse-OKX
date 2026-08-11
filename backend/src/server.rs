use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Extension, Path, Query, State,
    },
    http::StatusCode,
    middleware::from_fn_with_state,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{
    authorization::{AuthorizationContext, Capability},
    auto_strategy::AutoStrategyConfig,
    config::{AppConfig, AuthMode},
    domain::{ChartSnapshot, Timeframe},
    http::{
        admin::AdminServices,
        auth::AuthServices,
        errors::{ApiError as AuthApiError, ApiErrorCode},
        local_auth::LocalAuthServices,
        middleware::{authenticate_request, RequestAuthServices, RequestMetadata},
    },
    indicators::{fvg::detect_fvgs, patterns::detect_patterns},
    macro_cycle,
    oidc::{DiscoveryOidcProvider, OidcLoginService, RedisOidcFlowStore},
    okx::rest::OkxRestClient,
    paper::{PaperError, PaperOrderRequest},
    persistence::PersistenceLayer,
    risk_safety::LEGACY_WORKSPACE_ID,
    runtime,
    state::{BackendEvent, PaperTransitionError, RadarState},
    strategy_identity::{StrategyIdentity, STRATEGY_VERSION_CODE},
    tenancy::WorkspaceContext,
    trading_settings::TradingSettingsRepository,
    valuation::CoinglassValuationClient,
    workspace_runtime::WorkspaceRuntimeRegistry,
};

const SESSION_EXECUTION_GUARD_VARIANT_ID: &str = "session_execution_guard";
const SESSION_EXECUTION_GUARD_BUILD_ID: &str = "session-execution-guard-shadow-v1";

#[derive(Clone)]
struct AppCtx {
    state: RadarState,
    workspace_runtimes: Option<WorkspaceRuntimeRegistry>,
    auth_mode: AuthStatusMode,
    rest: OkxRestClient,
    valuation: CoinglassValuationClient,
    macro_cache: Arc<Mutex<macro_cycle::BtcMacroSnapshotCache>>,
}

#[derive(Clone)]
struct AuthRuntime {
    admin: Arc<AdminServices>,
    router: Router,
    mode: AuthStatusMode,
    requests: Arc<RequestAuthServices>,
    trading_settings: TradingSettingsRepository,
}

pub fn build_router(config: AppConfig, state: RadarState) -> Router {
    build_router_with_auth(config, state, None, None)
}

fn build_router_with_auth(
    config: AppConfig,
    state: RadarState,
    workspace_runtimes: Option<WorkspaceRuntimeRegistry>,
    auth: Option<AuthRuntime>,
) -> Router {
    let auth_mode = auth
        .as_ref()
        .map(|runtime| runtime.mode)
        .unwrap_or(AuthStatusMode::Disabled);
    let ctx = AppCtx {
        state,
        workspace_runtimes,
        auth_mode,
        rest: OkxRestClient::new(),
        valuation: CoinglassValuationClient::new(config.coinglass_api_key.clone()),
        macro_cache: Arc::new(Mutex::new(macro_cycle::BtcMacroSnapshotCache::new(
            Duration::from_secs(60),
        ))),
    };
    let core = Router::new()
        .route("/api/snapshot", get(snapshot))
        .route("/api/macro/btc", get(btc_macro))
        .route("/api/symbols/:inst_id/chart", get(symbol_chart))
        .route("/api/paper", get(paper))
        .route("/api/paper/orders", post(open_paper_order))
        .route(
            "/api/strategy/runs",
            get(strategy_runs).post(create_strategy_run),
        )
        .route("/api/strategy/runs/:run_id", get(strategy_run))
        .route(
            "/api/paper/positions/:inst_id/close",
            post(close_paper_position),
        )
        .route("/ws", get(ws_handler))
        .with_state(ctx.clone());
    let router = Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/status", get(auth_status))
        .with_state(ctx);
    if let Some(auth) = auth {
        let AuthRuntime {
            admin,
            router: auth_router,
            requests,
            trading_settings,
            ..
        } = auth;
        router
            .merge(core.route_layer(from_fn_with_state(requests.clone(), authenticate_request)))
            .merge(auth_router)
            .merge(crate::http::bootstrap::router(requests.clone()))
            .merge(crate::http::trading_settings::protected_router(
                trading_settings,
                requests.clone(),
            ))
            .merge(crate::http::admin::protected_router(admin, requests))
            .layer(CorsLayer::permissive())
            .layer(TraceLayer::new_for_http())
    } else {
        router
            .merge(core)
            .layer(CorsLayer::permissive())
            .layer(TraceLayer::new_for_http())
    }
}

pub async fn serve(config: AppConfig) -> anyhow::Result<()> {
    config.validate()?;
    let (workspace_runtimes, state) = initialize_runtime_registry(&config).await?;
    let auth = initialize_auth(&config).await?;
    let scanner_config = config.clone();
    let scanner_runtimes = workspace_runtimes.clone();
    tokio::spawn(async move {
        if let Err(error) = runtime::run_scanner(scanner_config, scanner_runtimes).await {
            tracing::error!(?error, "scanner task exited");
        }
    });

    let app = build_router_with_auth(config.clone(), state, Some(workspace_runtimes), auth);
    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("backend listening on http://{}", addr);
    axum::serve(listener, app).await?;
    Ok(())
}

async fn initialize_auth(config: &AppConfig) -> anyhow::Result<Option<AuthRuntime>> {
    if config.auth_mode == AuthMode::Disabled {
        return Ok(None);
    }
    let redis_url = config
        .redis_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("authentication requires Redis"))?;
    let redis = redis::Client::open(redis_url)?;
    let database_url = config
        .database_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("authentication requires PostgreSQL"))?;
    let pool = sqlx::PgPool::connect(database_url).await?;
    let requests = Arc::new(RequestAuthServices::new(
        pool.clone(),
        redis.clone(),
        config,
    ));
    let trading_settings = TradingSettingsRepository::new(pool.clone());
    let admin = Arc::new(AdminServices::new(pool.clone()));
    match config.auth_mode {
        AuthMode::Oidc => {
            let provider = Arc::new(DiscoveryOidcProvider::discover(config).await?);
            let flow_store = Arc::new(RedisOidcFlowStore::new(redis.clone(), "ap:auth"));
            let login = Arc::new(OidcLoginService::new(provider, flow_store, 10 * 60 * 1_000));
            let services = Arc::new(AuthServices::new(pool, redis, login, config));
            Ok(Some(AuthRuntime {
                admin,
                router: crate::http::auth::router(services),
                mode: AuthStatusMode::Oidc,
                requests,
                trading_settings,
            }))
        }
        AuthMode::Local => {
            let bootstrap_password =
                config.bootstrap_admin_password.as_deref().ok_or_else(|| {
                    anyhow::anyhow!(
                        "local authentication requires ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD"
                    )
                })?;
            let services = Arc::new(LocalAuthServices::new(pool, redis, config));
            services.ensure_bootstrap_admin(bootstrap_password).await?;
            Ok(Some(AuthRuntime {
                admin,
                router: crate::http::local_auth::router(services, requests.clone()),
                mode: AuthStatusMode::Local,
                requests,
                trading_settings,
            }))
        }
        AuthMode::Disabled => Ok(None),
    }
}

pub async fn initialize_state(config: &AppConfig) -> anyhow::Result<RadarState> {
    Ok(initialize_runtime_registry(config).await?.1)
}

pub async fn initialize_runtime_registry(
    config: &AppConfig,
) -> anyhow::Result<(WorkspaceRuntimeRegistry, RadarState)> {
    let persistence_layer = PersistenceLayer::connect_required(config).await?;
    persistence_layer.initialize().await?;
    let registry = WorkspaceRuntimeRegistry::new(persistence_layer);
    let legacy_state = registry.get_or_load(LEGACY_WORKSPACE_ID).await?.state();
    Ok((registry, legacy_state))
}

async fn health() -> &'static str {
    "ok"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum AuthStatusMode {
    Disabled,
    Oidc,
    Local,
}

#[derive(Debug, Serialize)]
struct AuthStatusResponse {
    mode: AuthStatusMode,
}

async fn auth_status(State(ctx): State<AppCtx>) -> Json<AuthStatusResponse> {
    Json(AuthStatusResponse {
        mode: ctx.auth_mode,
    })
}

async fn snapshot(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::MarketRead,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    Ok(Json(state.snapshot().await))
}

async fn btc_macro(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    authorize_core_request(
        &ctx,
        Capability::MacroRead,
        authorization,
        workspace,
        metadata,
    )?;
    let now_ms = Utc::now().timestamp_millis();
    if let Some(snapshot) = ctx.macro_cache.lock().await.get(now_ms) {
        return Ok(Json(snapshot));
    }

    let snapshot = macro_cycle::fetch_btc_macro_snapshot(&ctx.rest, &ctx.valuation)
        .await
        .map_err(CoreApiError::bad_gateway)?;
    ctx.macro_cache.lock().await.store(now_ms, snapshot.clone());
    Ok(Json(snapshot))
}

async fn symbol_chart(
    State(ctx): State<AppCtx>,
    Path(inst_id): Path<String>,
    Query(query): Query<ChartQuery>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    authorize_core_request(
        &ctx,
        Capability::MarketRead,
        authorization,
        workspace,
        metadata,
    )?;
    let timeframe = query.timeframe.unwrap_or(Timeframe::M15);
    let limit = query.limit.unwrap_or(180).clamp(30, 300);
    let candles = ctx
        .rest
        .fetch_candles(&inst_id, timeframe, limit)
        .await
        .map_err(CoreApiError::bad_gateway)?;
    let current_price = candles
        .last()
        .map(|candle| candle.close)
        .ok_or_else(|| CoreApiError::not_found(format!("no candles for {inst_id}")))?;
    let mut fvgs = detect_fvgs(&candles, timeframe, 0.003, current_price);
    if query.filled == Some(false) {
        fvgs.retain(|zone| !zone.filled);
    }
    fvgs.sort_by(|left, right| {
        left.distance_pct
            .partial_cmp(&right.distance_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let pattern_signals = detect_patterns(&candles, timeframe, current_price);
    let updated_at_ms = candles
        .last()
        .map(|candle| candle.ts_ms)
        .unwrap_or_default();

    Ok(Json(ChartSnapshot {
        inst_id,
        timeframe,
        candles,
        fvgs,
        pattern_signals,
        updated_at_ms,
    }))
}

async fn paper(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::PaperRead,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    Ok(Json(state.paper_snapshot().await))
}

async fn strategy_runs(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::StrategyRead,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    Ok(Json(state.strategy_run_snapshots().await))
}

async fn create_strategy_run(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
    Json(request): Json<CreateStrategyRunRequest>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::StrategyRun,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    let variant_id = request.variant_id.trim();
    if variant_id != SESSION_EXECUTION_GUARD_VARIANT_ID {
        return Err(CoreApiError::bad_request(format!(
            "unsupported shadow strategy variant: {variant_id}"
        )));
    }

    let experiment_key = format!("{STRATEGY_VERSION_CODE}/{variant_id}");
    if let Some(existing) = state
        .strategy_run_snapshots()
        .await
        .into_iter()
        .find(|snapshot| snapshot.experiment_key == experiment_key)
    {
        return Ok((StatusCode::OK, Json(existing)));
    }

    let config = AutoStrategyConfig::default();
    let identity = StrategyIdentity::research_variant_from_config(
        STRATEGY_VERSION_CODE,
        variant_id,
        SESSION_EXECUTION_GUARD_BUILD_ID,
        &config,
    );
    let run_id = format!(
        "{STRATEGY_VERSION_CODE}-session-execution-guard-shadow-{}",
        Utc::now().timestamp_millis()
    );
    let snapshot = state
        .register_shadow_strategy(identity, run_id, config)
        .await?;
    Ok((StatusCode::CREATED, Json(snapshot)))
}

async fn strategy_run(
    State(ctx): State<AppCtx>,
    Path(run_id): Path<String>,
    Query(query): Query<StrategyRunQuery>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::StrategyRead,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    let paper = state.strategy_run_snapshot(&run_id).await.map_err(|_| {
        CoreApiError::not_found(format!(
            "strategy runtime not found for experiment {} and run {}",
            query.experiment_key, run_id
        ))
    })?;
    if paper.experiment_key != query.experiment_key {
        return Err(CoreApiError::not_found(format!(
            "strategy runtime not found for experiment {} and run {}",
            query.experiment_key, run_id
        )));
    }
    Ok(Json(paper))
}

async fn open_paper_order(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
    Json(order): Json<PaperOrderRequest>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::PaperTrade,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    let paper = state.open_paper_order(order).await?;
    Ok(Json(paper))
}

async fn close_paper_position(
    State(ctx): State<AppCtx>,
    Path(inst_id): Path<String>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::PaperRead,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    let paper = state.close_paper_position(&inst_id).await?;
    Ok(Json(paper))
}

async fn ws_handler(
    State(ctx): State<AppCtx>,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
    ws: WebSocketUpgrade,
) -> Result<impl IntoResponse, CoreApiError> {
    let state = workspace_state(
        &ctx,
        Capability::PaperRead,
        authorization,
        workspace,
        metadata,
    )
    .await?;
    Ok(ws.on_upgrade(move |socket| ws_loop(socket, state)))
}

async fn ws_loop(mut socket: WebSocket, state: RadarState) {
    let snapshot = state.snapshot().await;
    let _ = socket
        .send(Message::Text(
            serde_json::to_string(&BackendEvent::Snapshot {
                data: Box::new(snapshot),
            })
            .unwrap(),
        ))
        .await;

    let mut rx = state.subscribe();
    while let Ok(event) = rx.recv().await {
        if socket
            .send(Message::Text(serde_json::to_string(&event).unwrap()))
            .await
            .is_err()
        {
            break;
        }
    }
}

fn authorize_core_request(
    ctx: &AppCtx,
    capability: Capability,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<Option<WorkspaceContext>, CoreApiError> {
    if ctx.auth_mode == AuthStatusMode::Disabled {
        return Ok(None);
    }

    let request_id = metadata
        .as_ref()
        .map(|Extension(metadata)| metadata.request_id.as_str())
        .unwrap_or("auth-request-context-missing");
    let authorization = authorization
        .map(|Extension(authorization)| authorization)
        .ok_or_else(|| {
            CoreApiError::auth(AuthApiError::new(ApiErrorCode::AuthRequired, request_id))
        })?;
    let workspace = workspace
        .map(|Extension(workspace)| workspace)
        .ok_or_else(|| {
            CoreApiError::auth(AuthApiError::new(
                ApiErrorCode::WorkspaceForbidden,
                request_id,
            ))
        })?;
    authorization
        .authorize(capability, Some(workspace.workspace_id()))
        .map_err(|failure| {
            CoreApiError::auth(AuthApiError::from_authorization(failure, request_id))
        })?;
    Ok(Some(workspace))
}

async fn workspace_state(
    ctx: &AppCtx,
    capability: Capability,
    authorization: Option<Extension<AuthorizationContext>>,
    workspace: Option<Extension<WorkspaceContext>>,
    metadata: Option<Extension<RequestMetadata>>,
) -> Result<RadarState, CoreApiError> {
    let request_id = metadata
        .as_ref()
        .map(|Extension(metadata)| metadata.request_id.clone())
        .unwrap_or_else(|| "auth-request-context-missing".to_string());
    let Some(workspace) =
        authorize_core_request(ctx, capability, authorization, workspace, metadata)?
    else {
        return Ok(ctx.state.clone());
    };
    let runtimes = ctx.workspace_runtimes.as_ref().ok_or_else(|| {
        CoreApiError::auth(AuthApiError::new(
            ApiErrorCode::UpstreamUnavailable,
            request_id.clone(),
        ))
    })?;
    runtimes
        .get_or_load(workspace.workspace_id())
        .await
        .map(|runtime| runtime.state())
        .map_err(|error| {
            tracing::error!(?error, workspace_id = %workspace.workspace_id(), "failed to load workspace runtime");
            CoreApiError::auth(AuthApiError::new(
                ApiErrorCode::UpstreamUnavailable,
                request_id,
            ))
        })
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    message: String,
}

#[derive(Debug, Deserialize)]
struct ChartQuery {
    timeframe: Option<Timeframe>,
    limit: Option<usize>,
    filled: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct StrategyRunQuery {
    experiment_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateStrategyRunRequest {
    variant_id: String,
}

#[derive(Debug)]
enum CoreApiError {
    Legacy { status: StatusCode, message: String },
    Auth(AuthApiError),
}

impl CoreApiError {
    fn legacy(status: StatusCode, message: impl Into<String>) -> Self {
        Self::Legacy {
            status,
            message: message.into(),
        }
    }

    fn auth(error: AuthApiError) -> Self {
        Self::Auth(error)
    }

    fn bad_request(message: String) -> Self {
        Self::legacy(StatusCode::BAD_REQUEST, message)
    }

    fn not_found(message: String) -> Self {
        Self::legacy(StatusCode::NOT_FOUND, message)
    }

    fn bad_gateway(error: anyhow::Error) -> Self {
        Self::legacy(StatusCode::BAD_GATEWAY, error.to_string())
    }
}

impl From<PaperError> for CoreApiError {
    fn from(error: PaperError) -> Self {
        let status = match error {
            PaperError::PriceUnavailable(_) | PaperError::PositionNotFound(_) => {
                StatusCode::NOT_FOUND
            }
            PaperError::EmptyRunId
            | PaperError::EmptyInstrument
            | PaperError::InvalidMargin
            | PaperError::InvalidLeverage
            | PaperError::InsufficientBalance
            | PaperError::OppositePosition => StatusCode::BAD_REQUEST,
        };

        Self::legacy(status, error.to_string())
    }
}

impl From<PaperTransitionError> for CoreApiError {
    fn from(error: PaperTransitionError) -> Self {
        match error {
            PaperTransitionError::Paper(error) => error.into(),
            PaperTransitionError::PersistencePaused(message)
            | PaperTransitionError::Persistence(message) => {
                Self::legacy(StatusCode::SERVICE_UNAVAILABLE, message)
            }
            PaperTransitionError::RiskCloseOnly(message) => {
                Self::legacy(StatusCode::CONFLICT, message)
            }
            PaperTransitionError::StrategyRuntime(error) => {
                Self::legacy(StatusCode::CONFLICT, error.to_string())
            }
        }
    }
}

impl IntoResponse for CoreApiError {
    fn into_response(self) -> axum::response::Response {
        match self {
            Self::Legacy { status, message } => {
                (status, Json(ErrorResponse { message })).into_response()
            }
            Self::Auth(error) => error.into_response(),
        }
    }
}
