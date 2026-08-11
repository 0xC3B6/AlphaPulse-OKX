import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import App from "./App";

const bootstrap = {
  user: {
    id: "11111111-1111-4111-8111-111111111111",
    display_name: "受邀用户",
    email: "member@example.test",
    status: "active",
    suspended_reason: null,
  },
  workspace: {
    id: "22222222-2222-4222-8222-222222222222",
    name: "受邀用户的工作区",
    status: "active",
    suspended_reason: null,
    membership_role: "owner",
  },
  csrf_token: "csrf-token",
  preferences: { locale: "zh", theme: "dark", timezone: "Asia/Shanghai" },
  capabilities: ["market.read", "paper.read"],
  product_availability: {
    paper_mode: "active",
    strategy_actions_enabled: true,
    alerts_enabled: true,
    workspace_suspended: false,
  },
};

const paper = {
  mode: "paper",
  initial_balance: 10000,
  strategy_version: "v0.1.3",
  parent_version: "v0.1.3",
  variant_id: "baseline",
  experiment_key: "v0.1.3/baseline",
  strategy_build_id: "test-build",
  config_hash: "test-config",
  run_id: "test-run",
  persistence: { status: "healthy", last_committed_at_ms: 1, last_error: null },
  realized_pnl: 0,
  unrealized_pnl: 0,
  equity: 10000,
  used_margin: 0,
  available_balance: 10000,
  positions: [],
  trades: [],
};

const snapshot = {
  symbols: [],
  last_scan_at_ms: null,
  websocket_connected: true,
  paper,
};

const macro = {
  regime: "neutral",
  price: 65000,
  summary: "测试市场状态",
  market_permission: {
    state: "trade_allowed",
    radar_policy: {
      altcoin_notify: true,
      max_priority: "high",
      leverage_hint: "normal",
    },
    allowed_behaviors: ["altcoin_notify"],
    reasons: [],
  },
};

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe("OIDC access gate", () => {
  it("shows the invitation front door when an OIDC deployment has no session", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        if (String(input).includes("/api/auth/status")) {
          return json({ mode: "oidc" });
        }
        if (String(input).includes("/api/bootstrap")) {
          return json(
            {
              error: {
                code: "AUTH_REQUIRED",
                message_key: "errors.authRequired",
                request_id: "request-1",
                details: {},
              },
            },
            401,
          );
        }
        return json(snapshot);
      }),
    );

    render(<App />);

    expect(await screen.findByTestId("invitation-access-page")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "进入 Crypto Radar" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "直接登录" })).toBeInTheDocument();
  });

  it("restores a session, identifies its workspace, and clears it through CSRF logout", async () => {
    const fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes("/api/auth/status")) {
        return json({ mode: "oidc" });
      }
      if (url.includes("/api/bootstrap")) {
        return json(bootstrap);
      }
      if (url.includes("/api/auth/logout")) {
        return new Response(null, { status: 204 });
      }
      if (url.includes("/api/macro/btc")) {
        return json(macro);
      }
      return json(snapshot);
    });
    vi.stubGlobal("fetch", fetch);

    render(<App />);

    expect(await screen.findByRole("button", { name: "账户: 受邀用户" })).toBeInTheDocument();
    expect(screen.getByText("受邀用户的工作区")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("menuitem", { name: "退出登录" }));

    await waitFor(() => {
      expect(screen.getByTestId("invitation-access-page")).toBeInTheDocument();
    });
    expect(fetch).toHaveBeenCalledWith("/api/auth/logout", {
      credentials: "same-origin",
      method: "POST",
      headers: { "X-CSRF-Token": "csrf-token" },
    });
  });
});

function json(value: unknown, status = 200) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json" },
  });
}
