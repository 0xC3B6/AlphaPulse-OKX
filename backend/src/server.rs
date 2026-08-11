use std::{collections::BTreeMap, net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{
    auto_strategy::AutoStrategyConfig,
    config::{AppConfig, AuthMode},
    domain::{ChartSnapshot, Timeframe},
    http::auth::AuthServices,
    http::middleware::RequestAuthServices,
    indicators::{fvg::detect_fvgs, patterns::detect_patterns},
    macro_cycle,
    oidc::{DiscoveryOidcProvider, OidcLoginService, RedisOidcFlowStore},
    okx::rest::OkxRestClient,
    paper::{PaperError, PaperOrderRequest, PaperState},
    persistence::PersistenceLayer,
    risk_safety::AccountScope,
    runtime,
    state::{BackendEvent, PaperTransitionError, RadarState},
    strategy_identity::{StrategyIdentity, STRATEGY_VERSION_CODE},
    strategy_runtime::{StrategyRuntime, StrategyRuntimeContainer},
    trading_settings::TradingSettingsRepository,
    valuation::CoinglassValuationClient,
};

const SESSION_EXECUTION_GUARD_VARIANT_ID: &str = "session_execution_guard";
const SESSION_EXECUTION_GUARD_BUILD_ID: &str = "session-execution-guard-shadow-v1";

#[derive(Clone)]
struct AppCtx {
    state: RadarState,
    rest: OkxRestClient,
    valuation: CoinglassValuationClient,
    macro_cache: Arc<Mutex<macro_cycle::BtcMacroSnapshotCache>>,
}

#[derive(Clone)]
struct AuthRuntime {
    routes: Arc<AuthServices>,
    requests: Arc<RequestAuthServices>,
    trading_settings: TradingSettingsRepository,
}

pub fn build_router(config: AppConfig, state: RadarState) -> Router {
    build_router_with_auth(config, state, None)
}

fn build_router_with_auth(
    config: AppConfig,
    state: RadarState,
    auth: Option<AuthRuntime>,
) -> Router {
    let ctx = AppCtx {
        state,
        rest: OkxRestClient::new(),
        valuation: CoinglassValuationClient::new(config.coinglass_api_key.clone()),
        macro_cache: Arc::new(Mutex::new(macro_cycle::BtcMacroSnapshotCache::new(
            Duration::from_secs(60),
        ))),
    };
    let router = Router::new()
        .route("/api/health", get(health))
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
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(ctx);
    if let Some(auth) = auth {
        router
            .merge(crate::http::auth::router(auth.routes))
            .merge(crate::http::bootstrap::router(auth.requests.clone()))
            .merge(crate::http::trading_settings::protected_router(
                auth.trading_settings,
                auth.requests,
            ))
    } else {
        router
    }
}

pub async fn serve(config: AppConfig) -> anyhow::Result<()> {
    config.validate()?;
    let state = initialize_state(&config).await?;
    let auth = initialize_auth(&config).await?;
    let scanner_config = config.clone();
    let scanner_state = state.clone();
    tokio::spawn(async move {
        if let Err(error) = runtime::run_scanner(scanner_config, scanner_state).await {
            tracing::error!(?error, "scanner task exited");
        }
    });

    let app = build_router_with_auth(config.clone(), state, auth);
    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("backend listening on http://{}", addr);
    axum::serve(listener, app).await?;
    Ok(())
}

async fn initialize_auth(config: &AppConfig) -> anyhow::Result<Option<AuthRuntime>> {
    if config.auth_mode != AuthMode::Oidc {
        return Ok(None);
    }
    let provider = Arc::new(DiscoveryOidcProvider::discover(config).await?);
    let redis_url = config
        .redis_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("OIDC authentication requires Redis"))?;
    let redis = redis::Client::open(redis_url)?;
    let flow_store = Arc::new(RedisOidcFlowStore::new(redis.clone(), "ap:auth"));
    let login = Arc::new(OidcLoginService::new(provider, flow_store, 10 * 60 * 1_000));
    let database_url = config
        .database_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("OIDC authentication requires PostgreSQL"))?;
    let pool = sqlx::PgPool::connect(database_url).await?;
    Ok(Some(AuthRuntime {
        routes: Arc::new(AuthServices::new(
            pool.clone(),
            redis.clone(),
            login,
            config,
        )),
        requests: Arc::new(RequestAuthServices::new(pool.clone(), redis, config)),
        trading_settings: TradingSettingsRepository::new(pool),
    }))
}

pub async fn initialize_state(config: &AppConfig) -> anyhow::Result<RadarState> {
    let persistence_layer = PersistenceLayer::connect_required(config).await?;
    persistence_layer.initialize().await?;
    // The anonymous compatibility runtime remains bound only to migrated
    // legacy data. Authenticated workspaces are loaded through their explicit
    // server-derived scope as the workspace runtime registry is introduced.
    let persistence = persistence_layer.for_workspace(AccountScope::legacy());
    let identity = StrategyIdentity::restored_v3();
    let active_config = AutoStrategyConfig::default();
    let paper = match persistence.load_paper_state(&identity).await? {
        Some(state) => {
            anyhow::ensure!(
                state.strategy_identity() == &identity,
                "persisted paper checkpoint identity does not match restored v0.1.3"
            );
            persistence
                .persist_recovery_point(&state, "service_start", Utc::now().timestamp_millis())
                .await?;
            state
        }
        None => {
            let state = PaperState::fresh_restored_v3(identity.clone());
            persistence
                .persist_strategy_run_registration(
                    &state,
                    &state.snapshot(&BTreeMap::<String, f64>::new()),
                    &active_config,
                    Utc::now().timestamp_millis(),
                )
                .await?;
            state
        }
    };
    let equity_curves = persistence
        .load_equity_curves(&identity, paper.run_id())
        .await?;
    let active = StrategyRuntime::new(paper, active_config, equity_curves)?;
    let mut strategy_runs = StrategyRuntimeContainer::new(active)?;
    for persisted in persistence.load_shadow_strategy_runs().await? {
        persistence
            .persist_recovery_point(
                &persisted.state,
                "service_start",
                Utc::now().timestamp_millis(),
            )
            .await?;
        let equity_curves = persistence
            .load_equity_curves(
                persisted.state.strategy_identity(),
                persisted.state.run_id(),
            )
            .await?;
        strategy_runs.register_shadow(StrategyRuntime::new(
            persisted.state,
            persisted.config,
            equity_curves,
        )?)?;
    }
    Ok(RadarState::with_persistence_and_strategy_runs(
        persistence,
        strategy_runs,
    ))
}

