import React, { useEffect, useState } from "react";
import { api } from "../api";

export const SettingsModal: React.FC<{
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
}> = ({ open, onClose, onSaved }) => {
  const [settings, setSettings] = useState<any>(null);
  const [routingMode, setRoutingMode] = useState("local-only");
  const [googleTier, setGoogleTier] = useState("AI_PRO_1500");
  const [customBg, setCustomBg] = useState("#0E1117");
  const [customBull, setCustomBull] = useState("#26A69A");
  const [customBear, setCustomBear] = useState("#EF5350");
  const [statusMsg, setStatusMsg] = useState("");
  const [exportInfo, setExportInfo] = useState("");

  useEffect(() => {
    if (!open) return;
    api
      .settings()
      .then((d) => {
        setSettings(d);
        if (d.model_routing_mode) setRoutingMode(d.model_routing_mode);
        if (d.google_tier) setGoogleTier(d.google_tier);
      })
      .catch((e) => setStatusMsg(`Settings load error: ${e.message}`));
  }, [open]);

  if (!open) return null;

  const saveAll = async () => {
    try {
      const res = await api.saveSettings({
        model_routing_mode: routingMode,
        google_tier: googleTier,
      });
      setStatusMsg(
        `Saved: routing=${res.model_routing_mode}, Google tier=${res.google_tier} (${res.google_daily_quota} req/day ref), API budget=$${res.incremental_api_budget_usd}.00`,
      );
      onSaved();
    } catch (e: any) {
      setStatusMsg(`Save failed: ${e.message}`);
    }
  };

  const saveCustomChartProfile = async () => {
    try {
      await api.saveSettings({
        custom_chart_profile: {
          id: "user_custom_profile",
          name: "User Custom Chart Profile",
          provenance: "Configured in Workstation Settings",
          provisional: false,
          background: customBg,
          grid: "#1F2430",
          text: "#C9D1D9",
          crosshair: "#8B949E",
          candle_bull_body: customBull,
          candle_bull_border: customBull,
          candle_bull_wick: customBull,
          candle_bear_body: customBear,
          candle_bear_border: customBear,
          candle_bear_wick: customBear,
          level_resistance: "#EF5350",
          level_key_intermediate: "#FF9800",
          level_support: "#4CAF50",
          level_pivot: "#2962FF",
        },
      });
      setStatusMsg("Saved 'User Custom Chart Profile' (chart colors remain independent of shell monochrome theme).");
      onSaved();
    } catch (e: any) {
      setStatusMsg(`Profile save failed: ${e.message}`);
    }
  };

  const exportHindsight = async () => {
    try {
      const res = await api.exportMemory();
      setExportInfo(
        `Exported ${res.exported_count} Hindsight memory records across ${Object.keys(res.bank_counts || {}).length} banks (schema v${res.schema_version}).`,
      );
    } catch (e: any) {
      setExportInfo(`Export failed: ${e.message}`);
    }
  };

  return (
    <div
      className="modal-backdrop"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="Workstation Settings"
    >
      <div
        className="modal-panel stack"
        style={{ width: "min(680px, 94vw)", padding: 16, maxHeight: "86vh", overflowY: "auto" }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="panel-header" style={{ marginBottom: 4 }}>
          <h2 className="panel-title">Workstation Settings — Routing, Risk, Chart Profile & Hindsight</h2>
          <button className="btn small" onClick={onClose}>
            Close (Esc)
          </button>
        </div>

        <div className="grid-2" style={{ marginBottom: 0 }}>
          <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
            <div className="kpi-label">Model Routing & Google Quota Tier</div>
            <label className="stack" style={{ gap: 3 }}>
              <span className="text-muted" style={{ fontSize: 11 }}>Routing Mode</span>
              <select
                className="select mono"
                value={routingMode}
                onChange={(e) => setRoutingMode(e.target.value)}
              >
                <option value="local-only">LOCAL_ONLY ($0)</option>
                <option value="subscription-assisted">SUBSCRIPTION_ASSISTED ($0)</option>
                <option value="google-preferred">GOOGLE_PREFERRED ($0)</option>
                <option value="hybrid">HYBRID ($0)</option>
              </select>
            </label>
            <label className="stack" style={{ gap: 3 }}>
              <span className="text-muted" style={{ fontSize: 11 }}>Google CLI Quota Reference Tier</span>
              <select
                className="select mono"
                value={googleTier}
                onChange={(e) => setGoogleTier(e.target.value)}
              >
                <option value="FREE_1000">Free Individual (1,000 req/day ref)</option>
                <option value="AI_PRO_1500">Google AI Pro (1,500 req/day ref)</option>
                <option value="AI_ULTRA_2000">Google AI Ultra (2,000 req/day ref)</option>
                <option value="DISABLED">Disabled (Local Deterministic Only)</option>
              </select>
            </label>
            <button className="btn small primary" onClick={saveAll}>
              Save Routing & Quota Tier
            </button>
          </div>

          <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
            <div className="kpi-label">Immutable Execution & Risk Safety Gates</div>
            <div className="mono" style={{ fontSize: 11.5 }}>
              <div>Execution Mode: <strong>{settings?.execution_mode || "PAPER"}</strong></div>
              <div>Automated Live Submission: <strong className="text-neg">DISABLED (HARD LOCK)</strong></div>
              <div>Incremental API Budget: <strong className="text-pos">${settings?.incremental_api_budget_usd ?? 0}.00</strong></div>
              <div>Max Risk / Trade: <strong>{settings?.risk_limits?.max_risk_pct_per_trade != null ? `${settings.risk_limits.max_risk_pct_per_trade}%` : "UNSET (FAIL-CLOSED)"}</strong></div>
              <div>Daily Loss Cap: <strong>{settings?.risk_limits?.max_daily_loss_pct != null ? `${settings.risk_limits.max_daily_loss_pct}%` : "UNSET (FAIL-CLOSED)"}</strong></div>
              <div>Max Drawdown Cap: <strong>{settings?.risk_limits?.max_total_drawdown_pct != null ? `${settings.risk_limits.max_total_drawdown_pct}%` : "UNSET (FAIL-CLOSED)"}</strong></div>
              <div>Max Leverage / Exposure: <strong>{settings?.risk_limits?.max_leverage != null ? `${settings.risk_limits.max_leverage}x` : "UNSET (FAIL-CLOSED)"}</strong></div>
            </div>
          </div>
        </div>

        <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
          <div className="kpi-label">Independent Chart Color Profile Editor (Shell Stays Strict Monochrome)</div>
          <div className="row">
            <label className="row" style={{ fontSize: 11.5 }}>
              <span>Canvas BG</span>
              <input type="color" value={customBg} onChange={(e) => setCustomBg(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11.5 }}>
              <span>Bull Candle</span>
              <input type="color" value={customBull} onChange={(e) => setCustomBull(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11.5 }}>
              <span>Bear Candle</span>
              <input type="color" value={customBear} onChange={(e) => setCustomBear(e.target.value)} />
            </label>
            <button className="btn small" onClick={saveCustomChartProfile}>
              Save Custom Chart Profile
            </button>
          </div>
        </div>

        <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
          <div className="row" style={{ justifyContent: "space-between" }}>
            <div className="kpi-label">Hindsight Memory Hygiene & Snapshot Export</div>
            <button className="btn small" onClick={exportHindsight}>
              Verify & Export Hindsight JSON
            </button>
          </div>
          {exportInfo && <div className="mono text-pos" style={{ fontSize: 11 }}>{exportInfo}</div>}
        </div>

        {statusMsg && (
          <div className="panel mono text-pos" style={{ padding: 8, fontSize: 11.5 }}>
            {statusMsg}
          </div>
        )}
      </div>
    </div>
  );
};
