import React, { useEffect, useState } from "react";
import { api } from "../api";

export const SettingsModal: React.FC<{
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
  onAuthTokenChanged?: () => void;
  onResetPreferences?: () => void;
}> = ({ open, onClose, onSaved, onAuthTokenChanged, onResetPreferences }) => {
  const [settings, setSettings] = useState<any>(null);
  const [secStatus, setSecStatus] = useState<any>(null);
  const [watchdog, setWatchdog] = useState<any>(null);
  const [routingMode, setRoutingMode] = useState("local-only");
  const [googleTier, setGoogleTier] = useState("AI_PRO_1500");
  const [customBg, setCustomBg] = useState("#0E1117");
  const [customGrid, setCustomGrid] = useState("#1F2430");
  const [customBull, setCustomBull] = useState("#26A69A");
  const [customBear, setCustomBear] = useState("#EF5350");
  const [customRes, setCustomRes] = useState("#EF5350");
  const [customSup, setCustomSup] = useState("#4CAF50");
  const [customKeyLvl, setCustomKeyLvl] = useState("#FF9800");
  const [backupPass, setBackupPass] = useState("");
  const [bearerTokenInput, setBearerTokenInput] = useState(() =>
    typeof window !== "undefined" ? window.sessionStorage.getItem("traddy_bearer_token") || "" : "",
  );
  const [lastBackupHex, setLastBackupHex] = useState("");
  const [opsMsg, setOpsMsg] = useState("");
  const [statusMsg, setStatusMsg] = useState("");
  const [exportInfo, setExportInfo] = useState("");

  const loadHealth = () => {
    api
      .settings()
      .then((d) => {
        setSettings(d);
        if (d.model_routing_mode) setRoutingMode(d.model_routing_mode);
        if (d.google_tier) setGoogleTier(d.google_tier);
      })
      .catch((e) => setStatusMsg(`Settings load error: ${e.message}`));
    api.opsSecurityStatus().then(setSecStatus).catch(() => {});
    api.watchdog().then(setWatchdog).catch(() => {});
  };

  useEffect(() => {
    if (!open) return;
    setBearerTokenInput(
      typeof window !== "undefined" ? window.sessionStorage.getItem("traddy_bearer_token") || "" : "",
    );
    loadHealth();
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
          grid: customGrid,
          text: "#C9D1D9",
          crosshair: "#8B949E",
          candle_bull_body: customBull,
          candle_bull_border: customBull,
          candle_bull_wick: customBull,
          candle_bear_body: customBear,
          candle_bear_border: customBear,
          candle_bear_wick: customBear,
          level_resistance: customRes,
          level_key_intermediate: customKeyLvl,
          level_support: customSup,
          level_pivot: "#2962FF",
        },
      });
      setStatusMsg(
        "Saved 'User Custom Chart Profile' (chart colors remain strictly independent of shell monochrome theme).",
      );
      onSaved();
    } catch (e: any) {
      setStatusMsg(`Profile save failed: ${e.message}`);
    }
  };

  const exportHindsight = async () => {
    try {
      const res = await api.exportMemory();
      const blob = new Blob([JSON.stringify(res, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `traddy-hindsight-export-${Date.now()}.json`;
      a.click();
      URL.revokeObjectURL(url);
      setExportInfo(
        `Exported & downloaded ${res.exported_count} Hindsight memory records across ${Object.keys(res.bank_counts || {}).length} banks (schema v${res.schema_version}).`,
      );
    } catch (e: any) {
      setExportInfo(`Export failed: ${e.message}`);
    }
  };

  const runEncryptedBackup = async () => {
    if (backupPass.length < 8) {
      setOpsMsg("Enter a backup passphrase of at least 8 characters.");
      return;
    }
    try {
      const res = await api.opsBackup(backupPass);
      setLastBackupHex(res.backup_hex);
      setOpsMsg(
        `Encrypted backup ready (${res.aead_algorithm}): ${res.file_count} WAL files, ${res.encrypted_bytes} bytes.`,
      );
      loadHealth();
    } catch (e: any) {
      setOpsMsg(`Backup failed: ${e.message}`);
    }
  };

  const runRestoreVerify = async () => {
    if (!lastBackupHex || backupPass.length < 8) {
      setOpsMsg("Create a backup first and keep the matching passphrase entered to verify.");
      return;
    }
    try {
      const res = await api.opsRestoreVerify(backupPass, lastBackupHex);
      setOpsMsg(
        `Verified authenticated backup (${res.summary?.aead_algorithm}): ${res.summary?.verified_files} files (${res.summary?.total_bytes} bytes) SHA-256 intact.`,
      );
    } catch (e: any) {
      setOpsMsg(`Restore verification FAILED: ${e.message}`);
    }
  };

  const runReconcile = async () => {
    try {
      const res = await api.opsReconcile();
      setOpsMsg(
        `Reconcile [${res.account_id} vs ${res.compared_source}]: ${res.status} (${res.internal_open_positions} open, locked=${res.account_locked_unknown}).`,
      );
    } catch (e: any) {
      setOpsMsg(`Reconcile error: ${e.message}`);
    }
  };

  const runPruneAudit = async () => {
    try {
      const res = await api.opsPruneAudit(5000, 90);
      setOpsMsg(
        `Audit retention pruned ${res.report?.pruned_rows ?? 0} rows (${res.report?.remaining_rows ?? 0} retained; anchored chain verified=${res.anchored_chain_verified}).`,
      );
      loadHealth();
    } catch (e: any) {
      setOpsMsg(`Prune failed: ${e.message}`);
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
        style={{ width: "min(760px, 95vw)", padding: 16, maxHeight: "88vh", overflowY: "auto" }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="panel-header" style={{ marginBottom: 4 }}>
          <h2 className="panel-title">Workstation Settings — Routing, Risk, Chart Palette, AEAD Backup & Ops</h2>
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
          <div className="kpi-label">Independent Chart Color Palette Editor (Shell Stays Strict Monochrome)</div>
          <div className="row" style={{ flexWrap: "wrap", gap: 10 }}>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Canvas BG</span>
              <input type="color" value={customBg} onChange={(e) => setCustomBg(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Grid</span>
              <input type="color" value={customGrid} onChange={(e) => setCustomGrid(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Bull Candle</span>
              <input type="color" value={customBull} onChange={(e) => setCustomBull(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Bear Candle</span>
              <input type="color" value={customBear} onChange={(e) => setCustomBear(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Resistance</span>
              <input type="color" value={customRes} onChange={(e) => setCustomRes(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Support</span>
              <input type="color" value={customSup} onChange={(e) => setCustomSup(e.target.value)} />
            </label>
            <label className="row" style={{ fontSize: 11 }}>
              <span>Key Level</span>
              <input type="color" value={customKeyLvl} onChange={(e) => setCustomKeyLvl(e.target.value)} />
            </label>
            <button className="btn small" onClick={saveCustomChartProfile}>
              Save Custom Chart Profile
            </button>
          </div>
        </div>

        <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
          <div className="kpi-label">Local Security, Watchdog Health & RFC 8439 AEAD Encrypted WAL Backup</div>
          <div className="mono" style={{ fontSize: 11, display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))", gap: 6 }}>
            <div>Secret Store: <strong>{secStatus?.secret_store_backend || "detecting"}</strong></div>
            <div>Audit Chain: <strong className="text-pos">{secStatus?.audit_chain_verified_entries ?? "—"} entries</strong></div>
            <div>Loopback Auth: <strong>{secStatus?.loopback_auth_enabled ? "SCOPED BEARER" : "LOCALHOST OPEN"}</strong></div>
            <div>Cache Hit Rate: <strong>{watchdog?.pipeline_cache_hit_rate_pct ?? 0}% (p95 {watchdog?.pipeline_p95_us ?? 0}µs)</strong></div>
          </div>
          <div className="row" style={{ flexWrap: "wrap", gap: 8 }}>
            <input
              type="password"
              className="input mono"
              placeholder="AEAD backup passphrase (>=8 chars)"
              value={backupPass}
              onChange={(e) => setBackupPass(e.target.value)}
              style={{ flex: "1 1 200px", minWidth: 180 }}
            />
            <button className="btn small" onClick={runEncryptedBackup}>
              Create AEAD WAL Backup
            </button>
            <button className="btn small" onClick={runRestoreVerify} disabled={!lastBackupHex}>
              Verify Restore Integrity
            </button>
            <button className="btn small" onClick={runReconcile}>
              Reconcile Broker
            </button>
            <button className="btn small" onClick={runPruneAudit}>
              Prune Audit (90d)
            </button>
          </div>
          <div className="row" style={{ flexWrap: "wrap", gap: 8 }}>
            <input
              type="password"
              aria-label="Enterprise Bearer Token"
              className="input mono"
              placeholder="Optional Enterprise Bearer JWT or trd_ API key (sessionStorage only)"
              value={bearerTokenInput}
              onChange={(e) => setBearerTokenInput(e.target.value)}
              style={{ flex: "1 1 220px", minWidth: 180 }}
            />
            <button
              className="btn small"
              onClick={() => {
                const tok = bearerTokenInput.trim();
                if (tok) {
                  window.sessionStorage.setItem("traddy_bearer_token", tok);
                  setOpsMsg("Saved Enterprise Bearer token in sessionStorage; re-handshaking WebSocket & tenant context.");
                } else {
                  window.sessionStorage.removeItem("traddy_bearer_token");
                  setOpsMsg("Cleared sessionStorage Enterprise Bearer token; re-handshaking WebSocket & tenant context.");
                }
                if (onAuthTokenChanged) {
                  onAuthTokenChanged();
                } else {
                  onSaved();
                }
                loadHealth();
              }}
            >
              Save Bearer Token
            </button>
          </div>
          {opsMsg && <div className="mono" style={{ fontSize: 11, color: "var(--ink)" }}>{opsMsg}</div>}
        </div>

        <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
          <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap", gap: 8 }}>
            <div className="kpi-label">Hindsight Memory Hygiene & Workstation UI Defaults</div>
            <div className="row" style={{ gap: 8 }}>
              <button
                className="btn small"
                onClick={() => {
                  if (onResetPreferences) {
                    onResetPreferences();
                  } else {
                    localStorage.removeItem("traddy_theme");
                    localStorage.removeItem("traddy_symbol");
                    localStorage.removeItem("traddy_profile_id");
                    localStorage.removeItem("traddy_sidebar_width");
                    localStorage.removeItem("traddy_terminal_layout");
                    document.documentElement.setAttribute("data-theme", "dark");
                  }
                  setStatusMsg("Reset local UI preferences (Dark Mode default restored; localStorage cleared).");
                }}
              >
                Reset UI Preferences
              </button>
              <button className="btn small" onClick={exportHindsight}>
                Download Hindsight JSON
              </button>
            </div>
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
