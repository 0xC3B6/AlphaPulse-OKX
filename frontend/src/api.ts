import type {
  BackendEvent,
  BtcMacroSnapshot,
  ChartSnapshot,
  DashboardSnapshot,
  PaperAccountSnapshot,
  PaperOrderRequest,
  TradingSettingsChanges,
  WorkspaceTradingSettings,
} from "./types";
import { connectWebSocketWithReconnect, type RealtimeConnection } from "./realtime";

const backendBaseUrl = normalizeBackendBaseUrl(import.meta.env.VITE_BACKEND_BASE_URL ?? "");

type BrowserLocation = Pick<Location, "host" | "protocol">;

function normalizeBackendBaseUrl(baseUrl: string): string {
  return baseUrl.trim().replace(/\/+$/, "");
}

export function resolveApiUrl(path: string, baseUrl = backendBaseUrl): string {
  return `${normalizeBackendBaseUrl(baseUrl)}${path}`;
}

export function resolveWebSocketUrl(
  path: string,
  baseUrl = backendBaseUrl,
  location: BrowserLocation = window.location,
): string {
  const normalizedBaseUrl = normalizeBackendBaseUrl(baseUrl);
  if (normalizedBaseUrl.length === 0) {
    const protocol = location.protocol === "https:" ? "wss:" : "ws:";
    return `${protocol}//${location.host}${path}`;
  }

  const url = new URL(`${normalizedBaseUrl}${path}`);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.toString();
}

export async function fetchSnapshot(): Promise<DashboardSnapshot> {
  return requestJson<DashboardSnapshot>("/api/snapshot");
}

export async function fetchBtcMacro(): Promise<BtcMacroSnapshot> {
  return requestJson<BtcMacroSnapshot>("/api/macro/btc");
}

export async function fetchPaperAccount(): Promise<PaperAccountSnapshot> {
  return requestJson<PaperAccountSnapshot>("/api/paper");
}

export async function fetchStrategyRuns(): Promise<PaperAccountSnapshot[]> {
  return requestJson<PaperAccountSnapshot[]>("/api/strategy/runs");
}

export async function fetchStrategyRun(
  experimentKey: string,
  runId: string,
): Promise<PaperAccountSnapshot> {
  const params = new URLSearchParams({ experiment_key: experimentKey });
  return requestJson<PaperAccountSnapshot>(
    `/api/strategy/runs/${encodeURIComponent(runId)}?${params.toString()}`,
  );
}

export async function fetchSymbolChart(
  instId: string,
  timeframe: ChartSnapshot["timeframe"],
  filled: boolean,
): Promise<ChartSnapshot> {
  const params = new URLSearchParams({
    timeframe,
    limit: "180",
    filled: String(filled),
  });
  return requestJson<ChartSnapshot>(
    `/api/symbols/${encodeURIComponent(instId)}/chart?${params.toString()}`,
  );
}

export async function openPaperOrder(
  order: PaperOrderRequest,
): Promise<PaperAccountSnapshot> {
  return requestJson<PaperAccountSnapshot>("/api/paper/orders", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(order),
  });
}

export async function closePaperPosition(
  instId: string,
): Promise<PaperAccountSnapshot> {
  return requestJson<PaperAccountSnapshot>(
    `/api/paper/positions/${encodeURIComponent(instId)}/close`,
    { method: "POST" },
  );
}

export async function fetchTradingSettings(): Promise<WorkspaceTradingSettings> {
  return requestJson<WorkspaceTradingSettings>("/api/settings/trading");
}

export async function updateTradingSettings(
  settings: TradingSettingsChanges,
  csrfToken: string,
): Promise<WorkspaceTradingSettings> {
  return requestJson<WorkspaceTradingSettings>("/api/settings/trading", {
    method: "PUT",
    headers: {
      "Content-Type": "application/json",
      "X-CSRF-Token": csrfToken,
    },
    body: JSON.stringify(settings),
  });
}

export function connectEvents(
  onEvent: (event: BackendEvent) => void,
  lifecycle: {
    onClose?: () => void;
    onError?: () => void;
    onOpen?: () => void;
  } = {},
): RealtimeConnection {
  return connectWebSocketWithReconnect({
    createSocket: () => new WebSocket(resolveWebSocketUrl("/ws")),
    onClose: lifecycle.onClose,
    onError: lifecycle.onError,
    onMessage: (message) => {
      onEvent(JSON.parse(String((message as MessageEvent).data)) as BackendEvent);
    },
    onOpen: lifecycle.onOpen,
    retryDelayMs: 1_500,
  });
}

async function requestJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(resolveApiUrl(path), {
    credentials: "same-origin",
    ...init,
  });
  if (!response.ok) {
    throw new Error(await readErrorMessage(response));
  }
  return response.json();
}

async function readErrorMessage(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as { message?: unknown };
    if (typeof body.message === "string" && body.message.length > 0) {
      return body.message;
    }
  } catch {
    // Fall back to the HTTP status when the backend returns a non-JSON error.
  }
  return `request failed: ${response.status}`;
}
