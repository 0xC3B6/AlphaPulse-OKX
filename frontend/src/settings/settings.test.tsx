import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { translations } from "../i18n";
import type { WorkspaceTradingSettings } from "../types";
import { TradingSettingsPage } from "./TradingSettingsPage";

const settings: WorkspaceTradingSettings = {
  workspace_id: "22222222-2222-4222-8222-222222222222",
  initial_balance: 10_000,
  default_leverage: 10,
  max_open_positions: 5,
  initial_balance_locked: false,
  updated_at_ms: 1_721_520_000_000,
};

describe("TradingSettingsPage", () => {
  it("shows the confirmed defaults and recommendations in Chinese", () => {
    render(
      <TradingSettingsPage copy={translations.zh} onSave={vi.fn()} settings={settings} />,
    );

    expect(screen.getByRole("heading", { name: "交易设置" })).toBeInTheDocument();
    expect(screen.getByLabelText("模拟账户初始资金")).toHaveValue(10_000);
    expect(screen.getByLabelText("默认杠杆")).toHaveValue(10);
    expect(screen.getByLabelText("最大同时持仓数")).toHaveValue("5");
    expect(screen.getByText("推荐: 10x")).toBeInTheDocument();
    expect(screen.getByText("推荐: 5")).toBeInTheDocument();
  });

  it("submits custom values with the English form", async () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    render(
      <TradingSettingsPage copy={translations.en} onSave={onSave} settings={settings} />,
    );

    fireEvent.change(screen.getByLabelText("Initial paper balance"), {
      target: { value: "25000" },
    });
    fireEvent.change(screen.getByLabelText("Default leverage"), {
      target: { value: "12" },
    });
    fireEvent.change(screen.getByLabelText("Maximum concurrent positions"), {
      target: { value: "3" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save trading settings" }));

    await waitFor(() => {
      expect(onSave).toHaveBeenCalledWith({
        initial_balance: 25_000,
        default_leverage: 12,
        max_open_positions: 3,
      });
    });
    expect(await screen.findByText("Trading settings saved")).toBeInTheDocument();
  });

  it("locks the initial balance when trading history already exists", () => {
    render(
      <TradingSettingsPage
        copy={translations.zh}
        initialBalanceLocked
        onSave={vi.fn()}
        settings={settings}
      />,
    );

    expect(screen.getByLabelText("模拟账户初始资金")).toBeDisabled();
    expect(screen.getByText(/重置模拟账户后才能修改初始资金/)).toBeInTheDocument();
  });
});
