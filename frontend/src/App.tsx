import { useEffect, useMemo, useRef, useState } from "react";
import {
  ApiRequestError,
  bindEmail,
  changePassword,
  closePaperPosition,
  connectEvents,
  fetchAuthStatus,
  fetchBtcMacro,
  fetchBootstrap,
  fetchSnapshot,
  fetchStrategyRuns,
  loginLocal,
  logout as logoutSession,
  openPaperOrder,
  redeemInvitation,
  registerLocal,
  resolveApiUrl,
} from "./api";
import { AccountSecurityModal } from "./AccountSecurityModal";
import { AdminUserManagementPage } from "./AdminUserManagementPage";
import { ConsoleShell } from "./ConsoleShell";
import { InvitationAccessPage } from "./InvitationAccessPage";
import { LocalAccessPage } from "./LocalAccessPage";
import { MacroPanel } from "./MacroPanel";
import { MonitorPage } from "./MonitorPage";
import {
  sendBrowserNotification,
  shouldNotify,
} from "./notifications";
import { ReviewPage } from "./ReviewPage";
import "./styles.css";
import { StrategyPage } from "./StrategyPage";
import { TradePage } from "./TradePage";
import { TradingViewModal } from "./TradingViewModal";
import { defaultLanguage, translations } from "./i18n";
import type { Language } from "./i18n";
import { buildTerminalOverview } from "./figmaTerminal";
import {
  compareSymbolsByAmplitude24h,
  matchesFilter,
  type Filter,
  type ThemeMode,
  type ViewMode,
} from "./uiFormat";
import type {
  BackendEvent,
  AccountSecurity,
  AuthenticationMode,
  BootstrapResponse,
  BtcMacroSnapshot,
  DashboardSnapshot,
  PaperAccountSnapshot,
  PaperSide,
  SymbolSnapshot,
} from "./types";

const themeStorageKey = "alphapulse-theme";
const languageStorageKey = "alphapulse-language";

type AccessState =
  | { kind: "checking" }
  | { kind: "legacy" }
  | { kind: "invitation" }
  | { kind: "local_access" }
  | { bootstrap: BootstrapResponse; kind: "authenticated"; mode: AuthenticationMode }
  | { kind: "unavailable"; message: string };

const emptyPaperAccount: PaperAccountSnapshot = {
  mode: "paper",
  initial_balance: 10000,
  strategy_version: "v0.1.3",
  parent_version: "v0.1.3",
  variant_id: "baseline",
  experiment_key: "v0.1.3/baseline",
  strategy_build_id: "legacy-v3-replay-2026-07-10",
  config_hash: "",
  run_id: "v0.1.3-restored-paper-1",
  persistence: {
    status: "persistence_paused",
    last_committed_at_ms: null,
    last_error: "backend not connected",
  },
  realized_pnl: 0,
  unrealized_pnl: 0,
  equity: 10000,
  used_margin: 0,
  available_balance: 10000,
  positions: [],
  trades: [],
};

const emptySnapshot: DashboardSnapshot = {
  symbols: [],
  last_scan_at_ms: null,
  websocket_connected: false,
  paper: emptyPaperAccount,
};

