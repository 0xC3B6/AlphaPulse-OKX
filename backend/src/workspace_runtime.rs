use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Deref,
    sync::atomic::{AtomicUsize, Ordering},
    sync::Arc,
};

use chrono::Utc;
use tokio::sync::{Mutex, RwLock};

use crate::{
    auto_strategy::AutoStrategyConfig,
    domain::SymbolSnapshot,
    paper::PaperState,
    persistence::{PersistenceLayer, WorkspacePersistence},
    risk_safety::{AccountScope, LEGACY_WORKSPACE_ID},
    state::{PaperTransitionError, RadarState},
    strategy_identity::StrategyIdentity,
    strategy_runtime::{StrategyRuntime, StrategyRuntimeContainer},
    tenancy::WorkspaceId,
};

/// Process-shared public market data. It deliberately contains no workspace
/// identifiers or paper-trading state.
#[derive(Clone, Default)]
pub struct SharedMarketState {
    inner: Arc<RwLock<SharedMarketInner>>,
}

#[derive(Default)]
struct SharedMarketInner {
    symbols: BTreeMap<String, SymbolSnapshot>,
    latest_prices: BTreeMap<String, SharedLatestPrice>,
    last_scan_at_ms: Option<i64>,
    websocket_connected: bool,
}

#[derive(Debug, Clone, Copy)]
struct SharedLatestPrice {
    price: f64,
    updated_at_ms: i64,
}

#[derive(Debug, Clone, Default)]
pub struct SharedMarketSnapshot {
    pub symbols: Vec<SymbolSnapshot>,
    pub last_scan_at_ms: Option<i64>,
    pub websocket_connected: bool,
    latest_prices: BTreeMap<String, SharedLatestPrice>,
}

impl SharedMarketSnapshot {
    pub fn price_for(&self, inst_id: &str) -> Option<f64> {
        self.latest_prices
            .get(inst_id)
            .map(|latest| latest.price)
            .or_else(|| {
                self.symbols
                    .iter()
                    .find(|symbol| symbol.inst_id == inst_id)
                    .map(|symbol| symbol.price)
            })
            .filter(|price| valid_price(*price))
    }

    fn prices(&self) -> Vec<(String, f64, i64)> {
        self.latest_prices
            .iter()
            .map(|(inst_id, latest)| (inst_id.clone(), latest.price, latest.updated_at_ms))
            .collect()
    }
}

impl SharedMarketState {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn snapshot(&self) -> SharedMarketSnapshot {
        let inner = self.inner.read().await;
        SharedMarketSnapshot {
            symbols: inner.symbols.values().cloned().collect(),
            last_scan_at_ms: inner.last_scan_at_ms,
            websocket_connected: inner.websocket_connected,
            latest_prices: inner.latest_prices.clone(),
        }
    }

    /// Accepts a rich scanner snapshot while preserving a newer ticker price
    /// that may have arrived between the REST ticker and analysis response.
    pub async fn upsert_symbol(&self, mut symbol: SymbolSnapshot) -> Option<SymbolSnapshot> {
        if !valid_price(symbol.price) {
            return None;
        }
        let mut inner = self.inner.write().await;
        match inner.latest_prices.get(&symbol.inst_id).copied() {
            Some(latest) if symbol.updated_at_ms < latest.updated_at_ms => return None,
            Some(latest) if symbol.updated_at_ms == latest.updated_at_ms => {
                symbol.price = latest.price;
            }
            _ => {
                inner.latest_prices.insert(
                    symbol.inst_id.clone(),
                    SharedLatestPrice {
                        price: symbol.price,
                        updated_at_ms: symbol.updated_at_ms,
                    },
                );
            }
        }
        inner.symbols.insert(symbol.inst_id.clone(), symbol.clone());
        Some(symbol)
    }

    /// Returns only prices which advanced the shared ticker cache.
    pub async fn update_prices(&self, prices: Vec<(String, f64, i64)>) -> Vec<(String, f64, i64)> {
        let mut inner = self.inner.write().await;
        let mut accepted = Vec::new();
        for (inst_id, price, updated_at_ms) in prices {
            if !valid_price(price) {
                continue;
            }
            let should_update = inner
                .latest_prices
                .get(&inst_id)
                .map(|latest| updated_at_ms > latest.updated_at_ms)
                .unwrap_or(true);
            if !should_update {
                continue;
            }
            inner.latest_prices.insert(
                inst_id.clone(),
                SharedLatestPrice {
                    price,
                    updated_at_ms,
                },
            );
            if let Some(symbol) = inner.symbols.get_mut(&inst_id) {
                symbol.price = price;
                symbol.updated_at_ms = updated_at_ms;
            }
            accepted.push((inst_id, price, updated_at_ms));
        }
        accepted
    }

