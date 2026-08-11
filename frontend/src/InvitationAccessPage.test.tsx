import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { InvitationAccessPage, normalizeInvitationCode } from "./InvitationAccessPage";

describe("InvitationAccessPage", () => {
  it("normalizes a pasted invitation code to the approved XXXX-XXXX-XXXX-XXXX format", () => {
    expect(normalizeInvitationCode(" abcd-ef23-ghjk-lmnp ")).toBe("ABCD-EF23-GHJK-LMNP");
    expect(normalizeInvitationCode("AB0D")).toBe("ABD");
  });

  it("submits a complete invitation code without storing it in the page", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<InvitationAccessPage language="zh" onLogin={vi.fn()} onSubmit={onSubmit} />);

    const input = screen.getByLabelText("邀请码");
    fireEvent.change(input, { target: { value: "abcd-ef23-ghjk-lmnp" } });
    expect(input).toHaveValue("ABCD-EF23-GHJK-LMNP");

    fireEvent.click(screen.getByRole("button", { name: "使用邀请码继续" }));
    await waitFor(() => {
      expect(onSubmit).toHaveBeenCalledWith("ABCD-EF23-GHJK-LMNP");
    });
  });

  it("does not send an incomplete invitation code", () => {
    const onSubmit = vi.fn();
    render(<InvitationAccessPage language="en" onLogin={vi.fn()} onSubmit={onSubmit} />);

    fireEvent.change(screen.getByLabelText("Invitation code"), {
      target: { value: "ABCD-EF23" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Continue with invitation" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent("XXXX-XXXX-XXXX-XXXX");
  });

  it("offers a direct OIDC login for an existing account", () => {
    const onLogin = vi.fn();
    render(<InvitationAccessPage language="en" onLogin={onLogin} onSubmit={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Log in" }));
    expect(onLogin).toHaveBeenCalledOnce();
  });
});
