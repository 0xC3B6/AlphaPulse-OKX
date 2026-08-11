import { afterEach, describe, expect, it, vi } from "vitest";

import {
  bindEmail,
  changePassword,
  createAdminInvitation,
  fetchAuthStatus,
  fetchAdminInvitations,
  fetchAdminUsers,
  fetchBootstrap,
  fetchTradingSettings,
  loginLocal,
  logout,
  registerLocal,
  redeemInvitation,
  resolveApiUrl,
  resolveWebSocketUrl,
  updateTradingSettings,
} from "./api";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("production transport URLs", () => {
  it("uses same-origin API paths when no backend override is configured", () => {
    expect(resolveApiUrl("/api/snapshot", "")).toBe("/api/snapshot");
  });

  it("normalizes an explicit backend URL", () => {
    expect(resolveApiUrl("/api/snapshot", "https://example.test///")).toBe(
      "https://example.test/api/snapshot",
    );
  });

  it("derives same-origin WebSocket URLs from the browser location", () => {
    expect(
      resolveWebSocketUrl("/ws", "", {
        protocol: "https:",
        host: "radar.example.test",
      }),
    ).toBe("wss://radar.example.test/ws");
  });

  it("converts an explicit HTTPS backend URL to WSS", () => {
    expect(
      resolveWebSocketUrl("/ws", "https://api.example.test/", {
        protocol: "http:",
        host: "ignored.example.test",
      }),
    ).toBe("wss://api.example.test/ws");
  });
});

