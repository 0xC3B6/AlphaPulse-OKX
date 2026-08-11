import { afterEach, describe, expect, it, vi } from "vitest";

import {
  fetchTradingSettings,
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
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(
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