    pub async fn mark_scan(&self, ts_ms: i64) {
        self.inner.write().await.last_scan_at_ms = Some(ts_ms);
    }

    pub async fn set_websocket_connected(&self, connected: bool) {
        self.inner.write().await.websocket_connected = connected;
    }
}

#[derive(Clone)]
pub struct WorkspaceRuntimeRegistry {
    persistence: PersistenceLayer,
    market: SharedMarketState,
    runtimes: Arc<RwLock<HashMap<WorkspaceId, LoadedWorkspaceRuntime>>>,
    // Loading is uncommon and serialized only to avoid constructing two
    // private runtimes for the same workspace. Account transitions remain
    // isolated in each `RadarState` FIFO queue.
    load_guard: Arc<Mutex<()>>,
}

struct LoadedWorkspaceRuntime {
    state: RadarState,
    last_accessed_ms: i64,
    auto_strategy_scheduled: bool,
    active_handles: Arc<AtomicUsize>,
}

impl LoadedWorkspaceRuntime {
    fn handle(&self) -> WorkspaceRuntimeHandle {
        WorkspaceRuntimeHandle::new(self.state.clone(), self.active_handles.clone())
    }
}

/// A request-scoped lease over one workspace-private state machine. Dropping
/// the handle releases the lease, allowing an otherwise idle runtime to be
/// evicted without racing an in-flight request.
pub struct WorkspaceRuntimeHandle {
    state: RadarState,
    active_handles: Arc<AtomicUsize>,
}

impl WorkspaceRuntimeHandle {
    fn new(state: RadarState, active_handles: Arc<AtomicUsize>) -> Self {
        active_handles.fetch_add(1, Ordering::AcqRel);
        Self {
            state,
            active_handles,
        }
    }

    pub(crate) fn state(&self) -> RadarState {
        self.state.clone()
    }
}

impl Clone for WorkspaceRuntimeHandle {
    fn clone(&self) -> Self {
        Self::new(self.state.clone(), self.active_handles.clone())
    }
}

impl Drop for WorkspaceRuntimeHandle {
    fn drop(&mut self) {
        let previous = self.active_handles.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous > 0, "workspace runtime handle count underflow");
    }
}