describe("workspace trading settings", () => {
  it("loads settings with same-origin credentials", async () => {
    const fetch = vi.spyOn(globalThis, "fetch").mockImplementation(async () =>
      new Response(
        JSON.stringify({
          workspace_id: "workspace-1",
          initial_balance: 10000,
          default_leverage: 10,
          max_open_positions: 5,
          initial_balance_locked: false,
          updated_at_ms: 1,
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      ),
    );

    await expect(fetchTradingSettings()).resolves.toMatchObject({
      initial_balance: 10000,
      default_leverage: 10,
      max_open_positions: 5,
    });
    expect(fetch).toHaveBeenCalledWith("/api/settings/trading", {
      credentials: "same-origin",
    });
  });

  it("sends CSRF and confirmed custom values when saving", async () => {
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(
        JSON.stringify({
          workspace_id: "workspace-1",
          initial_balance: 25000,
          default_leverage: 12,
          max_open_positions: 3,
          initial_balance_locked: false,
          updated_at_ms: 2,
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      ),
    );

    await updateTradingSettings(
      {
        initial_balance: 25000,
        default_leverage: 12,
        max_open_positions: 3,
      },
      "csrf-token",
    );

    expect(fetch).toHaveBeenCalledWith("/api/settings/trading", {
      credentials: "same-origin",
      method: "PUT",
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": "csrf-token",
      },
      body: JSON.stringify({
        initial_balance: 25000,
        default_leverage: 12,
        max_open_positions: 3,
      }),
    });
  });
});

describe("platform user administration", () => {
  it("loads the directory and creates an invitation with CSRF protection", async () => {
    const fetch = vi.spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(new Response(JSON.stringify([]), {
        status: 200,
        headers: { "content-type": "application/json" },
      }))
      .mockResolvedValueOnce(new Response(JSON.stringify([]), {
        status: 200,
        headers: { "content-type": "application/json" },
      }))
      .mockResolvedValueOnce(new Response(JSON.stringify({
        code: "ABCD-EF23-GHJK-LMNP",
        invitation: {
          id: "11111111-1111-4111-8111-111111111111",
          status: "pending",
          expires_at_ms: 2,
          created_at_ms: 1,
          consumed_at_ms: null,
        },
      }), {
        status: 201,
        headers: { "content-type": "application/json" },
      }));

    await expect(fetchAdminUsers()).resolves.toEqual([]);
    await expect(fetchAdminInvitations()).resolves.toEqual([]);
    await expect(createAdminInvitation(7, "csrf-token")).resolves.toMatchObject({
      code: "ABCD-EF23-GHJK-LMNP",
    });

    expect(fetch).toHaveBeenNthCalledWith(1, "/api/admin/users", {
      credentials: "same-origin",
    });
    expect(fetch).toHaveBeenNthCalledWith(2, "/api/admin/invitations", {
      credentials: "same-origin",
    });
    expect(fetch).toHaveBeenNthCalledWith(3, "/api/admin/invitations", {
      credentials: "same-origin",
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": "csrf-token",
      },
      body: JSON.stringify({ expires_in_days: 7 }),
    });
  });
});

describe("authentication transport", () => {
  it("loads the public authentication mode before requesting private data", async () => {
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(JSON.stringify({ mode: "oidc" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );

    await expect(fetchAuthStatus()).resolves.toEqual({ mode: "oidc" });
    expect(fetch).toHaveBeenCalledWith("/api/auth/status", {
      credentials: "same-origin",
    });
  });

  it("recognizes local username/password deployments", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(JSON.stringify({ mode: "local" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );

    await expect(fetchAuthStatus()).resolves.toEqual({ mode: "local" });
  });

  it("keeps legacy access available when a rolling proxy returns the SPA document", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response("<!doctype html><title>Crypto Radar</title>", {
        status: 200,
        headers: { "content-type": "text/html" },
      }),
    );

    await expect(fetchAuthStatus()).resolves.toEqual({ mode: "disabled" });
  });

  it("prepares an invitation in a same-origin JSON request before redirecting to login", async () => {
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(JSON.stringify({ login_path: "/auth/login" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );

    await expect(redeemInvitation("ABCD-EF23-GHJK-LMNP")).resolves.toEqual({
      login_path: "/auth/login",
    });
    expect(fetch).toHaveBeenCalledWith("/api/auth/invitations/redeem", {
      credentials: "same-origin",
      method: "POST",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ invitation_code: "ABCD-EF23-GHJK-LMNP" }),
    });
  });

  it("keeps the CSRF token in a request header when logging out", async () => {
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(null, { status: 204 }),
    );

    await expect(logout("csrf-token")).resolves.toBeUndefined();
    expect(fetch).toHaveBeenCalledWith("/api/auth/logout", {
      credentials: "same-origin",
      method: "POST",
      headers: { "X-CSRF-Token": "csrf-token" },
    });
  });

  it("submits local login and invitation registration without exposing credentials in URLs", async () => {
    const fetch = vi.spyOn(globalThis, "fetch").mockImplementation(async () =>
      new Response(
        JSON.stringify({
          account_security: {
            username: "admin",
            password_change_required: true,
            email: null,
            email_verified: false,
          },
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      ),
    );

    await loginLocal("admin", "bootstrap-password");
    await registerLocal("ABCD-EF23-GHJK-LMNP", "member_1", "member-password");

    expect(fetch).toHaveBeenNthCalledWith(1, "/api/auth/login", {
      credentials: "same-origin",
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username: "admin", password: "bootstrap-password" }),
    });
    expect(fetch).toHaveBeenNthCalledWith(2, "/api/auth/register", {
      credentials: "same-origin",
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        invitation_code: "ABCD-EF23-GHJK-LMNP",
        username: "member_1",
        password: "member-password",
      }),
    });
  });

  it("uses CSRF-protected account endpoints for password rotation and unverified email binding", async () => {
    const security = {
      username: "admin",
      password_change_required: false,
      email: "admin@example.test",
      email_verified: false,
    };
    const fetch = vi.spyOn(globalThis, "fetch").mockImplementation(async () =>
      new Response(JSON.stringify(security), {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );

    await expect(changePassword("old-password", "new-password", "csrf-new")).resolves.toEqual(
      security,
    );
    await expect(bindEmail("admin@example.test", "csrf-new")).resolves.toEqual(security);

    expect(fetch).toHaveBeenNthCalledWith(1, "/api/account/password", {
      credentials: "same-origin",
      method: "PUT",
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": "csrf-new",
      },
      body: JSON.stringify({
        current_password: "old-password",
        new_password: "new-password",
      }),
    });
    expect(fetch).toHaveBeenNthCalledWith(2, "/api/account/email", {
      credentials: "same-origin",
      method: "PUT",
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": "csrf-new",
      },
      body: JSON.stringify({ email: "admin@example.test" }),
    });
  });

  it("preserves the structured authentication failure for the access gate", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(
        JSON.stringify({
          error: {
            code: "AUTH_REQUIRED",
            message_key: "errors.authRequired",
            request_id: "request-1",
            details: {},
          },
        }),
        { status: 401, headers: { "content-type": "application/json" } },
      ),
    );

    await expect(fetchBootstrap()).rejects.toMatchObject({
      code: "AUTH_REQUIRED",
      status: 401,
    });
  });
});