export default function App() {
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => readStoredTheme());
  const [language, setLanguage] = useState<Language>(() => readStoredLanguage());
  const [access, setAccess] = useState<AccessState>({ kind: "checking" });
  const [accessAttempt, setAccessAttempt] = useState(0);
  const [logoutBusy, setLogoutBusy] = useState(false);
  const [securityOpen, setSecurityOpen] = useState(false);

  useEffect(() => {
    document.documentElement.dataset.theme = themeMode;
    if (themeMode === "system") {
      localStorage.removeItem(themeStorageKey);
      return;
    }
    localStorage.setItem(themeStorageKey, themeMode);
  }, [themeMode]);

  useEffect(() => {
    document.documentElement.lang = language === "zh" ? "zh-CN" : language;
    if (language === defaultLanguage) {
      localStorage.removeItem(languageStorageKey);
      return;
    }
    localStorage.setItem(languageStorageKey, language);
  }, [language]);

  useEffect(() => {
    let active = true;

    async function resolveAccess() {
      try {
        const status = await fetchAuthStatus();
        if (!active) {
          return;
        }
        if (status.mode === "disabled") {
          setAccess({ kind: "legacy" });
          return;
        }
        try {
          const bootstrap = await fetchBootstrap();
          if (!active) {
            return;
          }
          applyServerPreferences(bootstrap, setLanguage, setThemeMode);
          setAccess({ bootstrap, kind: "authenticated", mode: status.mode });
          setSecurityOpen(bootstrap.account_security.password_change_required);
        } catch (error) {
          if (!active) {
            return;
          }
          if (isAuthRequired(error)) {
            setAccess({ kind: status.mode === "local" ? "local_access" : "invitation" });
            return;
          }
          setAccess({ kind: "unavailable", message: errorMessage(error) });
        }
      } catch (error) {
        if (!active) {
          return;
        }
        if (error instanceof ApiRequestError && error.status === 404) {
          // Allow a rolling update from pre-auth builds to keep the legacy
          // console usable until this release reaches every server.
          setAccess({ kind: "legacy" });
          return;
        }
        setAccess({ kind: "unavailable", message: errorMessage(error) });
      }
    }

    void resolveAccess();
    return () => {
      active = false;
    };
  }, [accessAttempt]);

  async function submitInvitation(invitationCode: string) {
    const { login_path: loginPath } = await redeemInvitation(invitationCode);
    window.location.assign(resolveApiUrl(loginPath));
  }

  function beginLogin() {
    window.location.assign(resolveApiUrl("/auth/login"));
  }

  async function restoreLocalSession() {
    const bootstrap = await fetchBootstrap();
    applyServerPreferences(bootstrap, setLanguage, setThemeMode);
    setAccess({ bootstrap, kind: "authenticated", mode: "local" });
    setSecurityOpen(bootstrap.account_security.password_change_required);
  }

  async function signInLocally(username: string, password: string) {
    await loginLocal(username, password);
    await restoreLocalSession();
  }

  async function registerLocally(invitationCode: string, username: string, password: string) {
    await registerLocal(invitationCode, username, password);
    await restoreLocalSession();
  }

  function updateAccountSecurity(security: AccountSecurity) {
    setAccess((current) => {
      if (current.kind !== "authenticated") {
        return current;
      }
      return {
        ...current,
        bootstrap: {
          ...current.bootstrap,
          account_security: security,
          user: {
            ...current.bootstrap.user,
            email: security.email ?? current.bootstrap.user.email,
          },
        },
      };
    });
    if (!security.password_change_required) {
      setSecurityOpen(false);
    }
  }

  async function updateLocalPassword(currentPassword: string, newPassword: string, csrfToken: string) {
    const security = await changePassword(currentPassword, newPassword, csrfToken);
    // Changing a password revokes every old session and sends a new cookie.
    // Reload bootstrap so later actions (such as email binding or logout) use
    // the CSRF token attached to that new session.
    await restoreLocalSession();
    return security;
  }

  async function updateLocalEmail(email: string, csrfToken: string) {
    const security = await bindEmail(email, csrfToken);
    updateAccountSecurity(security);
    return security;
  }

  async function logout() {
    if (access.kind !== "authenticated") {
      return;
    }
    setLogoutBusy(true);
    try {
      await logoutSession(access.bootstrap.csrf_token);
      setSecurityOpen(false);
      setAccess({ kind: access.mode === "local" ? "local_access" : "invitation" });
    } catch (error) {
      setAccess({ kind: "unavailable", message: errorMessage(error) });
    } finally {
      setLogoutBusy(false);
    }
  }

  if (access.kind === "checking") {
    return <AccessLoading language={language} />;
  }
  if (access.kind === "invitation") {
    return (
      <InvitationAccessPage
        language={language}
        onLogin={beginLogin}
        onSubmit={submitInvitation}
      />
    );
  }
  if (access.kind === "local_access") {
    return (
      <LocalAccessPage
        language={language}
        onLogin={signInLocally}
        onRegister={registerLocally}
      />
    );
  }
  if (access.kind === "unavailable") {
    return (
      <AccessUnavailable
        language={language}
        message={access.message}
        onRetry={() => {
          setAccess({ kind: "checking" });
          setAccessAttempt((attempt) => attempt + 1);
        }}
      />
    );
  }

  return (
    <Dashboard
      language={language}
      logoutBusy={logoutBusy}
      onLanguageChange={setLanguage}
      onLogout={access.kind === "authenticated" ? logout : undefined}
      onThemeModeChange={setThemeMode}
      onBindEmail={access.kind === "authenticated" && access.mode === "local" ? updateLocalEmail : undefined}
      onChangePassword={access.kind === "authenticated" && access.mode === "local" ? updateLocalPassword : undefined}
      onCloseSecurity={() => setSecurityOpen(false)}
      onOpenSecurity={() => setSecurityOpen(true)}
      securityOpen={securityOpen}
      session={access.kind === "authenticated" ? access.bootstrap : null}
      themeMode={themeMode}
    />
  );
}

