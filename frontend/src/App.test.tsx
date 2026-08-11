import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { translations } from "./i18n";
import { ReviewPage } from "./ReviewPage";
import type {
  BtcMacroSnapshot,
  ChartSnapshot,
  DashboardSnapshot,
  FvgZone,
  PaperAccountSnapshot,
  PaperClosedPositionSnapshot,
  PaperTrade,
  SymbolSnapshot,
} from "./types";

const paper: PaperAccountSnapshot = {
  mode: "paper",
  initial_balance: 10000,
  strategy_version: "v0.1.3",
  parent_version: "v0.1.3",
  variant_id: "baseline",
  experiment_key: "v0.1.3/baseline",
  strategy_build_id: "legacy-v3-replay-2026-07-10",
  config_hash: "fixture-v3-config-hash",
  run_id: "v0.1.3-restored-paper-1",
  persistence: {
    status: "healthy",
    last_committed_at_ms: 1783660000000,
    last_error: null,
  },
  realized_pnl: 0,
  unrealized_pnl: 0,
  equity: 10000,
  used_margin: 0,
  available_balance: 10000,
  positions: [],
  trades: [],
};

const activePaper: PaperAccountSnapshot = {
  ...paper,
  strategy_version: "v0.1.3",
  strategy_build_id: "legacy-v3-replay-2026-07-10",
  config_hash: "fixture-v3-config-hash",
  run_id: "v0.1.3-restored-paper-1",
  persistence: {
    status: "healthy",
    last_committed_at_ms: 1783660000000,
    last_error: null,
  },
  realized_pnl: 207.58,
  unrealized_pnl: 42.86,
  equity: 10250.44,
  used_margin: 459.44,
  available_balance: 9791,
  total_fees: 4.2,
  total_trades: 3,
  closed_position_count: 2,
  winning_closed_position_count: 1,
  losing_closed_position_count: 1,
  win_rate: 0.5,
  average_holding_duration_ms: 1800000,
  average_closed_position_pnl: 89.36,
  average_winning_pnl: 236.94,
  average_losing_pnl: -58.22,
  profit_factor: 4.07,
  largest_winning_pnl: 236.94,
  largest_losing_pnl: -58.22,
  equity_history: [
    {
      timestamp_ms: 1782392800000,
      equity: 10000,
      realized_pnl: 0,
      unrealized_pnl: 0,
      open_positions_count: 1,
    },
    {
      timestamp_ms: 1782396400000,
      equity: 9941.78,
      realized_pnl: -58.22,
      unrealized_pnl: 0,
      open_positions_count: 1,
    },
    {
      timestamp_ms: 1782400000000,
      equity: 10250.44,
      realized_pnl: 207.58,
      unrealized_pnl: 42.86,
      open_positions_count: 2,
    },
  ],
  strategy_stats: [
    {
      strategy_name: "Scalping Optimization Design",
      strategy_version: "v0.1.3",
      total_trades: 3,
      closed_position_count: 2,
      winning_closed_position_count: 1,
      losing_closed_position_count: 1,
      win_rate: 0.5,
      realized_pnl: 178.72,
      total_fees: 4.2,
      first_trade_ts_ms: 1782392800000,
      last_trade_ts_ms: 1782400000000,
      running_duration_ms: 7200000,
      average_holding_duration_ms: 1800000,
      average_position_pnl: 89.36,
      profit_factor: 4.07,
      largest_winning_pnl: 236.94,
      largest_losing_pnl: -58.22,
    },
  ],
  positions: [
    {
      inst_id: "LAB-USDT-SWAP",
      side: "long",
      qty: 58.1395348837,
      entry_price: 17.2,
      mark_price: 17.9,
      margin: 100,
      leverage: 10,
      notional: 1000,
      unrealized_pnl: 40.7,
      pnl_pct: 0.407,
      opened_at_ms: 1782400000000,
      stop_loss: 16.942,
      take_profit: 17.544,
      primary_signal: "pattern_long",
      reason: "W bottom retest held near neckline",
      fee: 0.5,
      config_hash: "fixture-v3-config-hash",
    },
    {
      inst_id: "DOGE-USDT-SWAP",
      side: "short",
      qty: 1000,
      entry_price: 0.18,
      mark_price: 0.17784,
      margin: 180,
      leverage: 1,
      notional: 180,
      unrealized_pnl: 2.16,
      pnl_pct: 0.012,
      opened_at_ms: 1782400000000,
    },
  ],
  trades: [
    {
      id: 3,
      inst_id: "BREV-USDT-SWAP",
      side: "short",
      action: "close",
      price: 0.083787,
      qty: 2000,
      margin: 100,
      notional: 167.57,
      source: "scalping_optimization_design",
      strategy_name: "Scalping Optimization Design",
      strategy_version: "v0.1.3",
      reason: "scalping v0.1.3 take profit 132.68%",
      realized_pnl: 236.94,
      ts_ms: 1782400000000,
    },
    {
      id: 2,
      inst_id: "NES-USDT-SWAP",
      side: "short",
      action: "close",
      price: 0.218644,
      qty: 1000,
      margin: 100,
      notional: 218.64,
      source: "scalping_optimization_design",
      strategy_name: "Scalping Optimization Design",
      strategy_version: "v0.1.3",
      reason: "scalping v0.1.3 stop loss -30.12%",
      realized_pnl: -58.22,
      ts_ms: 1782396400000,
    },
    {
      id: 1,
      inst_id: "LAB-USDT-SWAP",
      side: "long",
      action: "open",
      price: 17.2,
      qty: 58.1395348837,
      margin: 100,
      notional: 1000,
      source: "scalping_optimization_design",
      strategy_name: "Scalping Optimization Design",
      strategy_version: "v0.1.3",
      reason: "scalping v0.1.3 trend long 82",
      realized_pnl: 0,
      ts_ms: 1782392800000,
    },
  ],
  position_history: [
    {
      id: 2,
      inst_id: "BREV-USDT-SWAP",
      side: "short",
      qty: 2000,
      entry_price: 0.089722,
      exit_price: 0.083787,
      margin: 100,
      leverage: 20,
      notional: 167.57,
      fees: 2.1,
      realized_pnl: 236.94,
      pnl_pct: 2.3694,
      opened_at_ms: 1782392800000,
      closed_at_ms: 1782400000000,
      duration_ms: 7200000,
      source: "scalping_optimization_design",
      strategy_name: "Scalping Optimization Design",
      strategy_version: "v0.1.3",
      primary_signal: "multiday_reversal_short",
      signal_tags: ["multiday", "extension", "reversal"],
      reason: "scalping v0.1.3 multiday extension reversal short 90",
      close_source: "scalping_optimization_design",
      close_reason: "scalping v0.1.3 take profit 132.68%",
    },
    {
      id: 1,
      inst_id: "NES-USDT-SWAP",
      side: "short",
      qty: 1000,
      entry_price: 0.215357,
      exit_price: 0.218644,
      margin: 100,
      leverage: 20,
      notional: 218.64,
      fees: 2.1,
      realized_pnl: -58.22,
      pnl_pct: -0.5822,
      opened_at_ms: 1782392800000,
      closed_at_ms: 1782396400000,
      duration_ms: 3600000,
      source: "scalping_optimization_design",
      strategy_name: "Scalping Optimization Design",
      strategy_version: "v0.1.3",
      primary_signal: "multiday_reversal_short",
      signal_tags: ["multiday", "extension", "reversal"],
      reason: "scalping v0.1.3 multiday extension reversal short 88",
      close_source: "scalping_optimization_design",
      close_reason: "scalping v0.1.3 stop loss -30.12%",
    },
  ],
};

const snapshot: DashboardSnapshot = {
  last_scan_at_ms: 1782400000000,
  websocket_connected: true,
  paper,
  symbols: [
    {
      inst_id: "LAB-USDT-SWAP",
      price: 17.2,
      change_5m_pct: -0.03,
      change_15m_pct: -0.07,
      change_1h_pct: -0.11,
      trend_score: {
        value: 84,
        direction: "short",
        reasons: ["15m move -7.0% aligns with 1h move -11.0%", "volume 3.1x"],
      },
      range_score: {
        value: 42,
        direction: "neutral",
        reasons: ["clear recent range"],
      },
      pool_tags: ["dynamic", "new_listing"],
      trigger_reason: "trend short 84: volume 3.1x",
      funding_rate: -0.003,
      fvgs: [
        {
          timeframe: "m15",
          direction: "short",
          start_ts_ms: 1782399100000,
          end_ts_ms: 1782400000000,
          lower: 16.2,
          upper: 16.8,
          gap_pct: 0.03,
          distance_pct: 0.02,
          filled: false,
        },
      ],
      levels: [
        {
          kind: "resistance",
          lower: 17.4,
          upper: 17.6,
          touches: 3,
          distance_pct: 0.015,
        },
      ],
      updated_at_ms: 1782400000000,
    },
    {
      inst_id: "DOGE-USDT-SWAP",
      price: 0.18,
      change_5m_pct: 0.002,
      change_15m_pct: 0.004,
      change_1h_pct: 0.01,
      trend_score: { value: 20, direction: "neutral", reasons: [] },
      range_score: { value: 82, direction: "long", reasons: ["near support"] },
      pool_tags: ["fixed"],
      trigger_reason: "range long 82: near support",
      funding_rate: null,
      fvgs: [],
      levels: [],
      updated_at_ms: 1782400000000,
    },
  ],
};

