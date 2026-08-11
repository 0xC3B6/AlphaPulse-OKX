import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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
  account_security: {
    username: null,
    password_change_required: false,
    email: null,
    email_verified: false,
  },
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

  it("shows user management only to a platform administrator", async () => {
    const adminBootstrap = {
      ...bootstrap,
      user: { ...bootstrap.user, display_name: "admin", email: "" },
      platform_roles: ["platform_admin"],
    };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input);
        if (url.includes("/api/auth/status")) {
          return json({ mode: "local" });
        }
        if (url.includes("/api/bootstrap")) {
          return json(adminBootstrap);
        }
        if (url.includes("/api/admin/users") || url.includes("/api/admin/invitations")) {
          return json([]);
        }
        if (url.includes("/api/macro/btc")) {
          return json(macro);
        }
        return json(snapshot);
      }),
    );

    render(<App />);

    const management = await screen.findByRole("button", { name: "用户管理" });
    fireEvent.click(management);
    expect(await screen.findByTestId("admin-user-management-page")).toBeInTheDocument();
  });
});

describe("local account access gate", () => {
  it("refreshes bootstrap after password rotation so email binding uses the new session CSRF token", async () => {
    let bootstrapRequests = 0;
    const initialLocalBootstrap = {
      ...bootstrap,
      csrf_token: "csrf-initial",
      user: { ...bootstrap.user, display_name: "admin", email: "" },
      account_security: {
        username: "admin",
        password_change_required: true,
        email: null,
        email_verified: false,
      },
    };
    const rotatedLocalBootstrap = {
      ...initialLocalBootstrap,
      csrf_token: "csrf-rotated",
      account_security: {
        ...initialLocalBootstrap.account_security,
        password_change_required: false,
      },
    };
    const fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes("/api/auth/status")) {
        return json({ mode: "local" });
      }
      if (url.includes("/api/bootstrap")) {
        bootstrapRequests += 1;
        if (bootstrapRequests === 1) {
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
        return json(bootstrapRequests === 2 ? initialLocalBootstrap : rotatedLocalBootstrap);
      }
      if (url.includes("/api/auth/login")) {
        return json({ account_security: initialLocalBootstrap.account_security });
      }
      if (url.includes("/api/account/password")) {
        return json(rotatedLocalBootstrap.account_security);
      }
      if (url.includes("/api/account/email")) {
        return json({
          ...rotatedLocalBootstrap.account_security,
          email: "admin@example.test",
        });
      }
      if (url.includes("/api/macro/btc")) {
        return json(macro);
      }
      return json(snapshot);
    });
    vi.stubGlobal("fetch", fetch);

    render(<App />);

    expect(await screen.findByTestId("local-access-page")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("密码"), { target: { value: "bootstrap-password" } });
    fireEvent.click(screen.getByRole("button", { name: "登录" }));

    const dialog = await screen.findByRole("dialog", { name: "账户安全" });
    fireEvent.change(within(dialog).getByLabelText("当前密码"), {
      target: { value: "bootstrap-password" },
    });
    fireEvent.change(within(dialog).getByLabelText("新密码"), {
      target: { value: "updated-password-456" },
    });
    fireEvent.change(within(dialog).getByLabelText("确认新密码"), {
      target: { value: "updated-password-456" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "更新密码" }));

    const notice = await screen.findByTestId("account-security-notice");
    fireEvent.click(within(notice).getByRole("button", { name: "绑定邮箱" }));
    const emailDialog = await screen.findByRole("dialog", { name: "账户安全" });
    fireEvent.change(within(emailDialog).getByLabelText("联系邮箱"), {
      target: { value: "admin@example.test" },
    });
    fireEvent.click(within(emailDialog).getByRole("button", { name: "绑定邮箱" }));

    await waitFor(() => {
      expect(fetch).toHaveBeenCalledWith("/api/account/email", {
        credentials: "same-origin",
        method: "PUT",
        headers: {
          "Content-Type": "application/json",
          "X-CSRF-Token": "csrf-rotated",
        },
        body: JSON.stringify({ email: "admin@example.test" }),
      });
    });
  });
});

function json(value: unknown, status = 200) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json" },
  });
}
