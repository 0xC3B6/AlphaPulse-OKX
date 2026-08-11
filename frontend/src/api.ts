import type {
  BackendEvent,
  AdminInvitationCreated,
  AdminInvitationSummary,
  AdminUserSummary,
  AuthStatus,
  AccountSecurity,
  BootstrapResponse,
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

export async function fetchAuthStatus(): Promise<AuthStatus> {
  const response = await request("/api/auth/status");
  if (!response.ok) {
    throw await readApiError(response);
  }

  // During a rolling update, an older reverse proxy can still return the SPA
  // document for this newly added endpoint. Treat an unrecognised successful
  // response as the legacy, authentication-disabled deployment instead of
  // blocking access behind a JSON parsing error.
  try {
    const body: unknown = await response.json();
    return isAuthStatus(body) ? body : { mode: "disabled" };
  } catch {
    return { mode: "disabled" };
  }
}

export async function fetchBootstrap(): Promise<BootstrapResponse> {
  return requestJson<BootstrapResponse>("/api/bootstrap");
}

export async function redeemInvitation(invitationCode: string): Promise<{ login_path: string }> {
  return requestJson<{ login_path: string }>("/api/auth/invitations/redeem", {
    method: "POST",
    headers: {
      Accept: "application/json",
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ invitation_code: invitationCode }),
  });
}

export async function loginLocal(username: string, password: string): Promise<void> {
  await requestJson<{ account_security: AccountSecurity }>("/api/auth/login", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ username, password }),
  });
}

export async function registerLocal(
  invitationCode: string,
  username: string,
  password: string,
): Promise<void> {
  await requestJson<{ account_security: AccountSecurity }>("/api/auth/register", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      invitation_code: invitationCode,
      username,
      password,
    }),
  });
}

export async function changePassword(
  currentPassword: string,
  newPassword: string,
  csrfToken: string,
): Promise<AccountSecurity> {
  return requestJson<AccountSecurity>("/api/account/password", {
    method: "PUT",
    headers: {
      "Content-Type": "application/json",
      "X-CSRF-Token": csrfToken,
    },
    body: JSON.stringify({
      current_password: currentPassword,
      new_password: newPassword,
    }),
  });
}

export async function bindEmail(email: string, csrfToken: string): Promise<AccountSecurity> {
  return requestJson<AccountSecurity>("/api/account/email", {
    method: "PUT",
    headers: {
      "Content-Type": "application/json",
      "X-CSRF-Token": csrfToken,
    },
    body: JSON.stringify({ email }),
  });
}

export async function fetchAdminUsers(): Promise<AdminUserSummary[]> {
  return requestJson<AdminUserSummary[]>("/api/admin/users");
}

export async function fetchAdminInvitations(): Promise<AdminInvitationSummary[]> {
  return requestJson<AdminInvitationSummary[]>("/api/admin/invitations");
}

export async function createAdminInvitation(
  expiresInDays: number,
  csrfToken: string,
): Promise<AdminInvitationCreated> {
  return requestJson<AdminInvitationCreated>("/api/admin/invitations", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-CSRF-Token": csrfToken,
    },
    body: JSON.stringify({ expires_in_days: expiresInDays }),
  });
}

export async function logout(csrfToken: string): Promise<void> {
  const response = await request("/api/auth/logout", {
    method: "POST",
    headers: { "X-CSRF-Token": csrfToken },
  });
  if (!response.ok) {
    throw await readApiError(response);
  }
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

export class ApiRequestError extends Error {
  readonly code: string | null;
  readonly status: number;

  constructor(message: string, status: number, code: string | null = null) {
    super(message);
    this.name = "ApiRequestError";
    this.status = status;
    this.code = code;
  }
}

async function request(path: string, init?: RequestInit): Promise<Response> {
  return fetch(resolveApiUrl(path), {
    credentials: "same-origin",
    ...init,
  });
}

async function requestJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await request(path, init);
  if (!response.ok) {
    throw await readApiError(response);
  }
  return response.json();
}

async function readApiError(response: Response): Promise<ApiRequestError> {
  const text = await response.text();
  try {
    const body = JSON.parse(text) as {
      error?: { code?: unknown; message_key?: unknown };
      message?: unknown;
    };
    if (typeof body.error?.code === "string") {
      const message =
        typeof body.error.message_key === "string"
          ? body.error.message_key
          : body.error.code;
      return new ApiRequestError(
        message,
        response.status,
        body.error.code,
      );
    }
    if (typeof body.message === "string" && body.message.length > 0) {
      return new ApiRequestError(body.message, response.status);
    }
  } catch {
    // Fall back to the HTTP status when the backend returns a non-JSON error.
  }
  return new ApiRequestError(
    text.trim() || `request failed: ${response.status}`,
    response.status,
  );
}

function isAuthStatus(value: unknown): value is AuthStatus {
  return (
    typeof value === "object" &&
    value !== null &&
      (value as { mode?: unknown }).mode !== undefined &&
      ((value as { mode?: unknown }).mode === "disabled" ||
      (value as { mode?: unknown }).mode === "oidc" ||
      (value as { mode?: unknown }).mode === "local")
  );
}