const chart: ChartSnapshot = {
  inst_id: "LAB-USDT-SWAP",
  timeframe: "m15",
  updated_at_ms: 1782400000000,
  candles: [
    {
      ts_ms: 1782399100000,
      open: 17.1,
      high: 17.4,
      low: 16.9,
      close: 17.2,
      volume: 100,
    },
  ],
  fvgs: [
    {
      timeframe: "m15",
      direction: "short",
      start_ts_ms: 1782399100000,
      end_ts_ms: 1782400000000,
      lower: 16.2,
      upper: 16.8,
      gap_pct: 0.03,
      distance_pct: 0.02,
      filled: false,
    },
  ],
};

function buildSymbol(index: number, overrides: Partial<SymbolSnapshot> = {}): SymbolSnapshot {
  const suffix = String(index).padStart(2, "0");
  return {
    inst_id: `PAGE-${suffix}-USDT-SWAP`,
    price: 100 + index,
    change_5m_pct: 0.001 * index,
    change_15m_pct: 0.002 * index,
    change_1h_pct: 0.003 * index,
    amplitude_24h_pct: 0.01 * index,
    trend_score: { value: 100 - index, direction: "long", reasons: [] },
    range_score: { value: 20 + index, direction: "neutral", reasons: [] },
    pool_tags: ["dynamic"],
    trigger_reason: `page symbol ${index}`,
    funding_rate: null,
    fvgs: [],
    levels: [],
    updated_at_ms: 1782400000000,
    ...overrides,
  };
}

function buildFvg(index: number): FvgZone {
  return {
    timeframe: index % 3 === 0 ? "h1" : index % 2 === 0 ? "m15" : "m5",
    direction: index % 2 === 0 ? "short" : "long",
    start_ts_ms: 1782399000000 + index * 60000,
    end_ts_ms: 1782399060000 + index * 60000,
    lower: 200 + index,
    upper: 200.5 + index,
    gap_pct: 0.01,
    distance_pct: index / 100,
    filled: false,
  };
}

function buildHistoryPosition(
  index: number,
  overrides: Partial<PaperClosedPositionSnapshot> = {},
): PaperClosedPositionSnapshot {
  const suffix = String(index).padStart(2, "0");
  const openedAtMs = 1782392800000 + index * 600000;
  const realizedPnl = index % 2 === 0 ? 20 + index : -10 - index;
  return {
    id: index,
    inst_id: `HIST-${suffix}-USDT-SWAP`,
    side: index % 2 === 0 ? "long" : "short",
    qty: 1000,
    entry_price: 1 + index / 100,
    exit_price: 1 + index / 100 + realizedPnl / 10000,
    margin: 100,
    leverage: 20,
    notional: 2000,
    fees: 2,
    realized_pnl: realizedPnl,
    pnl_pct: realizedPnl / 100,
    opened_at_ms: openedAtMs,
    closed_at_ms: openedAtMs + 600000,
    duration_ms: 600000,
    source: "scalping_optimization_design",
    strategy_name: "Scalping Optimization Design",
    strategy_version: "v0.1.3",
    reason: `history open ${index}`,
    close_source: "scalping_optimization_design",
    close_reason: `history close ${index}`,
    ...overrides,
  };
}

function analogWindow(startMs: number, days: number, drift: number) {
  const candles = Array.from({ length: days + 1 }, (_, index) => {
    const base = 100 + index * drift;
    return {
      ts_ms: startMs + index * 86400000,
      offset_days: index,
      open: base,
      high: base + 3,
      low: base - 3,
      close: base + 1,
      index_open: base,
      index_high: base + 3,
      index_low: base - 3,
      index_close: base + 1,
    };
  });
  return {
    start_ts_ms: candles[0].ts_ms,
    end_ts_ms: candles[candles.length - 1].ts_ms,
    final_return_pct: candles[candles.length - 1].index_close / 100 - 1,
    max_drawdown_pct: Math.min(...candles.map((candle) => candle.index_low / 100 - 1)),
    max_runup_pct: Math.max(...candles.map((candle) => candle.index_high / 100 - 1)),
    candles,
    path: candles.map((candle) => ({
      offset_days: candle.offset_days,
      return_pct: candle.index_close / 100 - 1,
    })),
  };
}

const macro = {
  asset: "BTC",
  updated_at_ms: 1782400000000,
  price: 60000,
  regime: "bear_market_rally",
  confidence: 80,
  summary: "bear market rally; cycle day 801",
  market_permission: {
    state: "reduced_risk",
    radar_policy: {
      altcoin_notify: false,
      max_priority: "medium",
      leverage_hint: "reduced",
    },
    allowed_behaviors: ["intraday_or_short_duration_only", "avoid_altcoin_overnight_exposure"],
    reasons: ["repair_rally_requires_short_duration_trades"],
  },
  cycle: {
    last_halving_ms: 1713571200000,
    next_halving_estimate_ms: 1839801600000,
    days_since_halving: 801,
    estimated_cycle_progress_pct: 0.55,
    cycle_year: 3,
    cycle_quarter: 9,
    phase: "late_cycle_distribution_window",
  },
  trend: {
    window_ath: 100000,
    window_ath_ts_ms: 1780000000000,
    drawdown_from_window_ath_pct: -0.4,
    ma_200w: 55000,
    price_vs_200w_pct: 0.09,
    weekly_ma200_status: "above_200w_ma",
    ma_50d: 62000,
    ma_200d: 70000,
    price_vs_50d_pct: -0.032,
    price_vs_200d_pct: -0.143,
    ma_50d_slope_30d_pct: 0.025,
    ma_200d_slope_30d_pct: -0.015,
    structure: "repair_rally",
  },
  momentum: {
    change_30d_pct: 0.05,
    change_90d_pct: 0.12,
    change_26w_pct: -0.2,
    volatility_90d_pct: 0.6,
  },
  events: [
    {
      id: "us_midterm_2026",
      title: "2026 US midterm elections",
      event_type: "us_midterm",
      date_ms: 1793664000000,
      days_to_event: 127,
      phase: "pre_election_background",
      impact_tags: ["policy_uncertainty"],
    },
  ],
  valuation_metrics: [
    {
      id: "ahr999",
      name: "AHR999",
      status: "data_source_pending",
      note: "requires external BTC valuation data source",
    },
  ],
  analogs: [
    {
      label: "bear_market_slow_rebound",
      score: 65,
      rationale: ["cycle_day=801", "drawdown=-40.0%"],
      components: [
        {
          label: "drawdown",
          points: 20,
          max_points: 25,
          detail: "-40.0% from window ATH",
        },
      ],
    },
  ],
  ahr999_history: {
    source: "self_calculated_okx",
    points: Array.from({ length: 25 }, (_, index) => ({
      ts_ms: 1780329600000 + index * 86400000,
      date: `2026/06/${String(index + 1).padStart(2, "0")}`,
      value: 0.35 + index * 0.01,
      btc_price: 58000 + index * 100,
      gma200: 74000 + index * 50,
      model_price: 160000 + index * 20,
      zone: index < 10 ? "deep_value" : "accumulation",
    })),
    bands: [
      {
        id: "deep_value",
        label: "AHR999 < 0.45",
        lower: null,
        upper: 0.45,
        days: 10,
        recommendation: "deep value zone; spot accumulation or very low leverage only",
      },
      {
        id: "accumulation",
        label: "0.45 <= AHR999 < 1.2",
        lower: 0.45,
        upper: 1.2,
        days: 15,
        recommendation: "accumulation zone; staged entries can be scored higher",
      },
      {
        id: "neutral",
        label: "1.2 <= AHR999 < 5",
        lower: 1.2,
        upper: 5,
        days: 0,
        recommendation: "neutral trend zone",
      },
      {
        id: "overheated",
        label: "AHR999 >= 5",
        lower: 5,
        upper: null,
        days: 0,
        recommendation: "overheated zone",
      },
    ],
  },
  analog_comparisons: [
    {
      timeframe_days: 30,
      current: analogWindow(1779811200000, 30, -0.15),
      cohort_stats: [],
      matches: [],
    },
    {
      timeframe_days: 90,
      current: analogWindow(1774627200000, 90, -0.13),
      cohort_stats: [
        {
          requested_size: 20,
          sample_size: 20,
          up_probability: 0.45,
          median_forward_return_pct: -0.0177,
          lower_quartile_forward_return_pct: -0.1565,
          median_forward_drawdown_pct: -0.1021,
          median_forward_runup_pct: 0.3055,
          score_floor: 67,
        },
      ],
      matches: [
        {
          id: "90-1609459200000",
          label: "after 90D 2021/01/01",
          score: 82,
          start_ts_ms: 1609459200000,
          end_ts_ms: 1617235200000,
          final_return_pct: -0.1,
          max_drawdown_pct: -0.2,
          max_runup_pct: 0.04,
          components: [
            {
              label: "path_shape",
              points: 39,
              max_points: 45,
              detail: "distance=3.00%",
            },
          ],
          lookback: analogWindow(1601683200000, 90, -0.12),
          forward: analogWindow(1609545600000, 90, 0.22),
          path: analogWindow(1609545600000, 90, 0.22).path,
        },
      ],
    },
  ],
  trading_bias: ["alts_rebounds_should_be_treated_as_lower_confidence_longs"],
} as BtcMacroSnapshot;

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
  document.documentElement.removeAttribute("data-theme");
});

function mockSnapshot(
  data: DashboardSnapshot = snapshot,
  strategyRuns: PaperAccountSnapshot[] = [data.paper],
) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => ({
      ok: true,
      json: async () => {
        if (String(input).includes("/chart")) {
          return chart;
        }
        if (String(input).includes("/macro/btc")) {
          return macro;
        }
        if (String(input).includes("/api/strategy/runs")) {
          return strategyRuns;
        }
        return data;
      },
    })),
  );
}

