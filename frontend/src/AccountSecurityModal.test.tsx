import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { AccountSecurityModal } from "./AccountSecurityModal";

const security = {
  username: "admin",
  password_change_required: true,
  email: null,
  email_verified: false,
};

describe("AccountSecurityModal", () => {
  it("changes a bootstrap password and records an explicitly unverified contact email", async () => {
    const onChangePassword = vi.fn().mockResolvedValue({
      ...security,
      password_change_required: false,
    });
    const onBindEmail = vi.fn().mockResolvedValue({
      ...security,
      email: "admin@example.test",
    });
    render(
      <AccountSecurityModal
        csrfToken="csrf-token"
        language="zh"
        onBindEmail={onBindEmail}
        onChangePassword={onChangePassword}
        onClose={vi.fn()}
        security={security}
      />,
    );

    expect(screen.getByText("暂未启用邮箱验证；该邮箱暂不用于密码找回。")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("当前密码"), { target: { value: "bootstrap-password" } });
    const newPassword = screen.getAllByLabelText("新密码");
    fireEvent.change(newPassword[0], { target: { value: "updated-password-456" } });
    fireEvent.change(screen.getByLabelText("确认新密码"), {
      target: { value: "updated-password-456" },
    });
    fireEvent.click(screen.getByRole("button", { name: "更新密码" }));

    await waitFor(() => {
      expect(onChangePassword).toHaveBeenCalledWith(
        "bootstrap-password",
        "updated-password-456",
        "csrf-token",
      );
    });

    fireEvent.change(screen.getByLabelText("联系邮箱"), {
      target: { value: "admin@example.test" },
    });
    fireEvent.click(screen.getByRole("button", { name: "绑定邮箱" }));
    await waitFor(() => {
      expect(onBindEmail).toHaveBeenCalledWith("admin@example.test", "csrf-token");
    });
  });
});
