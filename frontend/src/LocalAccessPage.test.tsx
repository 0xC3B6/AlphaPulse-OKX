import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { LocalAccessPage } from "./LocalAccessPage";

describe("LocalAccessPage", () => {
  it("starts with the admin username and submits a canonical local login", async () => {
    const onLogin = vi.fn().mockResolvedValue(undefined);
    render(<LocalAccessPage language="zh" onLogin={onLogin} onRegister={vi.fn()} />);

    expect(screen.getByLabelText("用户名")).toHaveValue("admin");
    fireEvent.change(screen.getByLabelText("密码"), { target: { value: "bootstrap-password" } });
    fireEvent.click(screen.getByRole("button", { name: "登录" }));

    await waitFor(() => {
      expect(onLogin).toHaveBeenCalledWith("admin", "bootstrap-password");
    });
  });

  it("normalizes the invitation code and requires a matching local password during registration", async () => {
    const onRegister = vi.fn().mockResolvedValue(undefined);
    render(<LocalAccessPage language="zh" onLogin={vi.fn()} onRegister={onRegister} />);

    fireEvent.click(screen.getByRole("button", { name: "使用邀请码注册" }));
    fireEvent.change(screen.getByLabelText("邀请码"), {
      target: { value: "abcd-ef23-ghjk-lmnp" },
    });
    fireEvent.change(screen.getByLabelText("用户名"), { target: { value: "Member_1" } });
    fireEvent.change(screen.getByLabelText("密码"), { target: { value: "member-password-123" } });
    fireEvent.change(screen.getByLabelText("确认密码"), {
      target: { value: "member-password-123" },
    });
    fireEvent.click(screen.getByRole("button", { name: "继续" }));

    await waitFor(() => {
      expect(onRegister).toHaveBeenCalledWith(
        "ABCD-EF23-GHJK-LMNP",
        "member_1",
        "member-password-123",
      );
    });
  });
});