describe("App", () => {
  it("renders the radar title and connection status", async () => {
    mockSnapshot({ symbols: [], last_scan_at_ms: null, websocket_connected: false, paper });
    render(<App />);
    expect(await screen.findByTestId("figma-sidebar")).toHaveTextContent("CRYPTO");
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("Radar");
    await screen.findByText("暂无合约数据");
  });

  it("loads symbols and filters trend opportunities", async () => {
    mockSnapshot();
    render(<App />);

    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    expect(screen.getByTestId("monitor-terminal")).toBeInTheDocument();
    expect(screen.getByTestId("radar-terminal-table")).toHaveTextContent("信号");
    expect(screen.getByTestId("radar-terminal-table")).toHaveTextContent("24H AMP%");
    expect(screen.getByTestId("radar-terminal-table")).toHaveTextContent("Tags");
    expect(screen.getByTestId("radar-terminal-table")).toHaveTextContent("▼DN");
    expect(screen.getByTestId("radar-terminal-table")).toHaveTextContent("dynamic");
    expect(screen.getByTestId("monitor-live-count")).toHaveTextContent("实时 · 2 个合约");
    expect(screen.getByText("动态 / 新币")).toBeInTheDocument();
    expect(
      within(screen.getByTestId("radar-terminal-table")).getByText("DOGE-USDT-SWAP"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "趋势" }));

    expect(screen.getAllByText("LAB-USDT-SWAP").length).toBeGreaterThan(0);
    await waitFor(() => {
      expect(
        within(screen.getByTestId("radar-terminal-table")).queryByText("DOGE-USDT-SWAP"),
      ).not.toBeInTheDocument();
    });
  });

  it("keeps the Monitor symbol list scrollable instead of paginating the Figma table", async () => {
    const pagedSnapshot: DashboardSnapshot = {
      ...snapshot,
      symbols: Array.from({ length: 12 }, (_, index) => buildSymbol(index + 1)),
    };
    mockSnapshot(pagedSnapshot);

    render(<App />);
    expect((await screen.findAllByText("PAGE-01-USDT-SWAP")).length).toBeGreaterThan(0);
    const table = screen.getByTestId("radar-terminal-table");

    expect(table).toHaveTextContent("PAGE-10-USDT-SWAP");
    expect(table).toHaveTextContent("PAGE-11-USDT-SWAP");
    expect(table).toHaveTextContent("PAGE-12-USDT-SWAP");
    expect(screen.queryByTestId("monitor-pagination")).not.toBeInTheDocument();
    expect(screen.queryByTestId("symbol-detail-panel")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("row", { name: /PAGE-11-USDT-SWAP/ }));
    expect(screen.getByTestId("symbol-detail-panel")).toHaveTextContent("PAGE-11-USDT-SWAP");

    fireEvent.click(screen.getByRole("button", { name: "趋势" }));

    await waitFor(() => {
      expect(table).toHaveTextContent("PAGE-01-USDT-SWAP");
    });
  });

  it("keeps descending 24h amplitude ranking after Monitor filters with stable ties", async () => {
    const amplitudeSnapshot: DashboardSnapshot = {
      ...snapshot,
      symbols: [
        buildSymbol(1, { inst_id: "ETH-USDT-SWAP", amplitude_24h_pct: 0.03, pool_tags: ["fixed"] }),
        buildSymbol(2, { inst_id: "SOL-USDT-SWAP", amplitude_24h_pct: 0.12, pool_tags: ["fixed"] }),
        buildSymbol(3, { inst_id: "ADA-USDT-SWAP", amplitude_24h_pct: 0.12, pool_tags: ["fixed"] }),
      ],
    };
    mockSnapshot(amplitudeSnapshot);

    render(<App />);
    expect((await screen.findAllByText("ADA-USDT-SWAP")).length).toBeGreaterThan(0);

    const rows = within(screen.getByTestId("radar-terminal-table")).getAllByRole("row").slice(1);
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringContaining("ADA-USDT-SWAP"),
      expect.stringContaining("SOL-USDT-SWAP"),
      expect.stringContaining("ETH-USDT-SWAP"),
    ]);

    fireEvent.click(screen.getByRole("button", { name: "固定" }));
    const fixedRows = within(screen.getByTestId("radar-terminal-table")).getAllByRole("row").slice(1);
    expect(fixedRows.map((row) => row.textContent)).toEqual([
      expect.stringContaining("ADA-USDT-SWAP"),
      expect.stringContaining("SOL-USDT-SWAP"),
      expect.stringContaining("ETH-USDT-SWAP"),
    ]);
  });

  it("paginates long FVG lists in the symbol detail panel", async () => {
    const fvgSnapshot: DashboardSnapshot = {
      ...snapshot,
      symbols: [
        buildSymbol(1, {
          fvgs: Array.from({ length: 7 }, (_, index) => buildFvg(index + 1)),
        }),
      ],
    };
    mockSnapshot(fvgSnapshot);

    render(<App />);
    expect((await screen.findAllByText("PAGE-01-USDT-SWAP")).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("row", { name: /PAGE-01-USDT-SWAP/ }));
    const fvgList = screen.getByTestId("fvg-zone-list");

    expect(screen.getByTestId("fvg-pagination")).toHaveTextContent("第 1 / 2 页");
    expect(fvgList).toHaveTextContent("201.00-201.50");
    expect(fvgList).toHaveTextContent("205.00-205.50");
    expect(fvgList).not.toHaveTextContent("206.00-206.50");

    fireEvent.click(within(screen.getByTestId("fvg-pagination")).getByRole("button", { name: "下一页" }));

    expect(fvgList).toHaveTextContent("206.00-206.50");
    expect(fvgList).toHaveTextContent("207.00-207.50");
    expect(fvgList).not.toHaveTextContent("201.00-201.50");
  });

  it("uses Figma task rail pages and keeps radar filters inside Monitor", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    expect(screen.getByTestId("terminal-shell")).toBeInTheDocument();
    expect(screen.getByTestId("terminal-market-tape")).toHaveTextContent("LAB-USDT-SWAP");
    expect(screen.getByTestId("terminal-market-tape")).toHaveTextContent("DOGE-USDT-SWAP");
    expect(screen.getByTestId("terminal-live-status")).toHaveTextContent("LIVE");
    expect(screen.getByTestId("terminal-quick-stats")).toHaveTextContent("持仓 2");
    expect(screen.getByTestId("terminal-quick-stats")).toHaveTextContent("信号 2");
    expect(screen.getByTestId("terminal-quick-stats")).toHaveTextContent("浮盈 +42.86 USDT");

    const taskRail = screen.getByRole("navigation", { name: "主导航" });
    expect(taskRail).toHaveTextContent("监控");
    expect(taskRail).toHaveTextContent("交易");
    expect(taskRail).toHaveTextContent("策略");
    expect(taskRail).toHaveTextContent("复盘");
    expect(taskRail).toHaveTextContent("宏观");
    expect(screen.getByRole("button", { name: "监控" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("button", { name: "趋势" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "交易" }));

    expect(screen.getByRole("heading", { name: "模拟盘" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "趋势" })).not.toBeInTheDocument();
    expect(screen.getByText("当前持仓")).toBeInTheDocument();
  });

  it("matches the Figma radar shell structure before a symbol is selected", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    expect(screen.getByTestId("figma-sidebar")).toHaveTextContent("CRYPTO");
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("Radar");
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("持仓 2");
    expect(screen.getByTestId("figma-statbar").querySelectorAll(".figma-stat-card")).toHaveLength(5);
    expect(screen.getByTestId("figma-radar-tabs")).toHaveTextContent("实时 · 2 个合约");
    expect(screen.getByTestId("radar-terminal-table")).toHaveTextContent("SYMBOL");
    expect(screen.queryByTestId("symbol-detail-panel")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("row", { name: /LAB-USDT-SWAP/ }));

    expect(screen.getByTestId("symbol-detail-panel")).toHaveClass("figma-symbol-detail");
    expect(screen.getByTestId("symbol-detail-panel")).toHaveTextContent("LAB-USDT");
  });

  it("shows all current positions on the Trade page and preloads the selected Monitor symbol", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("row", { name: /DOGE-USDT-SWAP/ }));
    fireEvent.click(screen.getByRole("button", { name: "去交易" }));

    expect(screen.getByRole("heading", { name: "模拟盘" })).toBeInTheDocument();
    expect(screen.getByTestId("trade-page")).toHaveTextContent("LAB-USDT-SWAP");
    expect(screen.getByTestId("trade-page")).toHaveTextContent("DOGE-USDT-SWAP");
    expect(screen.getByTestId("trade-page")).toHaveTextContent("v0.1.3");
    expect(screen.getByTestId("trade-page")).toHaveTextContent(
      "legacy-v3-replay-2026-07-10",
    );
    expect(screen.getByTestId("trade-page")).toHaveTextContent("已持久化");
    expect(screen.getByTestId("trade-page")).toHaveTextContent("SL");
    expect(screen.getByTestId("trade-page")).toHaveTextContent("TP");
    expect(screen.getByTestId("trade-page")).toHaveTextContent("pattern_long");
    expect(screen.getByLabelText("交易合约")).toHaveValue("DOGE-USDT-SWAP");
    expect(screen.getByText("全部当前持仓")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "模拟卖出 / 开空" })).toBeInTheDocument();
  });

  it("keeps the selected shadow account across Review and Trade without exposing Baseline orders", async () => {
    const shadowPaper: PaperAccountSnapshot = {
      ...activePaper,
      mode: "shadow",
      strategy_version: "v0.1.3/session_execution_guard",
      parent_version: "v0.1.3",
      variant_id: "session_execution_guard",
      experiment_key: "v0.1.3/session_execution_guard",
      strategy_build_id: "session-execution-guard-shadow-v1",
      config_hash: "shadow-config-hash",
      run_id: "v0.1.3-session-execution-guard-shadow-1",
      realized_pnl: -5,
      unrealized_pnl: -25,
      equity: 9970,
      used_margin: 300,
      available_balance: 9670,
      positions: [
        {
          ...activePaper.positions[0],
          inst_id: "SHADOW-OPEN-USDT-SWAP",
          margin: 300,
          unrealized_pnl: -25,
        },
      ],
      trades: [
        {
          ...activePaper.trades[0],
          id: 1,
          inst_id: "SHADOW-OPEN-USDT-SWAP",
          strategy_version: "v0.1.3/session_execution_guard",
        },
      ],
      position_history: [],
      strategy_stats: [],
    };
    mockSnapshot(
      { ...snapshot, paper: activePaper },
      [activePaper, shadowPaper],
    );

    render(<App />);
    await screen.findAllByText("LAB-USDT-SWAP");
    fireEvent.click(screen.getByRole("button", { name: "复盘" }));

    const strategyTable = await screen.findByTestId("paper-strategy-stats");
    fireEvent.click(
      within(strategyTable)
        .getByText("V3 Session Execution Guard")
        .closest("tr")!,
    );
    expect(screen.getByTestId("review-open-positions")).toHaveTextContent(
      "SHADOW-OPEN-USDT-SWAP",
    );

    fireEvent.click(screen.getByRole("button", { name: "交易" }));

    const tradePage = screen.getByTestId("trade-page");
    expect(tradePage).toHaveTextContent(
      "v0.1.3-session-execution-guard-shadow-1",
    );
    expect(tradePage).toHaveTextContent("SHADOW-OPEN-USDT-SWAP");
    expect(tradePage).not.toHaveTextContent("legacy-v3-replay-2026-07-10");
    expect(tradePage).toHaveTextContent("Shadow 只读");
    expect(tradePage).toHaveTextContent("手动开仓和平仓不会写入 Baseline");
    expect(screen.getByTestId("terminal-quick-stats")).toHaveTextContent("持仓 1");
    expect(screen.getByTestId("terminal-quick-stats")).toHaveTextContent(
      "浮盈 -25.00 USDT",
    );
    expect(screen.getByRole("button", { name: "模拟买入 / 开多" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "模拟卖出 / 开空" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "模拟平仓" })).toBeDisabled();
  });

  it("opens the full decision reason from the current-position table", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "交易" }));

    fireEvent.click(screen.getByRole("button", { name: "查看 LAB-USDT-SWAP 原因详情" }));

    const dialog = screen.getByRole("dialog", { name: "LAB-USDT-SWAP 原因详情" });
    expect(dialog).toHaveTextContent("pattern_long");
    expect(dialog).toHaveTextContent("W bottom retest held near neckline");

    fireEvent.click(within(dialog).getByRole("button", { name: "关闭原因详情" }));
    expect(screen.queryByRole("dialog", { name: "LAB-USDT-SWAP 原因详情" })).not.toBeInTheDocument();
  });

  it("shows live strategy signal attribution separately from Review", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "策略" }));

    expect(screen.getByTestId("strategy-page")).toHaveTextContent("信号归因");
    expect(screen.getByTestId("strategy-page")).toHaveTextContent("特征分析");
    expect(screen.getByTestId("strategy-page")).toHaveTextContent("trend short 84: volume 3.1x");
    expect(screen.getByTestId("strategy-page")).toHaveTextContent("15m move -7.0% aligns with 1h move -11.0%");
    expect(screen.getByTestId("strategy-page")).toHaveTextContent("near support");
    expect(screen.queryByTestId("review-page")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "复盘" }));

    expect(screen.getByTestId("review-page")).toBeInTheDocument();
    expect(screen.queryByTestId("strategy-page")).not.toBeInTheDocument();
  });

  it("switches Strategy local tabs between attribution and feature analysis", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "策略" }));

    const strategyPage = screen.getByTestId("strategy-page");
    const attributionTab = within(strategyPage).getByRole("tab", { name: "信号归因" });
    const featureTab = within(strategyPage).getByRole("tab", { name: "特征分析" });
    expect(within(strategyPage).getAllByRole("tab")).toHaveLength(2);

    expect(attributionTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("strategy-attribution-panel")).toHaveTextContent("trend short 84: volume 3.1x");
    expect(screen.queryByTestId("strategy-feature-panel")).not.toBeInTheDocument();

    fireEvent.click(featureTab);

    expect(featureTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent("特征分析");
    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent(
      "统计每个特征的命中次数、平均主评分和多空分布",
    );
    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent(
      "不代表该特征已经通过历史盈亏验证",
    );
    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent("near support");
    expect(screen.queryByTestId("strategy-attribution-panel")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("menuitemradio", { name: "EN" }));

    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent("Feature analysis");
    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent(
      "Counts each feature's hits, average primary score, and long/short distribution",
    );
    expect(screen.getByTestId("strategy-feature-panel")).toHaveTextContent(
      "does not mean the feature has been validated by historical PnL",
    );

    expect(screen.queryByRole("tab", { name: /Shadow/i })).not.toBeInTheDocument();
  });

  it("shows Review performance and trade records without Monitor filters", async () => {
    mockSnapshot({ ...snapshot, paper: activePaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "复盘" }));

    expect(screen.getByRole("heading", { name: "策略复盘" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "趋势" })).not.toBeInTheDocument();
    expect(screen.getByTestId("review-page")).toHaveTextContent("已实现盈亏");
    expect(screen.getByTestId("review-page")).toHaveTextContent("+207.58 USDT");
    expect(screen.getByTestId("review-page")).toHaveTextContent("初始资金");
    expect(screen.getByTestId("review-page")).toHaveTextContent("10,000.00 USDT");
    expect(screen.getByTestId("review-page")).toHaveTextContent("权益");
    expect(screen.getByTestId("review-page")).toHaveTextContent("10,250.44 USDT");
    expect(screen.getByTestId("review-page")).toHaveTextContent("可用");
    expect(screen.getByTestId("review-page")).toHaveTextContent("9,791.00 USDT");
    expect(screen.getByTestId("review-page")).toHaveTextContent("占用保证金");
    expect(screen.getByTestId("review-page")).toHaveTextContent("459.44 USDT");
    expect(screen.getByTestId("review-page")).toHaveTextContent("收益率");
    expect(screen.getByTestId("review-page")).toHaveTextContent("2.50%");
    expect(screen.getByTestId("review-page")).toHaveTextContent("胜率");
    expect(screen.getByTestId("review-page")).toHaveTextContent("50.00%");
    expect(screen.getByTestId("review-page")).toHaveTextContent("亏损单");
    expect(screen.getByTestId("review-page")).toHaveTextContent("平均持仓");
    expect(screen.getByTestId("review-page")).toHaveTextContent("30m");
    expect(screen.getByTestId("review-page")).toHaveTextContent("平均单笔盈亏");
    expect(screen.getByTestId("review-page")).toHaveTextContent("+89.36 USDT");
    expect(screen.getByTestId("review-page")).not.toHaveTextContent("暂不可用");
    expect(screen.getByRole("heading", { name: "账户权益曲线" })).toBeInTheDocument();
    const accountEquityChart = screen.getByTestId("review-equity-recharts");
    expect(accountEquityChart).toHaveAttribute("data-point-count", "3");
    expect(Number(accountEquityChart.getAttribute("data-y-axis-min"))).toBeGreaterThan(9_000);
    expect(Number(accountEquityChart.getAttribute("data-y-axis-min"))).toBeLessThan(9_941.78);
    expect(Number(accountEquityChart.getAttribute("data-y-axis-max"))).toBeGreaterThan(10_250.44);
    expect(Number(accountEquityChart.getAttribute("data-y-axis-max"))).toBeLessThan(11_000);
    expect(screen.getByTestId("review-equity-curve")).toHaveTextContent("最高权益");
    expect(screen.getByTestId("review-equity-curve")).toHaveTextContent("10,250.44 USDT");
    expect(screen.getByTestId("review-equity-curve")).toHaveTextContent("最低权益");
    expect(screen.getByTestId("review-equity-curve")).toHaveTextContent("9,941.78 USDT");
    expect(screen.queryByTestId("review-realized-recharts")).not.toBeInTheDocument();
    expect(screen.getByTestId("paper-strategy-stats")).toHaveTextContent("Scalping Optimization Design");
    expect(screen.getByTestId("review-page")).toHaveTextContent("历史持仓");

    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));
    expect(screen.getByTestId("paper-strategy-stats")).toHaveTextContent("收益率");
    expect(screen.getByTestId("paper-strategy-stats")).toHaveTextContent("均持仓");
    expect(screen.getByTestId("paper-strategy-stats")).toHaveTextContent("状态");
    expect(screen.getByTestId("paper-strategy-stats")).toHaveTextContent("ACTIVE");
    fireEvent.click(screen.getByRole("row", { name: /Scalping Optimization Design v0\.1\.3/ }));
    expect(screen.getByTestId("paper-strategy-curve")).toHaveTextContent("v0.1.3");
    expect(screen.getByTestId("paper-strategy-curve")).toHaveTextContent("2.50%");
    const strategyCurve = screen.getByTestId("paper-strategy-curve");
    expect(within(strategyCurve).getByRole("button", { name: "1D" })).toBeInTheDocument();
    expect(within(strategyCurve).getByRole("button", { name: "7D" })).toBeInTheDocument();
    expect(within(strategyCurve).getByRole("button", { name: "ALL" })).toBeInTheDocument();
    const strategyCurveChart = screen.getByTestId("paper-strategy-recharts");
    expect(strategyCurveChart).toBeInTheDocument();
    expect(screen.getByTestId("paper-strategy-axis-summary")).toHaveTextContent("时间轴");
    fireEvent.click(within(strategyCurve).getByRole("button", { name: "1D" }));
    expect(screen.getByTestId("paper-strategy-axis-summary")).toHaveTextContent("时间轴 · 10分钟");
    expect(strategyCurveChart).toHaveAttribute("data-axis-step-ms", String(10 * 60 * 1_000));
    fireEvent.click(within(strategyCurve).getByRole("button", { name: "7D" }));
    expect(screen.getByTestId("paper-strategy-axis-summary")).toHaveTextContent("时间轴 · 1小时");
    expect(strategyCurveChart).toHaveAttribute("data-axis-step-ms", String(60 * 60 * 1_000));
    fireEvent.click(within(strategyCurve).getByRole("button", { name: "30D" }));
    expect(screen.getByTestId("paper-strategy-axis-summary")).toHaveTextContent("时间轴 · 4小时");
    expect(strategyCurveChart).toHaveAttribute("data-axis-step-ms", String(4 * 60 * 60 * 1_000));
    fireEvent.click(within(strategyCurve).getByRole("button", { name: "90D" }));
    expect(screen.getByTestId("paper-strategy-axis-summary")).toHaveTextContent("时间轴 · 12小时");
    expect(strategyCurveChart).toHaveAttribute("data-axis-step-ms", String(12 * 60 * 60 * 1_000));
    expect(screen.getByTestId("paper-strategy-recharts")).toHaveTextContent("权益增长");
    expect(screen.getByTestId("paper-strategy-recharts")).toHaveTextContent("权益回撤");
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent("信号归因");
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent("策略医生");
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent("PRIMARY SIGNAL");
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent("Multiday Reversal");
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent("+178.72 USDT");

    expect(
      screen.getByRole("button", { name: "查看 Multiday Reversal 归因详情" }),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("row", { name: "查看 Multiday Reversal 归因详情" }),
    );

    const attributionDialog = screen.getByRole("dialog", {
      name: "Multiday Reversal 归因详情",
    });
    expect(attributionDialog).toHaveTextContent("信号组合");
    expect(attributionDialog).toHaveTextContent("multiday_reversal_short");
    expect(attributionDialog).toHaveTextContent("交易样本明细");
    expect(attributionDialog).toHaveTextContent("BREV-USDT-SWAP");
    expect(attributionDialog).toHaveTextContent(
      "scalping v0.1.3 multiday extension reversal short 90",
    );
    expect(attributionDialog).toHaveTextContent("scalping v0.1.3 take profit 132.68%");
    expect(attributionDialog).toHaveTextContent("NES-USDT-SWAP");
    expect(attributionDialog).toHaveTextContent("scalping v0.1.3 stop loss -30.12%");

    fireEvent.click(
      within(attributionDialog).getByRole("button", { name: "关闭归因详情" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Multiday Reversal 归因详情" }),
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "历史持仓" }));
    expect(screen.getByLabelText("历史持仓币种")).toBeInTheDocument();
    expect(screen.getByLabelText("开仓开始时间")).toBeInTheDocument();
    expect(screen.getByLabelText("平仓结束时间")).toBeInTheDocument();
    expect(screen.getByLabelText("历史持仓版本")).toBeInTheDocument();
    expect(screen.getByTestId("review-page")).toHaveTextContent("scalping v0.1.3 take profit 132.68%");
    expect(screen.getAllByText(/BREV-USDT-SWAP/).length).toBeGreaterThan(0);
    fireEvent.change(screen.getByLabelText("历史持仓币种"), { target: { value: "nes" } });
    expect(screen.getByTestId("review-page")).toHaveTextContent("BREV-USDT-SWAP");
    fireEvent.click(screen.getByRole("button", { name: "搜索" }));
    expect(screen.getByTestId("review-page")).toHaveTextContent("NES-USDT-SWAP");
    expect(screen.getByTestId("review-page")).not.toHaveTextContent("BREV-USDT-SWAP");
    fireEvent.click(screen.getByRole("button", { name: "重置" }));
    expect(screen.getByTestId("review-page")).toHaveTextContent("BREV-USDT-SWAP");
    const afterBrevOpenedBeforeClosed = new Date(
      1782398200000 - new Date(1782398200000).getTimezoneOffset() * 60000,
    ).toISOString().slice(0, 16);
    fireEvent.change(screen.getByLabelText("开仓开始时间"), {
      target: { value: afterBrevOpenedBeforeClosed },
    });
    fireEvent.click(screen.getByRole("button", { name: "搜索" }));
    expect(screen.getByTestId("review-page")).not.toHaveTextContent("BREV-USDT-SWAP");
  });

  it("groups strategy attribution by stored primary signal instead of session tags", () => {
    const positionHistory = (activePaper.position_history ?? []).map((position, index) => ({
      ...position,
      open_tags: [
        {
          kind: index === 0 ? "time_risk_us_open" : "time_risk_us_data",
          label: index === 0 ? "US equity open risk" : "US data risk",
          score_impact: index === 0 ? -18 : -15,
          reason: "session context must not replace the stored primary signal",
          ts_ms: position.opened_at_ms,
        },
      ],
    }));

    render(
      <ReviewPage
        copy={translations.zh}
        paper={{ ...activePaper, position_history: positionHistory }}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));

    const strategyDoctor = screen.getByTestId("paper-strategy-doctor");
    expect(strategyDoctor).toHaveTextContent("Multiday Reversal");
    expect(strategyDoctor).toHaveTextContent("+178.72 USDT");
    expect(
      within(strategyDoctor).getByRole("button", {
        name: "查看 Multiday Reversal 归因详情",
      }),
    ).toBeInTheDocument();
    expect(strategyDoctor).not.toHaveTextContent("US equity open risk");
    expect(strategyDoctor).not.toHaveTextContent("US data risk");
  });

  it("groups research variants under their parent strategy version", () => {
    const baselineStats = {
      ...(activePaper.strategy_stats ?? [])[0],
      parent_version: "v0.1.3",
      variant_id: "baseline",
      experiment_key: "v0.1.3/baseline",
    };
    const shadowStats = {
      ...baselineStats,
      strategy_version: "v0.1.3/signal_context_guard",
      variant_id: "signal_context_guard",
      experiment_key: "v0.1.3/signal_context_guard",
      closed_position_count: 0,
      realized_pnl: 0,
    };

    render(
      <ReviewPage
        copy={translations.zh}
        paper={{ ...activePaper, strategy_stats: [baselineStats, shadowStats] }}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));

    const table = screen.getByTestId("paper-strategy-stats");
    expect(within(table).getByRole("button", { name: "v0.1.3 子策略" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(table).toHaveTextContent("V3 Baseline");
    expect(table).toHaveTextContent("V3 Signal Context Guard");

    fireEvent.click(within(table).getByRole("button", { name: "v0.1.3 子策略" }));
    expect(table).not.toHaveTextContent("V3 Baseline");
    expect(table).not.toHaveTextContent("V3 Signal Context Guard");
  });

  it("switches every review dataset by experiment key and run id", () => {
    const baselineHistory = activePaper.position_history ?? [];
    const baselineTrades = activePaper.trades;
    const shadowTrade: PaperTrade = {
      ...baselineTrades[0],
      id: 1,
      inst_id: "SHADOW-USDT-SWAP",
      strategy_version: "v0.1.3/session_execution_guard",
      realized_pnl: -500,
    };
    const shadowPaper: PaperAccountSnapshot = {
      ...activePaper,
      mode: "shadow",
      strategy_version: "v0.1.3/session_execution_guard",
      parent_version: "v0.1.3",
      variant_id: "session_execution_guard",
      experiment_key: "v0.1.3/session_execution_guard",
      strategy_build_id: "session-guard-review-test-build",
      config_hash: "session-guard-review-test-config",
      run_id: "v0.1.3-session-guard-shadow-1",
      realized_pnl: -500,
      unrealized_pnl: -25,
      equity: 9475,
      used_margin: 400,
      available_balance: 9075,
      total_fees: 7.5,
      total_trades: 1,
      closed_position_count: 1,
      winning_closed_position_count: 0,
      losing_closed_position_count: 1,
      win_rate: 0,
      average_closed_position_pnl: -500,
      largest_winning_pnl: null,
      largest_losing_pnl: -500,
      positions: [
        {
          ...activePaper.positions[0],
          inst_id: "SHADOW-OPEN-USDT-SWAP",
          unrealized_pnl: -25,
        },
      ],
      position_history: [
        {
          ...baselineHistory[0],
          id: 1,
          inst_id: "SHADOW-CLOSED-USDT-SWAP",
          strategy_version: "v0.1.3/session_execution_guard",
          primary_signal: "shadow_session_guard",
          realized_pnl: -500,
        },
      ],
      trades: [shadowTrade],
      equity_history: [
        {
          timestamp_ms: 1782392800000,
          equity: 10000,
          realized_pnl: 0,
          unrealized_pnl: 0,
          open_positions_count: 0,
        },
        {
          timestamp_ms: 1782400000000,
          equity: 9475,
          realized_pnl: -500,
          unrealized_pnl: -25,
          open_positions_count: 1,
        },
      ],
      equity_curves: undefined,
      strategy_stats: [
        {
          ...(activePaper.strategy_stats ?? [])[0],
          strategy_version: "v0.1.3/session_execution_guard",
          parent_version: "v0.1.3",
          variant_id: "session_execution_guard",
          experiment_key: "v0.1.3/session_execution_guard",
          total_trades: 1,
          closed_position_count: 1,
          winning_closed_position_count: 0,
          losing_closed_position_count: 1,
          win_rate: 0,
          realized_pnl: -500,
          total_fees: 7.5,
          average_position_pnl: -500,
          largest_winning_pnl: null,
          largest_losing_pnl: -500,
        },
      ],
    };

    render(
      <ReviewPage
        copy={translations.zh}
        paper={activePaper}
        strategyRuns={[activePaper, shadowPaper]}
      />,
    );

    const table = screen.getByTestId("paper-strategy-stats");
    fireEvent.click(within(table).getByText("V3 Session Execution Guard").closest("tr")!);

    const reviewPage = screen.getByTestId("review-page");
    expect(reviewPage).toHaveTextContent("9,475.00 USDT");
    expect(screen.getByTestId("review-open-positions")).toHaveTextContent(
      "SHADOW-OPEN-USDT-SWAP",
    );
    expect(screen.getByTestId("review-equity-curve")).toHaveTextContent("9,475.00 USDT");

    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));
    expect(screen.getByTestId("paper-strategy-curve")).toHaveTextContent("9,475.00 USDT");
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent(
      "Shadow Session Guard",
    );

    fireEvent.click(screen.getByRole("button", { name: "历史持仓" }));
    expect(reviewPage).toHaveTextContent("SHADOW-CLOSED-USDT-SWAP");
    expect(reviewPage).not.toHaveTextContent("BREV-USDT-SWAP");

    fireEvent.click(screen.getByRole("button", { name: "成交记录" }));
    expect(reviewPage).toHaveTextContent("SHADOW-USDT-SWAP");
    expect(reviewPage).not.toHaveTextContent("LAB-USDT-SWAP");
  });

  it("shows the v0.1.3 equity curve while positions are open and no trade is closed", async () => {
    const openOnlyPaper: PaperAccountSnapshot = {
      ...paper,
      equity: 10004,
      unrealized_pnl: 4,
      available_balance: 9504,
      used_margin: 500,
      positions: [activePaper.positions[0]],
      position_history: [],
      strategy_stats: [],
      equity_history: [
        {
          timestamp_ms: 1782392800000,
          equity: 10000,
          realized_pnl: 0,
          unrealized_pnl: 0,
          open_positions_count: 0,
        },
        {
          timestamp_ms: 1782400000000,
          equity: 10004,
          realized_pnl: 0,
          unrealized_pnl: 4,
          open_positions_count: 1,
        },
      ],
    };
    mockSnapshot({ ...snapshot, paper: openOnlyPaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "复盘" }));
    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));

    const curve = screen.getByTestId("paper-strategy-curve");
    expect(curve).toHaveTextContent("v0.1.3 权益资金曲线");
    expect(curve).toHaveTextContent("当前权益");
    expect(curve).toHaveTextContent("10,004.00 USDT");
    expect(curve).toHaveTextContent("权益变化");
    expect(curve).toHaveTextContent("+4.00 USDT");
    expect(curve).not.toHaveTextContent("该版本暂无已平仓记录");
    expect(screen.getByTestId("paper-strategy-recharts")).toBeInTheDocument();
    expect(screen.getByTestId("paper-strategy-doctor")).toHaveTextContent("暂无可归因信号");
  });

  it("keeps the strategy equity chart mounted when a live snapshot advances", () => {
    const { rerender } = render(<ReviewPage copy={translations.zh} paper={activePaper} />);
    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));

    const chartBefore = screen
      .getByTestId("paper-strategy-recharts")
      .querySelector(".recharts-wrapper");
    expect(chartBefore).not.toBeNull();

    const equityHistory = activePaper.equity_history ?? [];
    const latestPoint = equityHistory[equityHistory.length - 1];
    expect(latestPoint).toBeDefined();
    const advancedPaper: PaperAccountSnapshot = {
      ...activePaper,
      equity: 10275.44,
      unrealized_pnl: 67.86,
      equity_history: [
        ...equityHistory,
        {
          ...latestPoint!,
          timestamp_ms: latestPoint!.timestamp_ms + 60_000,
          equity: 10275.44,
          unrealized_pnl: 67.86,
        },
      ],
    };

    rerender(<ReviewPage copy={translations.zh} paper={advancedPaper} />);

    const chartAfter = screen
      .getByTestId("paper-strategy-recharts")
      .querySelector(".recharts-wrapper");
    expect(chartAfter).toBe(chartBefore);
  });

  it("anchors a one-snapshot account equity curve at the initial balance", async () => {
    const oneSnapshotPaper: PaperAccountSnapshot = {
      ...activePaper,
      equity: 10020.07,
      realized_pnl: 20.07,
      unrealized_pnl: 0,
      positions: [],
      equity_history: [
        {
          timestamp_ms: 1782400000000,
          equity: 10020.07,
          realized_pnl: 20.07,
          unrealized_pnl: 0,
          open_positions_count: 0,
        },
      ],
    };
    mockSnapshot({ ...snapshot, paper: oneSnapshotPaper });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "复盘" }));

    const curve = screen.getByTestId("review-equity-curve");
    expect(curve).toHaveTextContent("账户权益曲线");
    expect(curve).toHaveTextContent("初始资金");
    expect(curve).toHaveTextContent("10,000.00 USDT");
    expect(curve).toHaveTextContent("当前权益");
    expect(curve).toHaveTextContent("10,020.07 USDT");
    expect(screen.getByTestId("review-equity-recharts")).toHaveAttribute("data-point-count", "2");
  });

  it("uses the selected OHLC equity bucket series and includes intrabucket highs and lows", () => {
    const bucketPaper: PaperAccountSnapshot = {
      ...activePaper,
      equity: 10120,
      realized_pnl: 80,
      unrealized_pnl: 40,
      equity_history: [],
      equity_curves: {
        "1d": [
          {
            bucket_start_ms: 1_800_000_000_000,
            bucket_size_ms: 600_000,
            open_equity: 10000,
            high_equity: 10020,
            low_equity: 9990,
            close_equity: 10000,
            realized_pnl: 0,
            unrealized_pnl: 0,
            open_positions_count: 0,
          },
          {
            bucket_start_ms: 1_800_000_600_000,
            bucket_size_ms: 600_000,
            open_equity: 10000,
            high_equity: 10140,
            low_equity: 10010,
            close_equity: 10080,
            realized_pnl: 60,
            unrealized_pnl: 20,
            open_positions_count: 2,
          },
        ],
        "7d": [
          {
            bucket_start_ms: 1_799_996_400_000,
            bucket_size_ms: 3_600_000,
            open_equity: 10000,
            high_equity: 10030,
            low_equity: 9800,
            close_equity: 10000,
            realized_pnl: 0,
            unrealized_pnl: 0,
            open_positions_count: 0,
          },
          {
            bucket_start_ms: 1_800_000_000_000,
            bucket_size_ms: 3_600_000,
            open_equity: 10000,
            high_equity: 10300,
            low_equity: 9990,
            close_equity: 10100,
            realized_pnl: 80,
            unrealized_pnl: 20,
            open_positions_count: 2,
          },
        ],
        all: [
          {
            bucket_start_ms: 1_799_971_200_000,
            bucket_size_ms: 86_400_000,
            open_equity: 10000,
            high_equity: 10040,
            low_equity: 9950,
            close_equity: 10000,
            realized_pnl: 0,
            unrealized_pnl: 0,
            open_positions_count: 0,
          },
          {
            bucket_start_ms: 1_800_057_600_000,
            bucket_size_ms: 86_400_000,
            open_equity: 10000,
            high_equity: 10180,
            low_equity: 9990,
            close_equity: 10120,
            realized_pnl: 80,
            unrealized_pnl: 40,
            open_positions_count: 2,
          },
        ],
      },
    };

    render(<ReviewPage copy={translations.zh} paper={bucketPaper} />);

    const curve = screen.getByTestId("review-equity-curve");
    const chart = screen.getByTestId("review-equity-recharts");
    expect(chart).toHaveAttribute("data-point-count", "2");
    expect(curve).toHaveTextContent("10,180.00 USDT");
    expect(curve).toHaveTextContent("9,950.00 USDT");

    fireEvent.click(within(curve).getByRole("button", { name: "1D" }));
    expect(chart).toHaveAttribute("data-axis-step-ms", "600000");
    expect(curve).toHaveTextContent("10,140.00 USDT");
    expect(curve).toHaveTextContent("9,990.00 USDT");
    expect(curve).toHaveTextContent("10,080.00 USDT");

    fireEvent.click(within(curve).getByRole("button", { name: "7D" }));
    expect(chart).toHaveAttribute("data-axis-step-ms", "3600000");
    expect(curve).toHaveTextContent("10,300.00 USDT");
    expect(curve).toHaveTextContent("9,800.00 USDT");
    expect(curve).toHaveTextContent("10,100.00 USDT");
  });

  it("keeps a visible equity line when every snapshot falls in one ten-minute bucket", () => {
    const bucketStart = 1_800_000_000_000;
    const sameBucketPaper: PaperAccountSnapshot = {
      ...activePaper,
      equity: 10530,
      realized_pnl: 398,
      unrealized_pnl: 132,
      equity_history: [
        {
          timestamp_ms: bucketStart + 5 * 60_000,
          equity: 10510,
          realized_pnl: 398,
          unrealized_pnl: 112,
          open_positions_count: 5,
        },
        {
          timestamp_ms: bucketStart + 6 * 60_000,
          equity: 10520,
          realized_pnl: 398,
          unrealized_pnl: 122,
          open_positions_count: 5,
        },
        {
          timestamp_ms: bucketStart + 8 * 60_000,
          equity: 10530,
          realized_pnl: 398,
          unrealized_pnl: 132,
          open_positions_count: 5,
        },
      ],
    };

    render(<ReviewPage copy={translations.zh} paper={sameBucketPaper} />);
    fireEvent.click(screen.getByRole("button", { name: "策略版本对比" }));

    expect(screen.getByTestId("paper-strategy-recharts")).toHaveAttribute(
      "data-rendered-point-count",
      "2",
    );
  });

  it("paginates Review position history and resets the page after search", async () => {
    const history = Array.from({ length: 12 }, (_, index) => buildHistoryPosition(index + 1));
    mockSnapshot({ ...snapshot, paper: { ...activePaper, position_history: history } });

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "复盘" }));
    fireEvent.click(screen.getByRole("button", { name: "历史持仓" }));

    const reviewPage = screen.getByTestId("review-page");
    expect(screen.getByTestId("review-history-pagination")).toHaveTextContent("第 1 / 2 页");
    expect(screen.getByTestId("review-history-pagination")).toHaveTextContent("共 12 条");
    expect(reviewPage).toHaveTextContent("HIST-01-USDT-SWAP");
    expect(reviewPage).toHaveTextContent("HIST-10-USDT-SWAP");
    expect(reviewPage).not.toHaveTextContent("HIST-11-USDT-SWAP");

    fireEvent.click(
      within(screen.getByTestId("review-history-pagination")).getByRole("button", {
        name: "下一页",
      }),
    );

    expect(screen.getByTestId("review-history-pagination")).toHaveTextContent("第 2 / 2 页");
    expect(reviewPage).not.toHaveTextContent("HIST-01-USDT-SWAP");
    expect(reviewPage).toHaveTextContent("HIST-11-USDT-SWAP");
    expect(reviewPage).toHaveTextContent("HIST-12-USDT-SWAP");

    fireEvent.change(screen.getByLabelText("历史持仓币种"), { target: { value: "hist-01" } });
    fireEvent.click(screen.getByRole("button", { name: "搜索" }));

    expect(screen.queryByTestId("review-history-pagination")).not.toBeInTheDocument();
    expect(reviewPage).toHaveTextContent("HIST-01-USDT-SWAP");
    expect(reviewPage).not.toHaveTextContent("HIST-11-USDT-SWAP");
  });

  it("opens a TradingView chart modal from the radar only", async () => {
    mockSnapshot();
    render(<App />);

    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getAllByRole("button", { name: "打开 LAB-USDT-SWAP TradingView 图表" })[0]);

    const dialog = screen.getByRole("dialog", { name: "LAB-USDT-SWAP TradingView" });
    expect(dialog).toBeInTheDocument();
    const frame = screen.getByTitle("LAB-USDT-SWAP TradingView");
    const source = decodeURIComponent(frame.getAttribute("src") ?? "");
    expect(source).toContain("https://s.tradingview.com/widgetembed/");
    expect(source).toContain("symbol=OKX:LABUSDT.P");
    expect(source).toContain("interval=15");

    fireEvent.click(screen.getByRole("button", { name: "关闭 TradingView" }));
    expect(screen.queryByRole("dialog", { name: "LAB-USDT-SWAP TradingView" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));
    expect(screen.queryByRole("button", { name: /TradingView/ })).not.toBeInTheDocument();
  });

  it("defaults to following the system theme", async () => {
    mockSnapshot({ symbols: [], last_scan_at_ms: null, websocket_connected: false, paper });

    render(<App />);

    await screen.findByText("暂无合约数据");
    expect(screen.getByRole("button", { name: "主题模式: System" })).toHaveTextContent("System");
    expect(screen.getByRole("menuitemradio", { name: "System" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(document.documentElement).toHaveAttribute("data-theme", "system");
    expect(localStorage.getItem("alphapulse-theme")).toBeNull();
  });

  it("stores and applies explicit theme choices", async () => {
    mockSnapshot({ symbols: [], last_scan_at_ms: null, websocket_connected: false, paper });

    render(<App />);
    await screen.findByText("暂无合约数据");

    fireEvent.click(screen.getByRole("menuitemradio", { name: "Dark" }));

    expect(document.documentElement).toHaveAttribute("data-theme", "dark");
    expect(localStorage.getItem("alphapulse-theme")).toBe("dark");
    expect(screen.getByRole("button", { name: "主题模式: Dark" })).toHaveTextContent("Dark");
    expect(screen.getByRole("menuitemradio", { name: "Dark" })).toHaveAttribute(
      "aria-checked",
      "true",
    );

    fireEvent.click(screen.getByRole("menuitemradio", { name: "Light" }));

    expect(document.documentElement).toHaveAttribute("data-theme", "light");
    expect(localStorage.getItem("alphapulse-theme")).toBe("light");
  });

  it("defaults to Chinese language", async () => {
    mockSnapshot({ symbols: [], last_scan_at_ms: null, websocket_connected: false, paper });

    render(<App />);

    await screen.findByText("暂无合约数据");
    expect(screen.getByRole("button", { name: "语言: ZH" })).toHaveTextContent("ZH");
    expect(screen.getByRole("menuitemradio", { name: "ZH" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("Radar");
    expect(screen.getByRole("button", { name: "趋势" })).toBeInTheDocument();
    expect(localStorage.getItem("alphapulse-language")).toBeNull();
  });

  it("stores and applies English language choice", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("menuitemradio", { name: "EN" }));

    expect(localStorage.getItem("alphapulse-language")).toBe("en");
    expect(screen.getByRole("button", { name: "language: EN" })).toHaveTextContent("EN");
    expect(screen.getByRole("menuitemradio", { name: "EN" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("Radar");
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("Positions");
    expect(screen.getByTestId("figma-statbar")).toHaveTextContent("BTC price");
    expect(screen.getByTestId("figma-statbar")).toHaveTextContent("Market state");
    expect(screen.getByRole("button", { name: "Trend" })).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: /SIGNAL/i })).toBeInTheDocument();
  });

  it("stores and applies Japanese language choice", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("menuitemradio", { name: "JA" }));

    expect(localStorage.getItem("alphapulse-language")).toBe("ja");
    expect(document.documentElement).toHaveAttribute("lang", "ja");
    expect(screen.getByRole("button", { name: "言語: JA" })).toHaveTextContent("JA");
    expect(screen.getByRole("menuitemradio", { name: "JA" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByTestId("figma-radar-header")).toHaveTextContent("ポジション");
    expect(screen.getByTestId("figma-statbar")).toHaveTextContent("BTC価格");
    expect(screen.getByTestId("figma-statbar")).toHaveTextContent("市場状況");
    expect(screen.getByRole("button", { name: "トレンド" })).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: /シグナル/ })).toBeInTheDocument();

    fireEvent.click(
      screen.getAllByRole("button", {
        name: "LAB-USDT-SWAPのTradingViewチャートを開く",
      })[0],
    );
    const tradingViewFrame = screen
      .getByRole("dialog", { name: "LAB-USDT-SWAP TradingView" })
      .querySelector("iframe");
    expect(tradingViewFrame?.getAttribute("src")).toContain("locale=ja");
  });

  it("restores a saved Japanese language choice", async () => {
    localStorage.setItem("alphapulse-language", "ja");
    mockSnapshot();

    render(<App />);

    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    expect(document.documentElement).toHaveAttribute("lang", "ja");
    expect(screen.getByRole("button", { name: "言語: JA" })).toHaveTextContent("JA");
    expect(screen.getByTestId("figma-statbar")).toHaveTextContent("BTC価格");
  });

  it("renders the macro cycle view", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect(await screen.findByText("BTC 大周期")).toBeInTheDocument();
    expect(screen.getByTestId("macro-regime-card")).toHaveTextContent("熊市反弹");
    expect(screen.getByTestId("macro-cycle-progress")).toHaveTextContent("55.00%");
    expect(screen.getByText("熊市反弹")).toBeInTheDocument();
    expect(screen.getByText("2026 US midterm elections")).toBeInTheDocument();
    expect(screen.getAllByText("AHR999").length).toBeGreaterThan(0);
  });

  it("renders macro permission, trend structure, and analog cohort statistics", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect((await screen.findAllByText("交易许可")).length).toBeGreaterThan(0);
    expect(screen.getByTestId("macro-permission-card")).toHaveTextContent("降风险");
    expect(screen.getByTestId("macro-permission-card")).toHaveTextContent("山寨通知 关闭");
    expect(screen.getByTestId("macro-trend-structure-card")).toHaveTextContent("修复反弹");
    expect(screen.getByTestId("macro-trend-structure-card")).toHaveTextContent("日线 MA50");
    fireEvent.click(screen.getByRole("button", { name: "90D" }));
    expect(await screen.findByText("相似样本统计")).toBeInTheDocument();
    expect(screen.getByTestId("analog-cohort-20")).toHaveTextContent("Top 20");
    expect(screen.getByTestId("analog-cohort-20")).toHaveTextContent("上涨概率 45.00%");
    expect(screen.getByTestId("analog-cohort-20")).toHaveTextContent("中位回撤 -10.21%");
  });

  it("prefetches macro data before the macro view is opened", async () => {
    let macroRequests = 0;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        if (String(input).includes("/macro/btc")) {
          macroRequests += 1;
          return {
            ok: true,
            json: async () => macro,
          };
        }
        if (String(input).includes("/chart")) {
          return {
            ok: true,
            json: async () => chart,
          };
        }
        return {
          ok: true,
          json: async () => snapshot,
        };
      }),
    );

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    await waitFor(() => expect(macroRequests).toBe(1));

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect(screen.queryByTestId("macro-loading")).not.toBeInTheDocument();
    expect(await screen.findByText("BTC 大周期")).toBeInTheDocument();
    expect(macroRequests).toBe(1);
  });

  it("shows Figma market stat cards on the radar console", async () => {
    mockSnapshot();

    render(<App />);

    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    const statbar = await screen.findByTestId("figma-statbar");

    expect(statbar.querySelectorAll(".figma-stat-card")).toHaveLength(5);
    expect(statbar).toHaveTextContent("BTC 价格");
    expect(statbar).toHaveTextContent("$60,000.00");
    expect(statbar).toHaveTextContent("市场状态");
    expect(statbar).toHaveTextContent("活跃信号");
    expect(statbar).toHaveTextContent("热门异动");
  });

  it("uses the live BTC swap quote instead of the macro daily close", async () => {
    const liveBtc = {
      ...snapshot.symbols[1],
      inst_id: "BTC-USDT-SWAP",
      price: 66285.4,
      change_1h_pct: 0.0005,
    };
    mockSnapshot({ ...snapshot, symbols: [liveBtc, ...snapshot.symbols] });

    render(<App />);

    const statbar = await screen.findByTestId("figma-statbar");
    expect(statbar).toHaveTextContent("$66,285.40");
    expect(statbar).not.toHaveTextContent("$60,000.00");
    expect(statbar).toHaveTextContent("0.05% 1h");
  });

  it("keeps the radar workspace usable when the macro summary request fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        if (String(input).includes("/macro/btc")) {
          return {
            ok: false,
            json: async () => ({ message: "macro unavailable" }),
          };
        }
        if (String(input).includes("/chart")) {
          return {
            ok: true,
            json: async () => chart,
          };
        }
        return {
          ok: true,
          json: async () => snapshot,
        };
      }),
    );

    render(<App />);

    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);
    const statbar = await screen.findByTestId("figma-statbar");
    expect(statbar).toHaveTextContent("ERR");
    expect(screen.getByRole("button", { name: "趋势" })).toBeInTheDocument();
  });

  it("selects symbols from the dense radar table", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("row", { name: /DOGE-USDT-SWAP/ }));

    const detail = screen.getByTestId("symbol-detail-panel");
    expect(detail).toHaveTextContent("DOGE-USDT-SWAP");
    expect(detail).toHaveTextContent("range long 82: near support");
  });

  it("opens TradingView from a table button without changing the selected detail symbol", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("row", { name: /DOGE-USDT-SWAP/ }));
    expect(screen.getByTestId("symbol-detail-panel")).toHaveTextContent("DOGE-USDT-SWAP");

    fireEvent.click(screen.getAllByRole("button", { name: "打开 LAB-USDT-SWAP TradingView 图表" })[0]);

    expect(screen.getByRole("dialog", { name: "LAB-USDT-SWAP TradingView" })).toBeInTheDocument();
    expect(screen.getByTestId("symbol-detail-panel")).toHaveTextContent("DOGE-USDT-SWAP");
  });

  it("renders AHR999 history guidance and paginated rows", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect(await screen.findByText("AHR999 历史")).toBeInTheDocument();
    expect(screen.getAllByText("Ahr999 Index").length).toBeGreaterThan(0);
    expect(screen.getAllByText("200 Day Cost").length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: "全部" })).toHaveClass("active");
    expect(screen.getByLabelText("开始")).toHaveValue("2026-06-01");
    expect(screen.getByLabelText("结束")).toHaveValue("2026-06-25");
    expect(screen.getByRole("cell", { name: "2026/06/25" })).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("结束"), { target: { value: "2026-06-10" } });
    expect(screen.queryByRole("cell", { name: "2026/06/25" })).not.toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "2026/06/10" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "全部" }));
    fireEvent.change(screen.getByLabelText("每页"), { target: { value: "50" } });
    expect(screen.getByRole("cell", { name: "2026/06/01" })).toBeInTheDocument();
  });

  it("supports AHR999 tooltip, legend toggles, and page jump controls", async () => {
    const manyRowsMacro = {
      ...macro,
      ahr999_history: {
        ...macro.ahr999_history,
        points: Array.from({ length: 50 }, (_, index) => ({
          ts_ms: 1777670400000 + index * 86400000,
          date: `2026/05/${String(index + 1).padStart(2, "0")}`,
          value: 0.35 + index * 0.01,
          btc_price: 58000 + index * 100,
          gma200: 74000 + index * 50,
          model_price: 160000 + index * 20,
          zone: index < 10 ? "deep_value" : "accumulation",
        })),
      },
    } as BtcMacroSnapshot;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => ({
        ok: true,
        json: async () => {
          if (String(input).includes("/chart")) {
            return chart;
          }
          if (String(input).includes("/macro/btc")) {
            return manyRowsMacro;
          }
          return snapshot;
        },
      })),
    );

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect(await screen.findByText("AHR999 历史")).toBeInTheDocument();
    fireEvent.pointerMove(screen.getByLabelText("AHR999 chart"), {
      clientX: 300,
      clientY: 200,
    });
    expect(screen.getByTestId("ahr999-tooltip")).toHaveTextContent("BTC Price");
    expect(screen.getByTestId("ahr999-tooltip")).toHaveTextContent("Ahr999 Index");

    const btcToggle = screen.getByRole("button", { name: "BTC Price" });
    fireEvent.click(btcToggle);
    expect(btcToggle).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByLabelText("BTC Price series")).toHaveAttribute("aria-hidden", "true");

    fireEvent.change(screen.getByLabelText("跳转页码"), { target: { value: "2" } });
    expect(screen.getByRole("cell", { name: "2026/05/30" })).toBeInTheDocument();
  });

  it("renders analog forward K-line windows with score components", async () => {
    mockSnapshot();

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect(await screen.findByText("历史 K 线对比")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "90D" })).toHaveClass("active");
    expect(screen.getByText("当前节点前 90D")).toBeInTheDocument();
    expect(screen.getAllByText("历史相似+后续 90D 2021/01/01 · 82/100").length).toBeGreaterThan(0);
    expect(screen.getByLabelText("当前节点前 90D K线")).toBeInTheDocument();
    expect(screen.getByLabelText("历史相似+后续 90D 2021/01/01 K线")).toBeInTheDocument();
    expect(screen.getByText("锚点 2021/01/01 · $90.20")).toBeInTheDocument();
    expect(screen.getByText("price $100.00 -> $89.30 · range $85.30-$103.00")).toBeInTheDocument();
    expect(screen.getAllByText("path shape 39/45").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "30D" }));
    expect(screen.getAllByText("当前节点前 30D").length).toBeGreaterThan(0);
  });

  it("shows an animated macro loading state", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        if (String(input).includes("/macro/btc")) {
          return new Promise(() => {});
        }
        if (String(input).includes("/chart")) {
          return {
            ok: true,
            json: async () => chart,
          };
        }
        return {
          ok: true,
          json: async () => snapshot,
        };
      }),
    );

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "宏观" }));

    expect(await screen.findByTestId("macro-loading")).toHaveClass("macro-loading");
    expect(screen.getByText("加载大周期数据中")).toBeInTheDocument();
  });

  it("submits a paper long order for the selected symbol", async () => {
    const paperWithPosition: PaperAccountSnapshot = {
      ...paper,
      available_balance: 9900,
      equity: 10000,
      used_margin: 100,
      positions: [
        {
          inst_id: "LAB-USDT-SWAP",
          side: "long",
          qty: 58.1395348837,
          entry_price: 17.2,
          mark_price: 17.2,
          margin: 100,
          leverage: 10,
          notional: 1000,
          unrealized_pnl: 0,
          pnl_pct: 0,
          opened_at_ms: 1782400000000,
        },
      ],
      trades: [
        {
          id: 1,
          inst_id: "LAB-USDT-SWAP",
          side: "long",
          action: "open",
          price: 17.2,
          qty: 58.1395348837,
          margin: 100,
          notional: 1000,
          realized_pnl: 0,
          ts_ms: 1782400000000,
        },
      ],
    };
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      if (String(input).endsWith("/api/paper/orders")) {
        expect(init?.method).toBe("POST");
        expect(JSON.parse(String(init?.body))).toEqual({
          inst_id: "LAB-USDT-SWAP",
          side: "long",
          margin: 100,
          leverage: 10,
        });
        return {
          ok: true,
          json: async () => paperWithPosition,
        };
      }
      if (String(input).includes("/chart")) {
        return {
          ok: true,
          json: async () => chart,
        };
      }
      if (String(input).includes("/macro/btc")) {
        return {
          ok: true,
          json: async () => macro,
        };
      }
      return {
        ok: true,
        json: async () => snapshot,
      };
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<App />);
    expect((await screen.findAllByText("LAB-USDT-SWAP")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "交易" }));
    fireEvent.click(screen.getByRole("button", { name: "模拟买入 / 开多" }));

    expect(await screen.findByRole("button", { name: "模拟平仓" })).toBeInTheDocument();
    await waitFor(() => {
      expect(
        fetchMock.mock.calls.some((call) => String(call[0]).endsWith("/api/paper/orders")),
      ).toBe(true);
    });
  });
});