async fn health() -> &'static str {
    "ok"
}

async fn snapshot(State(ctx): State<AppCtx>) -> impl IntoResponse {
    Json(ctx.state.snapshot().await)
}

async fn btc_macro(State(ctx): State<AppCtx>) -> Result<impl IntoResponse, ApiError> {
    let now_ms = Utc::now().timestamp_millis();
    if let Some(snapshot) = ctx.macro_cache.lock().await.get(now_ms) {
        return Ok(Json(snapshot));
    }

    let snapshot = macro_cycle::fetch_btc_macro_snapshot(&ctx.rest, &ctx.valuation)
        .await
        .map_err(ApiError::bad_gateway)?;
    ctx.macro_cache.lock().await.store(now_ms, snapshot.clone());
    Ok(Json(snapshot))
}

async fn symbol_chart(
    State(ctx): State<AppCtx>,
    Path(inst_id): Path<String>,
    Query(query): Query<ChartQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let timeframe = query.timeframe.unwrap_or(Timeframe::M15);
    let limit = query.limit.unwrap_or(180).clamp(30, 300);
    let candles = ctx
        .rest
        .fetch_candles(&inst_id, timeframe, limit)
        .await
        .map_err(ApiError::bad_gateway)?;
    let current_price = candles
        .last()
        .map(|candle| candle.close)
        .ok_or_else(|| ApiError::not_found(format!("no candles for {inst_id}")))?;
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

async fn paper(State(ctx): State<AppCtx>) -> impl IntoResponse {
    Json(ctx.state.paper_snapshot().await)
}

async fn strategy_runs(State(ctx): State<AppCtx>) -> impl IntoResponse {
    Json(ctx.state.strategy_run_snapshots().await)
}

async fn create_strategy_run(
    State(ctx): State<AppCtx>,
    Json(request): Json<CreateStrategyRunRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let variant_id = request.variant_id.trim();
    if variant_id != SESSION_EXECUTION_GUARD_VARIANT_ID {
        return Err(ApiError::bad_request(format!(
            "unsupported shadow strategy variant: {variant_id}"
        )));
    }

    let experiment_key = format!("{STRATEGY_VERSION_CODE}/{variant_id}");
    if let Some(existing) = ctx
        .state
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
    let snapshot = ctx
        .state
        .register_shadow_strategy(identity, run_id, config)
        .await?;
    Ok((StatusCode::CREATED, Json(snapshot)))
}

async fn strategy_run(
    State(ctx): State<AppCtx>,
    Path(run_id): Path<String>,
    Query(query): Query<StrategyRunQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let paper = ctx
        .state
        .strategy_run_snapshot(&run_id)
        .await
        .map_err(|_| {
            ApiError::not_found(format!(
                "strategy runtime not found for experiment {} and run {}",
                query.experiment_key, run_id
            ))
        })?;
    if paper.experiment_key != query.experiment_key {
        return Err(ApiError::not_found(format!(
            "strategy runtime not found for experiment {} and run {}",
            query.experiment_key, run_id
        )));
    }
    Ok(Json(paper))
}

async fn open_paper_order(
    State(ctx): State<AppCtx>,
    Json(order): Json<PaperOrderRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let paper = ctx.state.open_paper_order(order).await?;
    Ok(Json(paper))
}

async fn close_paper_position(
    State(ctx): State<AppCtx>,
    Path(inst_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let paper = ctx.state.close_paper_position(&inst_id).await?;
    Ok(Json(paper))
}

async fn ws_handler(State(ctx): State<AppCtx>, ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(move |socket| ws_loop(socket, ctx.state))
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
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: String) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message,
        }
    }

    fn not_found(message: String) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message,
        }
    }

    fn bad_gateway(error: anyhow::Error) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: error.to_string(),
        }
    }
}

impl From<PaperError> for ApiError {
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

        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<PaperTransitionError> for ApiError {
    fn from(error: PaperTransitionError) -> Self {
        match error {
            PaperTransitionError::Paper(error) => error.into(),
            PaperTransitionError::PersistencePaused(message)
            | PaperTransitionError::Persistence(message) => Self {
                status: StatusCode::SERVICE_UNAVAILABLE,
                message,
            },
            PaperTransitionError::RiskCloseOnly(message) => Self {
                status: StatusCode::CONFLICT,
                message,
            },
            PaperTransitionError::StrategyRuntime(error) => Self {
                status: StatusCode::CONFLICT,
                message: error.to_string(),
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (
            self.status,
            Json(ErrorResponse {
                message: self.message,
            }),
        )
            .into_response()
    }
}