impl Deref for WorkspaceRuntimeHandle {
    type Target = RadarState;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl WorkspaceRuntimeRegistry {
    pub fn new(persistence: PersistenceLayer) -> Self {
        Self {
            persistence,
            market: SharedMarketState::new(),
            runtimes: Arc::new(RwLock::new(HashMap::new())),
            load_guard: Arc::new(Mutex::new(())),
        }
    }

    pub fn shared_market(&self) -> SharedMarketState {
        self.market.clone()
    }

    pub async fn market_snapshot(&self) -> SharedMarketSnapshot {
        self.market.snapshot().await
    }

    /// Loads a private runtime only for a server-derived workspace identifier.
    /// HTTP handlers must obtain this value from `WorkspaceContext`, never from
    /// a browser-supplied route or query parameter.
    pub async fn get_or_load(
        &self,
        workspace_id: WorkspaceId,
    ) -> anyhow::Result<WorkspaceRuntimeHandle> {
        let existing = {
            let runtimes = self.runtimes.read().await;
            runtimes
                .get(&workspace_id)
                .map(LoadedWorkspaceRuntime::handle)
        };
        if let Some(runtime) = existing {
            self.touch(workspace_id).await;
            return Ok(runtime);
        }

        let _load = self.load_guard.lock().await;
        let existing = {
            let runtimes = self.runtimes.read().await;
            runtimes
                .get(&workspace_id)
                .map(LoadedWorkspaceRuntime::handle)
        };
        if let Some(runtime) = existing {
            self.touch(workspace_id).await;
            return Ok(runtime);
        }

        let scope = if workspace_id == LEGACY_WORKSPACE_ID {
            AccountScope::legacy()
        } else {
            AccountScope::for_workspace(workspace_id)
        };
        let state = load_workspace_state(self.persistence.for_workspace(scope)).await?;
        self.hydrate_from_shared_market(&state).await;
        let handle = {
            let mut runtimes = self.runtimes.write().await;
            runtimes.insert(
                workspace_id,
                LoadedWorkspaceRuntime {
                    state: state.clone(),
                    last_accessed_ms: Utc::now().timestamp_millis(),
                    // Preserve the legacy anonymous console's existing scanner
                    // behavior. Newly loaded authenticated workspaces are not
                    // scheduled until their strategy lifecycle is explicitly
                    // enabled by a later protected route.
                    auto_strategy_scheduled: workspace_id == LEGACY_WORKSPACE_ID,
                    active_handles: Arc::new(AtomicUsize::new(0)),
                },
            );
            runtimes
                .get(&workspace_id)
                .expect("newly inserted workspace runtime exists")
                .handle()
        };
        // Reconcile once more after registration so a market update that
        // arrived during the first hydration cannot leave this runtime behind
        // until the next ticker event.
        self.hydrate_from_shared_market(&state).await;
        Ok(handle)
    }

    pub async fn loaded_workspace_ids(&self) -> Vec<WorkspaceId> {
        let mut workspace_ids = self
            .runtimes
            .read()
            .await
            .keys()
            .copied()
            .collect::<Vec<_>>();
        workspace_ids.sort_by_key(|workspace_id| workspace_id.to_string());
        workspace_ids
    }

    pub async fn upsert_symbol(&self, symbol: SymbolSnapshot) {
        let Some(symbol) = self.market.upsert_symbol(symbol).await else {
            return;
        };
        for state in self.loaded_states().await {
            state.upsert_symbol(symbol.clone()).await;
        }
    }

    pub async fn try_update_latest_prices(
        &self,
        prices: Vec<(String, f64, i64)>,
    ) -> Result<(), PaperTransitionError> {
        let accepted = self.market.update_prices(prices).await;
        if accepted.is_empty() {
            return Ok(());
        }
        for state in self.loaded_states().await {
            state.try_update_latest_prices(accepted.clone()).await?;
        }
        Ok(())
    }

    pub async fn try_update_latest_prices_from_rest(
        &self,
        prices: Vec<(String, f64, i64)>,
    ) -> Result<(), PaperTransitionError> {
        let accepted = self.market.update_prices(prices).await;
        if accepted.is_empty() {
            return Ok(());
        }
        for state in self.loaded_states().await {
            state
                .try_update_latest_prices_from_rest(accepted.clone())
                .await?;
        }
        Ok(())
    }

    pub async fn mark_scan(&self, ts_ms: i64) -> Result<(), PaperTransitionError> {
        self.market.mark_scan(ts_ms).await;
        for state in self.loaded_states().await {
            state.mark_scan(ts_ms).await?;
        }
        Ok(())
    }

    pub async fn prepare_scan(&self) -> Result<(), PaperTransitionError> {
        for state in self.loaded_states().await {
            state.prepare_scan().await?;
        }
        Ok(())
    }

    /// Runs the same shared analysis snapshot against each loaded private
    /// workspace. A failure in one workspace is contained there so it cannot
    /// prevent another user's runtime from receiving the market update.
    pub async fn run_auto_strategy_for_symbol(
        &self,
        symbol: &SymbolSnapshot,
        config: AutoStrategyConfig,
    ) {
        for (workspace_id, state) in self.loaded_scheduled_states().await {
            if let Err(error) = state.run_auto_strategy_for_symbol(symbol, config).await {
                tracing::debug!(?error, %workspace_id, "workspace strategy evaluation failed");
            }
        }
    }

    pub async fn set_auto_strategy_scheduled(
        &self,
        workspace_id: WorkspaceId,
        scheduled: bool,
    ) -> bool {
        let mut runtimes = self.runtimes.write().await;
        let Some(runtime) = runtimes.get_mut(&workspace_id) else {
            return false;
        };
        runtime.auto_strategy_scheduled = scheduled;
        runtime.last_accessed_ms = Utc::now().timestamp_millis();
        true
    }

    pub async fn update_symbol_price_from_websocket(
        &self,
        inst_id: &str,
        price: f64,
        event_ts_ms: i64,
        received_at_ms: i64,
        max_lag_ms: i64,
    ) {
        self.market
            .update_prices(vec![(inst_id.to_string(), price, event_ts_ms)])
            .await;
        for state in self.loaded_states().await {
            state
                .update_symbol_price_from_websocket(
                    inst_id,
                    price,
                    event_ts_ms,
                    received_at_ms,
                    max_lag_ms,
                )
                .await;
        }
    }

    pub async fn set_websocket_connected(&self, connected: bool) {
        self.market.set_websocket_connected(connected).await;
        for state in self.loaded_states().await {
            state.set_websocket_connected(connected).await;
        }
    }

    pub async fn ticker_sync_inst_ids(&self, fixed_watchlist: &[String]) -> Vec<String> {
        let mut inst_ids = fixed_watchlist.iter().cloned().collect::<BTreeSet<_>>();
        for state in self.loaded_states().await {
            inst_ids.extend(state.open_position_inst_ids().await);
        }
        inst_ids.into_iter().collect()
    }

    /// Evict only runtimes with no open positions, no shadow strategies, and
    /// no scheduled automatic strategy.
    /// The durable PostgreSQL checkpoint remains the source of truth and the
    /// next authorized request recreates the state on demand.
    pub async fn evict_idle_before(&self, cutoff_ms: i64) -> Vec<WorkspaceId> {
        let candidates = self
            .runtimes
            .read()
            .await
            .iter()
            .filter_map(|(workspace_id, runtime)| {
                (runtime.last_accessed_ms <= cutoff_ms
                    && !runtime.auto_strategy_scheduled
                    && runtime.active_handles.load(Ordering::Acquire) == 0)
                    .then_some((*workspace_id, runtime.state.clone()))
            })
            .collect::<Vec<_>>();
        let mut evictable = HashSet::new();
        for (workspace_id, state) in candidates {
            if state.safe_to_evict().await {
                evictable.insert(workspace_id);
            }
        }
        if evictable.is_empty() {
            return Vec::new();
        }
        let mut runtimes = self.runtimes.write().await;
        let mut evicted = Vec::new();
        for workspace_id in evictable {
            let is_still_idle = runtimes
                .get(&workspace_id)
                .map(|runtime| {
                    runtime.last_accessed_ms <= cutoff_ms
                        && !runtime.auto_strategy_scheduled
                        && runtime.active_handles.load(Ordering::Acquire) == 0
                })
                .unwrap_or(false);
            if is_still_idle {
                runtimes.remove(&workspace_id);
                evicted.push(workspace_id);
            }
        }
        evicted
    }

    async fn touch(&self, workspace_id: WorkspaceId) {
        if let Some(runtime) = self.runtimes.write().await.get_mut(&workspace_id) {
            runtime.last_accessed_ms = Utc::now().timestamp_millis();
        }
    }

    async fn loaded_states(&self) -> Vec<RadarState> {
        self.runtimes
            .read()
            .await
            .values()
            .map(|runtime| runtime.state.clone())
            .collect()
    }

    async fn loaded_scheduled_states(&self) -> Vec<(WorkspaceId, RadarState)> {
        self.runtimes
            .read()
            .await
            .iter()
            .filter(|(_, runtime)| runtime.auto_strategy_scheduled)
            .map(|(workspace_id, runtime)| (*workspace_id, runtime.state.clone()))
            .collect()
    }

    async fn hydrate_from_shared_market(&self, state: &RadarState) {
        let snapshot = self.market.snapshot().await;
        let prices = snapshot.prices();
        let last_scan_at_ms = snapshot.last_scan_at_ms;
        let websocket_connected = snapshot.websocket_connected;
        for symbol in snapshot.symbols {
            state.upsert_symbol(symbol).await;
        }
        if !prices.is_empty() {
            state.update_latest_prices(prices).await;
        }
        state
            .synchronize_market_status(last_scan_at_ms, websocket_connected)
            .await;
    }
}

/// Builds one workspace-private paper runtime from its RLS-scoped repository.
pub async fn load_workspace_state(persistence: WorkspacePersistence) -> anyhow::Result<RadarState> {
    let identity = StrategyIdentity::restored_v3();
    let active_config = AutoStrategyConfig::default();
    let paper = match persistence.load_paper_state(&identity).await? {
        Some(state) => {
            anyhow::ensure!(
                state.strategy_identity() == &identity,
                "persisted paper checkpoint identity does not match restored v0.1.3"
            );
            persistence
                .persist_recovery_point(
                    &state,
                    "workspace_runtime_load",
                    Utc::now().timestamp_millis(),
                )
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
                "workspace_runtime_load",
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

fn valid_price(price: f64) -> bool {
    price > 0.0 && price.is_finite()
}
