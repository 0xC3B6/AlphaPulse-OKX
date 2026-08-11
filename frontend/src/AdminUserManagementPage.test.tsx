import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { AdminUserManagementPage } from "./AdminUserManagementPage";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("AdminUserManagementPage", () => {
  it("creates a one-time invitation and keeps private account data out of the directory", async () => {
    const fetch = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url.includes("/api/admin/users")) {
        return json([
          {
            id: "11111111-1111-4111-8111-111111111111",
            display_name: "Member One",
            status: "active",
            created_at_ms: 1,
            username: "member_1",
            last_login_at_ms: null,
            email_bound: true,
            email_verified: false,
          },
        ]);
      }
      if (url.includes("/api/admin/invitations") && init?.method === "POST") {
        return json({
          code: "ABCD-EF23-GHJK-LMNP",
          invitation: {
            id: "22222222-2222-4222-8222-222222222222",
            status: "pending",
            expires_at_ms: 2,
            created_at_ms: 1,
            consumed_at_ms: null,
          },
        }, 201);
      }
      return json([]);
    });
    vi.stubGlobal("fetch", fetch);

    render(<AdminUserManagementPage csrfToken="csrf-token" language="zh" />);

    expect(await screen.findByText("member_1")).toBeInTheDocument();
    expect(screen.getByText("这里只显示账户目录状态。密码、邮箱内容、工作区和交易数据均不会展示或读取。")).toBeInTheDocument();
    expect(screen.queryByText("member@example.test")).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("有效期"), { target: { value: "14" } });
    fireEvent.click(screen.getByRole("button", { name: "生成邀请码" }));

    expect(await screen.findByText("ABCD-EF23-GHJK-LMNP")).toBeInTheDocument();
    await waitFor(() => {
      expect(fetch).toHaveBeenCalledWith("/api/admin/invitations", {
        credentials: "same-origin",
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "X-CSRF-Token": "csrf-token",
        },
        body: JSON.stringify({ expires_in_days: 14 }),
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