function Dashboard({
  language,
  logoutBusy,
  onBindEmail,
  onChangePassword,
  onCloseSecurity,
  onLanguageChange,
  onLogout,
  onOpenSecurity,
  onThemeModeChange,
  securityOpen,
  session,
  themeMode,
}: {
  language: Language;
  logoutBusy: boolean;
  onBindEmail?: (email: string, csrfToken: string) => Promise<AccountSecurity>;
  onChangePassword?: (
    currentPassword: string,
    newPassword: string,
    csrfToken: string,
  ) => Promise<AccountSecurity>;
  onCloseSecurity: () => void;
  onLanguageChange: (language: Language) => void;
  onLogout?: () => Promise<void>;
  onOpenSecurity: () => void;
  onThemeModeChange: (themeMode: ThemeMode) => void;
  securityOpen: boolean;
  session: BootstrapResponse | null;
  themeMode: ThemeMode;
}) {
  const [snapshot, setSnapshot] = useState<DashboardSnapshot>(emptySnapshot);
  const [strategyRuns, setStrategyRuns] = useState<PaperAccountSnapshot[]>([
    emptyPaperAccount,
  ]);
  const [macroSnapshot, setMacroSnapshot] = useState<BtcMacroSnapshot | null>(null);
  const [macroLoading, setMacroLoading] = useState(false);
  const [macroError, setMacroError] = useState<string | null>(null);
  const [backendState, setBackendState] = useState<"connected" | "disconnected">(
    "disconnected",
  );
  const [streamState, setStreamState] = useState<"connected" | "idle">("idle");
  const [viewMode, setViewMode] = useState<ViewMode>("monitor");
  const [filter, setFilter] = useState<Filter>("all");
  const [selectedStrategyKey, setSelectedStrategyKey] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [tradingViewSymbol, setTradingViewSymbol] = useState<SymbolSnapshot | null>(null);
  const [orderInstrument, setOrderInstrument] = useState("");
  const [orderMargin, setOrderMargin] = useState("100");
  const [orderLeverage, setOrderLeverage] = useState("10");
  const [tradeBusy, setTradeBusy] = useState(false);
  const [tradeError, setTradeError] = useState<string | null>(null);
  const [notificationPermission, setNotificationPermission] = useState(() =>
    "Notification" in window ? Notification.permission : "unsupported",
  );
  const notified = useRef(new Map<string, string>());
  const macroRequest = useRef<Promise<void> | null>(null);
  const copy = translations[language];

  useEffect(() => {
    let active = true;

    fetchSnapshot()
      .then((data) => {
        if (!active) {
          return;
        }
        setSnapshot(data);
        setBackendState("connected");
        setOrderInstrument((current) => current || data.symbols[0]?.inst_id || "");
      })
      .catch(() => {
        if (active) {
          setBackendState("disconnected");
        }
      });

    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    setStrategyRuns((current) => upsertStrategyRun(current, snapshot.paper));
  }, [snapshot.paper]);

  useEffect(() => {
    if (viewMode !== "review") {
      return;
    }
    let active = true;
    fetchStrategyRuns()
      .then((runs) => {
        if (active) {
          setStrategyRuns(uniqueStrategyRuns([snapshot.paper, ...runs]));
        }
      })
      .catch(() => {
        // Keep the active Baseline snapshot when an older backend lacks run listing.
      });
    return () => {
      active = false;
    };
  }, [viewMode]);

  useEffect(() => {
    void loadMacro();
  }, []);

  useEffect(() => {
    if (viewMode !== "monitor") {
      setTradingViewSymbol(null);
    }
  }, [viewMode]);

  useEffect(() => {
    if (!tradingViewSymbol) {
      return;
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setTradingViewSymbol(null);
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [tradingViewSymbol]);

  useEffect(() => {
    if (import.meta.env.MODE === "test" || typeof WebSocket === "undefined") {
      return;
    }

    const connection = connectEvents(
      (event: BackendEvent) => {
        setStreamState("connected");
        if (event.type === "snapshot") {
          setSnapshot(event.data);
          setOrderInstrument((current) => current || event.data.symbols[0]?.inst_id || "");
          return;
        }
        if (event.type === "paper_updated") {
          setSnapshot((current) => ({ ...current, paper: event.data }));
          return;
        }
        if (event.type === "strategy_run_updated") {
          setStrategyRuns((current) => upsertStrategyRun(current, event.data));
          return;
        }

        setSnapshot((current) => upsertSymbol(current, event.data));
        if (shouldNotify(event.data, notified.current, 80)) {
          sendBrowserNotification(event.data);
        }
      },
      {
        onClose: () => setStreamState("idle"),
        onError: () => setStreamState("idle"),
        onOpen: () => setStreamState("connected"),
      },
    );

    return () => connection.close();
  }, []);

  const sortedSymbols = useMemo(
    () => [...snapshot.symbols].sort(compareSymbolsByAmplitude24h),
    [snapshot.symbols],
  );

  const selectedStrategyPaper = useMemo(
    () =>
      strategyRuns.find((run) => strategyRunKey(run) === selectedStrategyKey) ??
      snapshot.paper,
    [selectedStrategyKey, snapshot.paper, strategyRuns],
  );

  const filteredSymbols = useMemo(
    () =>
      sortedSymbols.filter((symbol) =>
        matchesFilter(symbol, filter, selectedStrategyPaper),
      ),
    [filter, selectedStrategyPaper, sortedSymbols],
  );
  const terminalOverview = useMemo(
    () => buildTerminalOverview(snapshot, selectedStrategyPaper),
    [selectedStrategyPaper, snapshot],
  );
  const selected =
    filteredSymbols.find((symbol) => symbol.inst_id === selectedId) ??
    null;
  const selectedTradePosition =
    selectedStrategyPaper.positions.find(
      (position) => position.inst_id === orderInstrument,
    ) ??
    selectedStrategyPaper.positions[0] ??
    null;

  async function requestNotifications() {
    if (!("Notification" in window)) {
      setNotificationPermission("unsupported");
      return;
    }
    const permission = await Notification.requestPermission();
    setNotificationPermission(permission);
  }

  function loadMacro(force = false): Promise<void> {
    if (macroRequest.current && !force) {
      return macroRequest.current;
    }

    setMacroLoading(true);
    setMacroError(null);

    let request: Promise<void>;
    request = fetchBtcMacro()
      .then((data) => {
        if (macroRequest.current === request) {
          setMacroSnapshot(data);
        }
      })
      .catch((requestError) => {
        if (macroRequest.current === request) {
          setMacroError(requestError instanceof Error ? requestError.message : String(requestError));
        }
      })
      .finally(() => {
        if (macroRequest.current === request) {
          macroRequest.current = null;
          setMacroLoading(false);
        }
      });
    macroRequest.current = request;
    return request;
  }

  async function submitPaperOrder(side: PaperSide, instId = orderInstrument || selected?.inst_id) {
    if (selectedStrategyPaper.mode === "shadow") {
      setTradeError(copy.trade.shadowReadOnly);
      return;
    }
    const target =
      snapshot.symbols.find((symbol) => symbol.inst_id === instId) ??
      selected ??
      null;
    if (!target) {
      return;
    }

    const margin = Number(orderMargin);
    const leverage = Number(orderLeverage);
    setTradeBusy(true);
    setTradeError(null);
    try {
      const paper = await openPaperOrder({
        inst_id: target.inst_id,
        side,
        margin,
        leverage,
      });
      setSnapshot((current) => ({ ...current, paper }));
    } catch (error) {
      setTradeError(error instanceof Error ? error.message : String(error));
    } finally {
      setTradeBusy(false);
    }
  }

  async function submitPaperClose(instId = selectedTradePosition?.inst_id ?? selected?.inst_id) {
    if (selectedStrategyPaper.mode === "shadow") {
      setTradeError(copy.trade.shadowReadOnly);
      return;
    }
    if (!instId) {
      return;
    }

    setTradeBusy(true);
    setTradeError(null);
    try {
      const paper = await closePaperPosition(instId);
      setSnapshot((current) => ({ ...current, paper }));
    } catch (error) {
      setTradeError(error instanceof Error ? error.message : String(error));
    } finally {
      setTradeBusy(false);
    }
  }

  function openTradingView(symbol: SymbolSnapshot) {
    setTradingViewSymbol(symbol);
  }

  function tradeSymbol(symbol: SymbolSnapshot) {
    setSelectedId(symbol.inst_id);
    setOrderInstrument(symbol.inst_id);
    setViewMode("trade");
  }

  return (
    <>
    <ConsoleShell
      activeSignalCount={terminalOverview.activeSignalCount}
      backendState={backendState}
      copy={copy}
      language={language}
      lastScanAt={snapshot.last_scan_at_ms}
      notificationPermission={notificationPermission}
      onLanguageChange={onLanguageChange}
      onLogout={onLogout}
      onOpenAccountSecurity={onOpenSecurity}
      onRequestNotifications={requestNotifications}
      onThemeModeChange={onThemeModeChange}
      onViewModeChange={setViewMode}
      session={session}
      logoutBusy={logoutBusy}
      securityNeedsAttention={Boolean(
        session?.account_security.username &&
          (session.account_security.password_change_required || !session.account_security.email),
      )}
      positionCount={terminalOverview.positionCount}
      strategyVersion={selectedStrategyPaper.strategy_version}
      streamState={streamState}
      symbolCount={snapshot.symbols.length}
      tickerSymbols={sortedSymbols}
      themeMode={themeMode}
      unrealizedPnl={terminalOverview.unrealizedPnl}
      viewMode={viewMode}
    >
      {session?.account_security.username &&
      (session.account_security.password_change_required || !session.account_security.email) ? (
        <AccountSecurityNotice
          language={language}
          onOpen={onOpenSecurity}
          passwordChangeRequired={session.account_security.password_change_required}
        />
      ) : null}
      {viewMode === "macro" ? (
        <MacroPanel
          copy={copy}
          error={macroError}
          loading={macroLoading}
          onRefresh={() => {
            void loadMacro(true);
          }}
          snapshot={macroSnapshot}
          themeMode={themeMode}
        />
      ) : viewMode === "trade" ? (
        <TradePage
          copy={copy}
          onClosePaper={submitPaperClose}
          onInstrumentChange={setOrderInstrument}
          onLeverageChange={setOrderLeverage}
          onMarginChange={setOrderMargin}
          onOpenPaper={submitPaperOrder}
          onSelectPosition={setOrderInstrument}
          orderInstrument={orderInstrument}
          orderLeverage={orderLeverage}
          orderMargin={orderMargin}
          paper={selectedStrategyPaper}
          selectedPosition={selectedTradePosition}
          symbols={snapshot.symbols}
          tradeBusy={tradeBusy}
          tradeError={tradeError}
        />
      ) : viewMode === "strategy" ? (
        <StrategyPage
          copy={copy}
          lastScanAt={snapshot.last_scan_at_ms}
          paper={selectedStrategyPaper}
          symbols={sortedSymbols}
        />
      ) : viewMode === "review" ? (
        <ReviewPage
          copy={copy}
          onSelectedStrategyKeyChange={setSelectedStrategyKey}
          paper={snapshot.paper}
          selectedStrategyKey={selectedStrategyKey}
          strategyRuns={strategyRuns}
        />
      ) : viewMode === "admin" && session?.platform_roles?.includes("platform_admin") ? (
        <AdminUserManagementPage csrfToken={session.csrf_token} language={language} />
      ) : (
        <MonitorPage
          btcSymbol={snapshot.symbols.find((symbol) => symbol.inst_id === "BTC-USDT-SWAP") ?? null}
          copy={copy}
          filter={filter}
          filteredSymbols={filteredSymbols}
          macroError={macroError}
          macroLoading={macroLoading}
          macroSnapshot={macroSnapshot}
          onFilterChange={setFilter}
          onOpenTradingView={openTradingView}
          onSelectSymbol={setSelectedId}
          onTradeSymbol={tradeSymbol}
          paper={selectedStrategyPaper}
          selected={selected}
          themeMode={themeMode}
        />
      )}
      {viewMode === "monitor" && tradingViewSymbol ? (
        <TradingViewModal
          copy={copy}
          language={language}
          onClose={() => setTradingViewSymbol(null)}
          symbol={tradingViewSymbol}
          themeMode={themeMode}
        />
      ) : null}
    </ConsoleShell>
      {securityOpen && session?.account_security.username && onBindEmail && onChangePassword ? (
        <AccountSecurityModal
          csrfToken={session.csrf_token}
          language={language}
          onBindEmail={onBindEmail}
          onChangePassword={onChangePassword}
          onClose={onCloseSecurity}
          security={session.account_security}
        />
      ) : null}
    </>
  );
}

function AccountSecurityNotice({
  language,
  onOpen,
  passwordChangeRequired,
}: {
  language: Language;
  onOpen: () => void;
  passwordChangeRequired: boolean;
}) {
  const copy =
    language === "zh"
      ? {
          action: passwordChangeRequired ? "立即修改密码" : "绑定邮箱",
          body: passwordChangeRequired
            ? "你仍在使用初始密码，请立即更新。"
            : "请绑定联系邮箱。邮箱验证暂未启用，不用于密码找回。",
          title: "需要完善账户安全",
        }
      : language === "ja"
        ? {
            action: passwordChangeRequired ? "パスワードを変更" : "メールアドレスを登録",
            body: passwordChangeRequired
              ? "初期パスワードを使用中です。すぐに更新してください。"
              : "連絡先メールアドレスを登録してください。メール認証はまだ有効ではありません。",
            title: "アカウントセキュリティを設定してください",
          }
        : {
            action: passwordChangeRequired ? "Change password" : "Bind email",
            body: passwordChangeRequired
              ? "You are still using the bootstrap password. Change it now."
              : "Bind a contact email. Email verification is not enabled yet.",
            title: "Complete account security",
          };
  return (
    <section className="account-security-notice" data-testid="account-security-notice">
      <div><strong>{copy.title}</strong><span>{copy.body}</span></div>
      <button onClick={onOpen} type="button">{copy.action}</button>
    </section>
  );
}

function AccessLoading({ language }: { language: Language }) {
  const label =
    language === "zh" ? "正在检查访问状态…" : language === "ja" ? "アクセス状態を確認中…" : "Checking access…";
  return (
    <main className="access-status-page" data-testid="access-loading">
      <div className="access-status-card">
        <span className="access-status-pulse" aria-hidden="true" />
        <p>{label}</p>
      </div>
    </main>
  );
}

function AccessUnavailable({
  language,
  message,
  onRetry,
}: {
  language: Language;
  message: string;
  onRetry: () => void;
}) {
  const copy =
    language === "zh"
      ? {
          body: "暂时无法确认你的访问状态，请检查网络或稍后重试。",
          retry: "重新检查",
          title: "访问暂不可用",
        }
      : language === "ja"
        ? {
            body: "アクセス状態を確認できませんでした。ネットワークを確認して再試行してください。",
            retry: "再試行",
            title: "アクセスを確認できません",
          }
        : {
            body: "We could not confirm your access status. Check your connection and try again.",
            retry: "Try again",
            title: "Access is unavailable",
          };
  return (
    <main className="access-status-page" data-testid="access-unavailable">
      <section className="access-status-card access-status-error" aria-labelledby="access-unavailable-title">
        <h1 id="access-unavailable-title">{copy.title}</h1>
        <p>{copy.body}</p>
        <p className="access-status-detail">{message}</p>
        <button onClick={onRetry} type="button">{copy.retry}</button>
      </section>
    </main>
  );
}

function applyServerPreferences(
  bootstrap: BootstrapResponse,
  setLanguage: (language: Language) => void,
  setThemeMode: (theme: ThemeMode) => void,
) {
  const { locale, theme } = bootstrap.preferences;
  if (locale === "zh" || locale === "en" || locale === "ja") {
    setLanguage(locale);
  }
  if (theme === "light" || theme === "dark" || theme === "system") {
    setThemeMode(theme);
  }
}

function isAuthRequired(error: unknown): boolean {
  return (
    error instanceof ApiRequestError &&
    (error.status === 401 || error.code === "AUTH_REQUIRED")
  );
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function strategyRunKey(paper: PaperAccountSnapshot): string {
  return `${paper.experiment_key}\u0000${paper.run_id}`;
}

function uniqueStrategyRuns(runs: PaperAccountSnapshot[]): PaperAccountSnapshot[] {
  const unique = new Map<string, PaperAccountSnapshot>();
  runs.forEach((run) => unique.set(strategyRunKey(run), run));
  return Array.from(unique.values());
}

function upsertStrategyRun(
  runs: PaperAccountSnapshot[],
  paper: PaperAccountSnapshot,
): PaperAccountSnapshot[] {
  return uniqueStrategyRuns([...runs, paper]);
}

function readStoredTheme(): ThemeMode {
  const stored = localStorage.getItem(themeStorageKey);
  if (stored === "light" || stored === "dark") {
    return stored;
  }
  return "system";
}

function readStoredLanguage(): Language {
  const stored = localStorage.getItem(languageStorageKey);
  if (stored === "en" || stored === "zh" || stored === "ja") {
    return stored;
  }
  return defaultLanguage;
}

function upsertSymbol(
  snapshot: DashboardSnapshot,
  symbol: SymbolSnapshot,
): DashboardSnapshot {
  const symbols = snapshot.symbols.filter((item) => item.inst_id !== symbol.inst_id);
  symbols.push(symbol);
  return { ...snapshot, symbols };
}
