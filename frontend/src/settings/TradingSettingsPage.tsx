import { useEffect, useState, type FormEvent } from "react";
import type { Copy } from "../i18n";
import type { TradingSettingsChanges, WorkspaceTradingSettings } from "../types";

export function TradingSettingsPage({
  copy,
  initialBalanceLocked,
  onSave,
  settings,
}: {
  copy: Copy;
  initialBalanceLocked?: boolean;
  onSave: (settings: TradingSettingsChanges) => Promise<void> | void;
  settings: WorkspaceTradingSettings;
}) {
  const labels = copy.tradingSettings;
  const balanceLocked = initialBalanceLocked ?? settings.initial_balance_locked;
  const [initialBalance, setInitialBalance] = useState(String(settings.initial_balance));
  const [defaultLeverage, setDefaultLeverage] = useState(String(settings.default_leverage));
  const [maxOpenPositions, setMaxOpenPositions] = useState(String(settings.max_open_positions));
  const [status, setStatus] = useState<"idle" | "saving" | "saved">("idle");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setInitialBalance(String(settings.initial_balance));
    setDefaultLeverage(String(settings.default_leverage));
    setMaxOpenPositions(String(settings.max_open_positions));
    setStatus("idle");
    setError(null);
  }, [settings]);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const next = {
      initial_balance: Number(initialBalance),
      default_leverage: Number(defaultLeverage),
      max_open_positions: Number(maxOpenPositions),
    };
    if (!Number.isFinite(next.initial_balance) || next.initial_balance <= 0) {
      setError(labels.invalidInitialBalance);
      return;
    }
    if (
      !Number.isFinite(next.default_leverage) ||
      next.default_leverage < 1 ||
      next.default_leverage > 50
    ) {
      setError(labels.invalidLeverage);
      return;
    }
    if (
      !Number.isInteger(next.max_open_positions) ||
      next.max_open_positions < 1 ||
      next.max_open_positions > 5
    ) {
      setError(labels.invalidMaxOpenPositions);
      return;
    }

    setStatus("saving");
    setError(null);
    try {
      await onSave(next);
      setStatus("saved");
    } catch {
      setStatus("idle");
      setError(labels.saveFailed);
    }
  }

  return (
    <section className="trading-settings-page page-surface" aria-labelledby="trading-settings-title">
      <header className="trading-settings-header">
        <div>
          <h2 id="trading-settings-title">{labels.title}</h2>
          <p>{labels.description}</p>
        </div>
      </header>
      <form className="trading-settings-form" onSubmit={submit}>
        <label className="trading-settings-field">
          <span>{labels.initialBalance}</span>
          <div className="trading-settings-number">
            <input
              aria-label={labels.initialBalance}
              disabled={balanceLocked}
              inputMode="decimal"
              min="0.01"
              onChange={(event) => setInitialBalance(event.target.value)}
              step="0.01"
              type="number"
              value={initialBalance}
            />
            <b>USDT</b>
          </div>
          <small>{balanceLocked ? labels.initialBalanceLocked : labels.initialBalanceHelp}</small>
        </label>

        <label className="trading-settings-field">
          <span>
            {labels.defaultLeverage}
            <em>{labels.recommended}: 10x</em>
          </span>
          <div className="trading-settings-number">
            <input
              aria-label={labels.defaultLeverage}
              inputMode="decimal"
              max="50"
              min="1"
              onChange={(event) => setDefaultLeverage(event.target.value)}
              step="0.1"
              type="number"
              value={defaultLeverage}
            />
            <b>x</b>
          </div>
          <small>{labels.defaultLeverageHelp}</small>
        </label>

        <label className="trading-settings-field">
          <span>
            {labels.maxOpenPositions}
            <em>{labels.recommended}: 5</em>
          </span>
          <select
            aria-label={labels.maxOpenPositions}
            onChange={(event) => setMaxOpenPositions(event.target.value)}
            value={maxOpenPositions}
          >
            {[1, 2, 3, 4, 5].map((value) => (
              <option key={value} value={value}>
                {value}
              </option>
            ))}
          </select>
          <small>{labels.maxOpenPositionsHelp}</small>
        </label>

        <div className="trading-settings-actions">
          <button disabled={status === "saving"} type="submit">
            {status === "saving" ? labels.saving : labels.save}
          </button>
          {status === "saved" ? <p role="status">{labels.saved}</p> : null}
          {error ? <p className="negative" role="alert">{error}</p> : null}
        </div>
      </form>
    </section>
  );
}
