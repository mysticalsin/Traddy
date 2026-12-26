import React, { useEffect, useState } from "react";
import { api } from "../api";
import { contrastRatio, humanizeEnum, statusDotTone } from "../utils/format";
import { SegmentedControl } from "./AgentlyPrimitives";

type SettingsSectionFilter = "all" | "routing" | "risk_chart" | "security";

const PREVIEW_CANDLES: ReadonlyArray<{ o: number; h: number; l: number; c: number }> = [
  { o: 28, h: 42, l: 22, c: 39 },
  { o: 39, h: 56, l: 36, c: 53 },
  { o: 53, h: 59, l: 40, c: 43 },
  { o: 43, h: 47, l: 31, c: 34 },
  { o: 34, h: 54, l: 30, c: 51 },
  { o: 51, h: 72, l: 48, c: 68 },
  { o: 68, h: 74, l: 58, c: 61 },
  { o: 61, h: 86, l: 59, c: 82 },
];

export const SettingsModal: React.FC<{
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
  onAuthTokenChanged?: () => void;
  onResetPreferences?: () => void;
}> = ({ open, onClose, onSaved, onAuthTokenChanged, onResetPreferences }) => {
  const [section, setSection] = useState<SettingsSectionFilter>("all");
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
    setSection("all");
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

  const showRouting = section === "all" || section === "routing";
  const showRiskChart = section === "all" || section === "risk_chart";
  const showSecurity = section === "all" || section === "security";

  const bullContrast = contrastRatio(customBull, customBg);
  const bearContrast = contrastRatio(customBear, customBg);

  const execModeRaw = settings?.execution_mode || "PAPER";
  const riskItems: Array<{ label: string; value: string; tone: "ok" | "warn" | "danger" | "" }> = [
    {
      label: "Execution Mode",
      value: humanizeEnum(execModeRaw),
      tone: statusDotTone(execModeRaw) || "ok",
    },
    {
      label: "Automated Live Submission",
      value: "Disabled · Hard Lock",
      tone: "danger",
    },
    {
      label: "Incremental API Budget",
      value: `$${settings?.incremental_api_budget_usd ?? 0}.00`,
      tone: "ok",
    },
    {
      label: "Max Risk / Trade",
      value:
        settings?.risk_limits?.max_risk_pct_per_trade != null
          ? `${settings.risk_limits.max_risk_pct_per_trade}%`
          : "Unset · Fail-Closed",
      tone: settings?.risk_limits?.max_risk_pct_per_trade != null ? "ok" : "warn",
    },
    {
      label: "Daily Loss Cap",
      value:
        settings?.risk_limits?.max_daily_loss_pct != null
          ? `${settings.risk_limits.max_daily_loss_pct}%`
          : "Unset · Fail-Closed",
      tone: settings?.risk_limits?.max_daily_loss_pct != null ? "ok" : "warn",
    },
    {
      label: "Max Drawdown Cap",
      value:
        settings?.risk_limits?.max_total_drawdown_pct != null
          ? `${settings.risk_limits.max_total_drawdown_pct}%`
          : "Unset · Fail-Closed",
      tone: settings?.risk_limits?.max_total_drawdown_pct != null ? "ok" : "warn",
    },
    {
      label: "Max Leverage / Exposure",
      value:
        settings?.risk_limits?.max_leverage != null
          ? `${settings.risk_limits.max_leverage}x`
          : "Unset · Fail-Closed",
      tone: settings?.risk_limits?.max_leverage != null ? "ok" : "warn",
    },
  ];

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
        style={{
          width: "min(860px, 95vw)",
          padding: "18px 20px",
          maxHeight: "88vh",
          overflowY: "auto",
          gap: 14,
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="panel-header" style={{ marginBottom: 0, paddingBottom: 12 }}>
          <div>
            <h2 className="panel-title" style={{ fontSize: 15 }}>
              Workstation Settings{" "}
              <span className="page-title-muted" style={{ fontSize: 13.5 }}>
                Studio Preferences & Fail-Closed Guardrails
              </span>
            </h2>
          </div>
          <div className="row" style={{ gap: 8 }}>
            <SegmentedControl<SettingsSectionFilter>
              size="sm"
              ariaLabel="Settings Section Filter"
              value={section}
              onChange={setSection}
              options={[
                { value: "all", label: "All" },
                { value: "routing", label: "Routing & AI" },
                { value: "risk_chart", label: "Risk & Chart" },
                { value: "security", label: "Security & Backups" },
              ]}
            />
            <button className="btn small" onClick={onClose}>
              Close (Esc)
            </button>
          </div>
        </div>

        {(showRouting || showRiskChart) && (
          <div
            className={showRouting && showRiskChart ? "grid-2" : "stack"}
            style={{ marginBottom: 0 }}
          >
            {showRouting && (
              <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
                <div className="row" style={{ justifyContent: "space-between" }}>
                  <div className="kpi-label">Model Routing & Google Quota Tier</div>
                  <span className="tag ok mono">$0 Incremental</span>
                </div>
                <label className="stack" style={{ gap: 4 }}>
                  <span className="text-muted" style={{ fontSize: 11 }}>
                    Routing Mode ({humanizeEnum(routingMode)})
                  </span>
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
                <label className="stack" style={{ gap: 4 }}>
                  <span className="text-muted" style={{ fontSize: 11 }}>
                    Google CLI Quota Reference Tier
                  </span>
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
                <div className="row" style={{ justifyContent: "space-between", marginTop: "auto" }}>
                  <span className="text-muted mono" style={{ fontSize: 11 }}>
                    Active: {humanizeEnum(googleTier)}
                  </span>
                  <button className="btn small primary" onClick={saveAll}>
                    Save Routing & Quota Tier
                  </button>
                </div>
              </div>
            )}

            {showRiskChart && (
              <div className="panel stack" style={{ background: "var(--surface-subtle)", gap: 8 }}>
                <div className="row" style={{ justifyContent: "space-between" }}>
                  <div className="kpi-label">Immutable Execution & Risk Safety Gates</div>
                  <span className="tag warn mono">Fail-Closed</span>
                </div>
                <div className="ag-list" style={{ gap: 2 }}>
                  {riskItems.map((item) => (
                    <div
                      key={item.label}
                      className="ag-list-row"
                      style={{ padding: "5px 4px" }}
                    >
                      <span className="text-muted" style={{ fontSize: 11.5 }}>
                        {item.label}
                      </span>
                      <span className={`tag ${item.tone} mono tnum`} style={{ fontSize: 10.5 }}>
                        <span className={`ag-dot ${item.tone}`.trim()} />
                        <strong>{item.value}</strong>
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}

        {showRiskChart && (
          <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <div className="kpi-label">
                Independent Chart Color Palette Editor (Shell Stays Strict Monochrome)
              </div>
              <div className="row" style={{ gap: 6 }}>
                <span className={`tag ${bullContrast >= 3 ? "ok" : "warn"} mono tnum`}>
                  Bull {bullContrast.toFixed(1)}:1
                </span>
                <span className={`tag ${bearContrast >= 3 ? "ok" : "warn"} mono tnum`}>
                  Bear {bearContrast.toFixed(1)}:1
                </span>
              </div>
            </div>

            <div
              style={{
                display: "grid",
                gridTemplateColumns: "minmax(0, 1.15fr) minmax(240px, 0.85fr)",
                gap: 14,
                alignItems: "center",
              }}
            >
              <div className="stack" style={{ gap: 10 }}>
                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: "repeat(auto-fill, minmax(128px, 1fr))",
                    gap: 8,
                  }}
                >
                  {(
                    [
                      ["Canvas BG", customBg, setCustomBg],
                      ["Grid", customGrid, setCustomGrid],
                      ["Bull Candle", customBull, setCustomBull],
                      ["Bear Candle", customBear, setCustomBear],
                      ["Resistance", customRes, setCustomRes],
                      ["Support", customSup, setCustomSup],
                      ["Key Level", customKeyLvl, setCustomKeyLvl],
                    ] as const
                  ).map(([lbl, val, setter]) => (
                    <label
                      key={lbl}
                      className="row"
                      style={{
                        justifyContent: "space-between",
                        fontSize: 11,
                        padding: "5px 8px",
                        borderRadius: "var(--radius-control)",
                        border: "1px solid var(--border)",
                        background: "var(--surface)",
                      }}
                    >
                      <span>{lbl}</span>
                      <input
                        type="color"
                        value={val}
                        onChange={(e) => setter(e.target.value)}
                        style={{
                          width: 24,
                          height: 20,
                          padding: 0,
                          border: "none",
                          background: "transparent",
                          cursor: "pointer",
                        }}
                      />
                    </label>
                  ))}
                </div>
                <div className="row" style={{ justifyContent: "flex-end" }}>
                  <button className="btn small primary" onClick={saveCustomChartProfile}>
                    Save Custom Chart Profile
                  </button>
                </div>
              </div>

              {/* Live 8-Candle SVG Chart Palette Preview */}
              <div
                style={{
                  borderRadius: "var(--radius-inner)",
                  border: "1px solid var(--border)",
                  overflow: "hidden",
                }}
              >
                <svg
                  width="100%"
                  viewBox="0 0 280 124"
                  role="img"
                  aria-label="Live 8-Candle Chart Palette Preview"
                  style={{ display: "block", width: "100%", height: "auto" }}
                >
                  <rect width="280" height="124" fill={customBg} />
                  {/* Horizontal & vertical grid lines */}
                  {[24, 48, 72, 96].map((gy) => (
                    <line
                      key={`gy-${gy}`}
                      x1="8"
                      y1={gy}
                      x2="244"
                      y2={gy}
                      stroke={customGrid}
                      strokeWidth="1"
                    />
                  ))}
                  {[52, 112, 172, 232].map((gx) => (
                    <line
                      key={`gx-${gx}`}
                      x1={gx}
                      y1="8"
                      x2={gx}
                      y2="112"
                      stroke={customGrid}
                      strokeWidth="1"
                    />
                  ))}
                  {/* Resistance, Key Intermediate Level, and Support dashed lines */}
                  <line
                    x1="8"
                    y1="20"
                    x2="244"
                    y2="20"
                    stroke={customRes}
                    strokeWidth="1.15"
                    strokeDasharray="4 3"
                  />
                  <text x="247" y="23" fill={customRes} fontSize="8" fontFamily="ui-monospace, monospace">
                    RES
                  </text>
                  <line
                    x1="8"
                    y1="57"
                    x2="244"
                    y2="57"
                    stroke={customKeyLvl}
                    strokeWidth="1.1"
                    strokeDasharray="3 3"
                  />
                  <text x="247" y="60" fill={customKeyLvl} fontSize="8" fontFamily="ui-monospace, monospace">
                    KEY
                  </text>
                  <line
                    x1="8"
                    y1="95"
                    x2="244"
                    y2="95"
                    stroke={customSup}
                    strokeWidth="1.15"
                    strokeDasharray="4 3"
                  />
                  <text x="247" y="98" fill={customSup} fontSize="8" fontFamily="ui-monospace, monospace">
                    SUP
                  </text>

                  {/* 8 Live Candlesticks */}
                  {PREVIEW_CANDLES.map((c, idx) => {
                    const cx = 24 + idx * 28;
                    const yFor = (v: number) => 108 - (v / 100) * 92;
                    const bull = c.c >= c.o;
                    const col = bull ? customBull : customBear;
                    const yH = yFor(c.h);
                    const yL = yFor(c.l);
                    const yO = yFor(c.o);
                    const yC = yFor(c.c);
                    const top = Math.min(yO, yC);
                    const bh = Math.max(2.5, Math.abs(yC - yO));
                    return (
                      <g key={idx}>
                        <line x1={cx} y1={yH} x2={cx} y2={yL} stroke={col} strokeWidth="1.4" />
                        <rect x={cx - 6.5} y={top} width="13" height={bh} rx="1.2" fill={col} />
                      </g>
                    );
                  })}
                </svg>
              </div>
            </div>
          </div>
        )}

        {showSecurity && (
          <div className="panel stack" style={{ background: "var(--surface-subtle)" }}>
            <div className="kpi-label">
              Local Security, Watchdog Health & RFC 8439 AEAD Encrypted WAL Backup
            </div>
            <div
              className="mono"
              style={{
                fontSize: 11,
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(185px, 1fr))",
                gap: 8,
              }}
            >
              <div>
                Secret Store:{" "}
                <strong>{humanizeEnum(secStatus?.secret_store_backend || "detecting")}</strong>
              </div>
              <div>
                Audit Chain:{" "}
                <strong className="text-pos">
                  {secStatus?.audit_chain_verified_entries ?? "—"} entries
                </strong>
              </div>
              <div>
                Loopback Auth:{" "}
                <strong>
                  {secStatus?.loopback_auth_enabled ? "SCOPED BEARER" : "LOCALHOST OPEN"}
                </strong>
              </div>
              <div>
                Cache Hit Rate:{" "}
                <strong>
                  {watchdog?.pipeline_cache_hit_rate_pct ?? 0}% (p95{" "}
                  {watchdog?.pipeline_p95_us ?? 0}µs)
                </strong>
              </div>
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
                    setOpsMsg(
                      "Saved Enterprise Bearer token in sessionStorage; re-handshaking WebSocket & tenant context.",
                    );
                  } else {
                    window.sessionStorage.removeItem("traddy_bearer_token");
                    setOpsMsg(
                      "Cleared sessionStorage Enterprise Bearer token; re-handshaking WebSocket & tenant context.",
                    );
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
            {opsMsg && (
              <div className="mono" style={{ fontSize: 11, color: "var(--ink)" }}>
                {opsMsg}
              </div>
            )}
          </div>
        )}

        {(section === "all" || section === "security" || section === "routing") && (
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
                    setStatusMsg(
                      "Reset local UI preferences (Dark Mode default restored; localStorage cleared).",
                    );
                  }}
                >
                  Reset UI Preferences
                </button>
                <button className="btn small" onClick={exportHindsight}>
                  Download Hindsight JSON
                </button>
              </div>
            </div>
            {exportInfo && (
              <div className="mono text-pos" style={{ fontSize: 11 }}>
                {exportInfo}
              </div>
            )}
          </div>
        )}

        {statusMsg && (
          <div className="panel mono text-pos" style={{ padding: 8, fontSize: 11.5 }}>
            {statusMsg}
          </div>
        )}
      </div>
    </div>
  );
};
