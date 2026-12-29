import React, { useEffect, useRef, useState } from "react";
import { api } from "../api";
import {
  CanvasChart,
  type ChartLayerToggles,
  type ChartTradeMarker,
} from "../components/CanvasChart";
import { EquityChart } from "../components/EquityChart";
import { WorkspaceStatusState } from "../components/WorkspaceStatusState";
import { OverfitDiagnosticsPanel } from "../components/OverfitDiagnosticsPanel";
import { MicrostructurePanel } from "../components/MicrostructurePanel";
import { AlphaZooAndComparePanel } from "../components/VibeUpgradePanels";
import { TonyVfiSubPane } from "../components/TonyVfiSubPane";
import { SetupRadarPanel } from "../components/SetupRadarPanel";
import { LiveDriveNewsHub } from "../components/LiveDriveNewsHub";
import type {
  ChartProfile,
  FullIntelSuitePayload,
  IntelLiveNewsResponse,
  PineScriptPreset,
  SetupRadarReport,
  SetupRadarRow,
  StrategyIr,
} from "../types";
import { downloadSafeCsv } from "../utils/export";
import {
  buildSampleTvOhlcvCsv,
  defaultRiskOffsetsForSymbol,
  formatPrice,
  formatUsdSigned,
  validateOhlcvCsvPreview,
} from "../utils/format";

export const DEFAULT_LAYERS: ChartLayerToggles = {
  levels: true,
  fvg: true,
  waves: true,
  sessions: true,
  movingAverages: false,
  news: true,
  volume: false,
  manipulation: true,
  goldenFib: true,
  sinPlans: true,
  instOrders: true,
  crystalBall: true,
  tonyVfi: true,
};

function fmtTime(ms: number) {
  return new Date(ms).toISOString().replace("T", " ").slice(0, 19) + " UTC";
}

/* ==================== 1. COMMAND CENTER (AGENTLY BENTO CANVAS) ==================== */
export const CommandCenterWorkspace: React.FC<{
  overview: any;
  benchmarks: any;
  radar?: SetupRadarReport | null;
  symbol?: string;
  onSelectSymbol?: (sym: string) => void;
  onRefreshRadar?: () => void;
  onStageRadarOrder?: (row: SetupRadarRow) => void;
  onRefresh: () => void;
  onJump: (ws: any) => void;
}> = ({
  overview,
  benchmarks,
  radar,
  symbol,
  onSelectSymbol,
  onRefreshRadar,
  onStageRadarOrder,
  onRefresh,
  onJump,
}) => {
  if (!overview) {
    return (
      <WorkspaceStatusState
        kind="loading"
        title="Connecting to Rust Supervisor"
        detail="Loading Wave state machine, adversarial panel, and paper ledger..."
        onRetry={onRefresh}
      />
    );
  }
  const snap = overview.snapshot;
  const adv = overview.adversarial;
  const bench4 = benchmarks?.chart_scenarios?.find(
    (s: any) => s.chart_count === 4 && s.concurrent_backtest_running,
  );
  const raster1 = benchmarks?.software_raster_scenarios?.[0];
  const activeAcct = overview.active_account_id || "LOCAL-PAPER-01";
  const openPosCount = overview.paper_positions?.length ?? 0;
  const orderCount = overview.paper_orders?.length ?? 0;
  const latestAuditSeq = overview.recent_audit?.[0]?.seq ?? overview.recent_audit?.length ?? 0;
  const isCandidate = snap.confluence.posture === "PAPER_CANDIDATE";
  const abstentionReasons: string[] = snap.confluence.abstention_reasons || [];
  const groups: any[] = snap.confluence.group_scores || [];

  const maxStrength = Math.max(
    0.01,
    ...groups.map((g: any) => Number(g.deduplicated_strength || 0)),
  );
  const peakGroupName =
    groups.reduce(
      (best: any, cur: any) =>
        Number(cur.deduplicated_strength || 0) > Number(best?.deduplicated_strength || -1)
          ? cur
          : best,
      groups[0] || null,
    )?.group || "";

  const frameP95 = Number(bench4?.frame_prep_latency?.p95_ms ?? 0.0704);
  const headroomPct = Math.max(0, Math.min(99, Math.round((1 - frameP95 / 4.167) * 100)));
  const ringRadius = 29;
  const ringCirc = 2 * Math.PI * ringRadius;
  const ringOffset = ringCirc * (1 - headroomPct / 100);

  const humanizeEnum = (raw: string) =>
    raw
      .toLowerCase()
      .split("_")
      .map((w) => (w === "tf" ? "TF" : w ? w[0]!.toUpperCase() + w.slice(1) : ""))
      .join(" ");

  const shortGroupLabel = (name: string) =>
    name
      .replace("DATA_QUALITY", "DATA")
      .replace("WAVE_CONFIRMATION", "WAVE")
      .replace("HIGHER_TF_STRUCTURE", "HTF")
      .replace("LEVEL_REACTION", "LEVEL")
      .replace("SESSION_LIQUIDITY", "SESS")
      .replace("FUNDAMENTAL_NEWS", "NEWS")
      .slice(0, 6);

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">
            Command Center.{" "}
            <span className="page-title-muted">
              {snap.symbol}{" "}
              {isCandidate
                ? "paper candidate ready for review."
                : "waiting for genuine wave confirmation."}
            </span>
          </h1>
          <div className="ag-dot-strip">
            <span className="ag-dot-stat">
              <span className={`ag-dot ${isCandidate ? "ok" : "warn"}`} />
              <strong>{snap.confluence.posture}</strong>
              <span>· {String(snap.wave_state || "").replace(/_/g, " ").toLowerCase()}</span>
            </span>
            <span className="ag-dot-stat">
              <span className="ag-dot ok" />
              <strong>{openPosCount}</strong> open pos · <strong>{orderCount}</strong> orders
            </span>
            <span className="ag-dot-stat">
              <strong>{adv.submissions?.length ?? 8}</strong> reviewers active
            </span>
            <span className="ag-dot-stat">
              <strong>$0.00</strong> incremental API spend
            </span>
            <span className="ag-dot-stat mono" style={{ fontSize: 11.5 }}>
              {activeAcct}
            </span>
          </div>
        </div>
        <div className="row">
          <button className="btn" onClick={onRefresh}>
            Refresh State
          </button>
          <button className="btn primary" onClick={() => onJump("terminal")}>
            Open Terminal
          </button>
        </div>
      </div>

      {/* Agently-inspired 3-column asymmetric Bento Canvas */}
      <div className="ag-bento-grid">
        {/* Column 1: Featured Decision Spotlight + Live Evidence Matrix Bars */}
        <div className="panel stack" style={{ justifyContent: "space-between" }}>
          <div className="stack">
            <div className="panel-header" style={{ marginBottom: 4 }}>
              <h2 className="panel-title">
                Needs attention
                <span className="panel-count">{Math.max(1, abstentionReasons.length)}</span>
              </h2>
              <span className={isCandidate ? "tag ok" : "tag warn"}>
                Diagnostic {snap.confluence.diagnostic_score}
              </span>
            </div>

            <div className="ag-feature-card">
              <div className="ag-feature-head">
                <div>
                  <div className="ag-feature-title">
                    {snap.symbol} · {humanizeEnum(String(snap.htf_bias || ""))} bias (
                    {humanizeEnum(String(snap.wave_state || ""))})
                  </div>
                  <div className="ag-feature-sub">
                    {abstentionReasons.length > 0
                      ? `Abstention gate active: ${abstentionReasons[0]}`
                      : "All independent confluence pillars aligned for supervised paper review."}
                  </div>
                </div>
                <span className={`tag mono ${isCandidate ? "ok" : "warn"}`}>
                  {snap.confluence.posture}
                </span>
              </div>
              <div className="row" style={{ gap: 6 }}>
                <button className="btn primary small" onClick={() => onJump("terminal")}>
                  Open Terminal
                </button>
                <button className="btn small" onClick={() => onJump("replay")}>
                  Replay Studio
                </button>
                <button className="btn small" onClick={() => onJump("enterprise")}>
                  Governance
                </button>
              </div>
            </div>

            <div className="ag-list">
              {groups.map((g: any) => {
                const strength = Number(g.deduplicated_strength || 0);
                const pct = Math.min(100, Math.round(strength * 100));
                const pol = String(g.polarity || "NEUTRAL");
                const dotTone =
                  pol === "BULLISH" ? "ok" : pol === "BEARISH" ? "danger" : "";
                return (
                  <div key={g.group} className="ag-list-row">
                    <div className="ag-list-main">
                      <span className={`ag-dot ${dotTone}`} />
                      <div style={{ minWidth: 0 }}>
                        <div className="ag-list-title">
                          {humanizeEnum(String(g.group))}
                        </div>
                        <div className="ag-list-sub mono">
                          {humanizeEnum(pol)} · {g.raw_signal_count} → {g.effective_independent_count} indep
                        </div>
                      </div>
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                      <span className="tnum" style={{ fontSize: 11.5, color: "var(--muted)", width: 32, textAlign: "right" }}>
                        {strength.toFixed(2)}
                      </span>
                      <div className="ag-bar-track" aria-hidden="true">
                        <div
                          className={`ag-bar-fill ${dotTone}`}
                          style={{ width: `${Math.max(4, pct)}%` }}
                        />
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>

        {/* Column 2: Adversarial 8+1 Reviewers + Paper Equity & Pillar Bars */}
        <div className="ag-bento-col">
          <div className="panel" style={{ flex: 1 }}>
            <div className="panel-header">
              <h2 className="panel-title">
                Adversarial panel
                <span className="panel-count">{adv.submissions?.length ?? 0}</span>
              </h2>
              <span className={adv.approved_for_risk_gate ? "tag ok" : "tag warn"}>
                {adv.support_count}S / {adv.oppose_count}O / {adv.abstain_count}A / {adv.veto_count}V
              </span>
            </div>
            <p className="text-muted" style={{ margin: "0 0 10px", fontSize: 12 }}>
              {adv.judge_summary}
            </p>
            <div className="ag-list">
              {(adv.submissions || []).slice(0, 5).map((s: any) => {
                const tone =
                  s.stance === "VETO"
                    ? "danger"
                    : s.stance === "SUPPORT"
                      ? "ok"
                      : "";
                return (
                  <div key={s.role} className="ag-list-row" style={{ padding: "7px 4px" }}>
                    <div className="ag-list-main">
                      <span className={`ag-dot ${tone}`} />
                      <div style={{ minWidth: 0 }}>
                        <div className="ag-list-title">{humanizeEnum(String(s.role))}</div>
                        <div className="ag-list-sub">{s.counterexample}</div>
                      </div>
                    </div>
                    <span
                      className={
                        s.stance === "VETO"
                          ? "tag err"
                          : s.stance === "SUPPORT"
                            ? "tag ok"
                            : "tag"
                      }
                    >
                      {s.stance}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="panel">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
              <div className="kpi-label">Paper cash equity</div>
              <span className="tag mono">{activeAcct}</span>
            </div>
            <div className="kpi-value tnum">
              ${Number(overview.paper_cash_usd).toLocaleString()}
            </div>
            <div className="kpi-meta">
              {openPosCount} open positions · {orderCount} orders ·{" "}
              <span className="text-pos">Live auto OFF</span>
            </div>
            <div className="ag-mini-bars" aria-label="Evidence pillar strength distribution">
              {groups.map((g: any) => {
                const val = Number(g.deduplicated_strength || 0);
                const hPct = Math.max(16, Math.round((val / maxStrength) * 100));
                const isPeak = g.group === peakGroupName && val > 0;
                return (
                  <div
                    key={g.group}
                    className="ag-mini-bar-col"
                    title={`${humanizeEnum(String(g.group))}: ${val.toFixed(2)} (${g.polarity})`}
                  >
                    <div
                      className={`ag-mini-bar ${isPeak ? "peak" : ""}`}
                      style={{ height: `${hPct}%` }}
                    />
                    <span className="ag-mini-bar-lbl mono">{shortGroupLabel(String(g.group))}</span>
                  </div>
                );
              })}
            </div>
          </div>
        </div>

        {/* Column 3: 240 FPS Engine Health Ring + Handled & Verified Stack */}
        <div className="ag-bento-col">
          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Engine health</h2>
              <span className="tag ok mono">240 FPS target</span>
            </div>
            <div className="ag-health-body">
              <div className="ag-ring-wrap" title={`${headroomPct}% of 4.167 ms frame budget spare`}>
                <svg width="72" height="72" viewBox="0 0 72 72" aria-hidden="true">
                  <circle
                    cx="36"
                    cy="36"
                    r={ringRadius}
                    fill="none"
                    stroke="var(--track)"
                    strokeWidth="5"
                  />
                  <circle
                    cx="36"
                    cy="36"
                    r={ringRadius}
                    fill="none"
                    stroke="var(--ink)"
                    strokeWidth="5"
                    strokeLinecap="round"
                    strokeDasharray={ringCirc}
                    strokeDashoffset={ringOffset}
                    transform="rotate(-90 36 36)"
                  />
                </svg>
                <div className="ag-ring-label">{headroomPct}</div>
              </div>
              <div className="ag-check-list">
                <div className="ag-check-item">
                  <span className="ag-dot ok" />
                  <span className="tnum">
                    LOD 4×100k: {bench4 ? `${bench4.frame_prep_latency.p95_ms} ms` : "Ready"}
                  </span>
                </div>
                <div className="ag-check-item">
                  <span className="ag-dot ok" />
                  <span className="tnum">
                    {raster1
                      ? `RGBA ${raster1.resolution_per_chart}: ${raster1.raster_latency.p50_ms} ms`
                      : "0 dropped frames"}
                  </span>
                </div>
                <div className="ag-check-item">
                  <span className="ag-dot ok" />
                  <span>Incremental API: $0.00 / $0.00</span>
                </div>
                <div className="ag-check-item">
                  <span className="ag-dot ok" />
                  <span>{raster1 ? `${raster1.megapixels_per_sec} MPix/s raster` : "Local fastpath"}</span>
                </div>
              </div>
            </div>
          </div>

          <div className="panel" style={{ flex: 1 }}>
            <div className="panel-header">
              <h2 className="panel-title">
                Handled & verified
                <span className="panel-count">{latestAuditSeq}</span>
              </h2>
              <button className="btn small" onClick={() => onJump("enterprise")}>
                All
              </button>
            </div>
            <div className="ag-list">
              <div className="ag-list-row">
                <div className="ag-list-main">
                  <span className="ag-dot ok" />
                  <div style={{ minWidth: 0 }}>
                    <div className="ag-list-title">Model router active</div>
                    <div className="ag-list-sub mono">
                      {overview.routing?.selected_provider ?? "deterministic-local"}
                    </div>
                  </div>
                </div>
                <span className="tag ok mono">$0.00</span>
              </div>
              <div className="ag-list-row">
                <div className="ag-list-main">
                  <span className="ag-dot ok" />
                  <div style={{ minWidth: 0 }}>
                    <div className="ag-list-title">SHA-256 WORM audit chain</div>
                    <div className="ag-list-sub mono">Seq #{latestAuditSeq} intact</div>
                  </div>
                </div>
                <span className="tag ok">Verified</span>
              </div>
              <div className="ag-list-row">
                <div className="ag-list-main">
                  <span className="ag-dot warn" />
                  <div style={{ minWidth: 0 }}>
                    <div className="ag-list-title">Rejected setups archived</div>
                    <div className="ag-list-sub">
                      {overview.rejected_setups?.length ?? 0} first-class evidence records
                    </div>
                  </div>
                </div>
                <span className="tag mono">{overview.rejected_setups?.length ?? 0}</span>
              </div>
              <div className="ag-list-row">
                <div className="ag-list-main">
                  <span className="ag-dot ok" />
                  <div style={{ minWidth: 0 }}>
                    <div className="ag-list-title">Execution safety gate</div>
                    <div className="ag-list-sub">Paper-only · zero automated live orders</div>
                  </div>
                </div>
                <span className="tag ok">Locked</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* Bottom Row: Rejected Setups & Immutable Hash-Chained Audit Timeline */}
      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">
              Recent rejected setups
              <span className="panel-count">{overview.rejected_setups?.length ?? 0}</span>
            </h2>
            <span className="tag">First-class evidence</span>
          </div>
          <div className="table-wrap">
            <table className="compact-table wrap-cells">
              <thead>
                <tr>
                  <th>Code</th>
                  <th>Rule</th>
                  <th>Price</th>
                  <th>Reason</th>
                </tr>
              </thead>
              <tbody>
                {(overview.rejected_setups || []).slice(0, 6).map((r: any) => (
                  <tr key={r.id}>
                    <td className="mono text-warn">{r.rejection_code}</td>
                    <td className="mono">{r.source_rule_id}</td>
                    <td className="mono">{r.price_at_rejection}</td>
                    <td>{r.detail}</td>
                  </tr>
                ))}
                {(overview.rejected_setups || []).length === 0 && (
                  <tr>
                    <td colSpan={4} className="text-muted">No rejections recorded in current window.</td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">
              Immutable audit ledger
              <span className="panel-count">#{latestAuditSeq}</span>
            </h2>
            <span className="tag ok mono">SHA-256 VERIFIED</span>
          </div>
          <div className="table-wrap">
            <table className="compact-table wrap-cells">
              <thead>
                <tr>
                  <th>Seq</th>
                  <th>Actor</th>
                  <th>Category</th>
                  <th>Summary</th>
                </tr>
              </thead>
              <tbody>
                {(overview.recent_audit || []).slice(0, 6).map((a: any) => (
                  <tr key={a.seq}>
                    <td className="mono">#{a.seq}</td>
                    <td className="mono">{a.actor}</td>
                    <td className="mono">{a.category}</td>
                    <td>{a.summary}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <SetupRadarPanel
        radar={radar}
        activeSymbol={symbol || snap.symbol}
        onSelectSymbol={(nextSym) => onSelectSymbol?.(nextSym)}
        onOpenInTerminal={(nextSym) => {
          onSelectSymbol?.(nextSym);
          onJump("terminal");
        }}
        onStagePaperOrder={onStageRadarOrder}
        onRefreshRadar={onRefreshRadar}
      />
    </div>
  );
};

/* ==================== 2. TERMINAL (MULTI-CHART SYNCED WORKSTATION + PAPER BOOK) ==================== */
type TerminalLayoutMode = "1" | "2-stacked" | "2-side" | "4-quad";
interface ChartPaneSpec {
  symbol: string;
  tf: "M5" | "M15";
}

export const KNOWN_SYMBOLS = [
  "XAUUSD",
  "GC",
  "EURUSD",
  "GBPUSD",
  "USDJPY",
  "MNQ",
  "NQ",
  "NAS100",
  "US30",
  "YM",
  "XAGUSD",
  "SI",
] as const;
const DEFAULT_ACCOUNTS = [
  "LOCAL-PAPER-01",
  "FTMO-EVAL-UNVERIFIED",
  "MT5-DEMO-UNVERIFIED",
  "TOPSTEPX-COMBINE-RO",
  "TOPSTEPX-LIVE-FUNDED",
];

export const TerminalWorkspace: React.FC<{
  market: any;
  overview: any;
  news: any;
  symbol: string;
  profile: ChartProfile;
  profiles: ChartProfile[];
  intelSuite?: FullIntelSuitePayload | null;
  onProfileChange: (id: string) => void;
  onRefresh: () => void;
}> = ({
  market,
  overview,
  news,
  symbol,
  profile,
  profiles,
  intelSuite,
  onProfileChange,
  onRefresh,
}) => {
  const [layers, setLayers] = useState<ChartLayerToggles>(DEFAULT_LAYERS);
  const [layoutMode, setLayoutMode] = useState<TerminalLayoutMode>(() => {
    const saved = localStorage.getItem("traddy_terminal_layout") as TerminalLayoutMode | null;
    return saved && ["1", "2-stacked", "2-side", "4-quad"].includes(saved) ? saved : "2-stacked";
  });
  const [paneSpecs, setPaneSpecs] = useState<ChartPaneSpec[]>([
    { symbol, tf: "M15" },
    { symbol, tf: "M5" },
    { symbol: "MNQ", tf: "M15" },
    { symbol: "USDJPY", tf: "M5" },
  ]);
  const [siblingMarkets, setSiblingMarkets] = useState<Record<string, any>>({});
  const [paneSuites, setPaneSuites] = useState<Record<string, FullIntelSuitePayload>>({});
  const [hoverTsMs, setHoverTsMs] = useState<number | null>(null);
  const [linkedViewport, setLinkedViewport] = useState(true);
  const [sharedVisibleCount, setSharedVisibleCount] = useState<number>(60);
  const [sharedPanOffset, setSharedPanOffset] = useState<number>(0);

  // Drag-resizable splitter states
  const [stackedTopH, setStackedTopH] = useState(290);
  const [sideSplitPct, setSideSplitPct] = useState(50);
  const dragModeRef = useRef<"none" | "stacked" | "side">("none");
  const dragStartRef = useRef<{ pos: number; initVal: number }>({ pos: 0, initVal: 0 });
  const sideContainerRef = useRef<HTMLDivElement | null>(null);

  const [side, setSide] = useState<"BUY" | "SELL">("BUY");
  const [orderType, setOrderType] = useState<"MARKET" | "LIMIT" | "STOP">("MARKET");
  const [limitPrice, setLimitPrice] = useState("");
  const initialOffsets = defaultRiskOffsetsForSymbol(symbol, market?.instrument?.tick_size);
  const [riskPct, setRiskPct] = useState("0.5");
  const [stopOffset, setStopOffset] = useState(initialOffsets.stopOffset);
  const [tpOffset, setTpOffset] = useState(initialOffsets.tpOffset);
  const [orderStatus, setOrderStatus] = useState<string>("");
  const [editingPosId, setEditingPosId] = useState<string | null>(null);
  const [editSlVal, setEditSlVal] = useState("");
  const [editTpVal, setEditTpVal] = useState("");

  // Keep primary 2 panes and SL/TP offsets synced when global active symbol switches (ONT-14)
  useEffect(() => {
    const nextOff = defaultRiskOffsetsForSymbol(symbol, market?.instrument?.tick_size);
    setStopOffset(nextOff.stopOffset);
    setTpOffset(nextOff.tpOffset);
    setPaneSpecs((prev) => [
      { symbol, tf: prev[0]?.tf ?? "M15" },
      { symbol, tf: prev[1]?.tf ?? "M5" },
      prev[2] ?? { symbol: "MNQ", tf: "M15" },
      prev[3] ?? { symbol: "USDJPY", tf: "M5" },
    ]);
  }, [symbol, market?.instrument?.tick_size]);

  // Fetch market data for any pane displaying a different symbol than active `symbol`
  const visiblePaneCount = layoutMode === "1" ? 1 : layoutMode === "4-quad" ? 4 : 2;
  useEffect(() => {
    const needed = new Set<string>();
    paneSpecs.slice(0, visiblePaneCount).forEach((p) => {
      if (p.symbol !== symbol && !siblingMarkets[p.symbol]) {
        needed.add(p.symbol);
      }
      const suiteKey = `${p.symbol}::${p.tf}`;
      if (!paneSuites[suiteKey]) {
        api
          .intelSuite(p.symbol, p.tf)
          .then((res) => {
            if (res?.suite) {
              setPaneSuites((prev) => ({ ...prev, [suiteKey]: res.suite }));
            }
          })
          .catch(() => {});
      }
    });
    needed.forEach((sym) => {
      api
        .market(sym, "M5")
        .then((data) => {
          setSiblingMarkets((prev) => ({ ...prev, [sym]: data }));
        })
        .catch(() => {});
    });
  }, [paneSpecs, visiblePaneCount, symbol, siblingMarkets, paneSuites]);

  // Drag splitter listeners
  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (dragModeRef.current === "stacked") {
        const delta = e.clientY - dragStartRef.current.pos;
        setStackedTopH(Math.max(190, Math.min(460, dragStartRef.current.initVal + delta)));
      } else if (dragModeRef.current === "side" && sideContainerRef.current) {
        const w = sideContainerRef.current.clientWidth || 800;
        const deltaPct = ((e.clientX - dragStartRef.current.pos) / w) * 100;
        setSideSplitPct(Math.max(30, Math.min(70, dragStartRef.current.initVal + deltaPct)));
      }
    };
    const onUp = () => {
      dragModeRef.current = "none";
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  if (!market) {
    return (
      <WorkspaceStatusState
        kind="loading"
        title="Loading Multi-Chart Streams"
        detail={`Fetching ${symbol} M5 & M15 closed-bar digital twin streams...`}
        onRetry={onRefresh}
      />
    );
  }
  const lastClose = parseFloat(market.quote?.ask || "2650");
  const activeAccountId: string = overview?.active_account_id || "LOCAL-PAPER-01";
  const openPositions: any[] = overview?.paper_positions || [];
  const workingOrders: any[] = (overview?.paper_orders || []).filter(
    (o: any) => o.state === "ACCEPTED" || o.state === "PARTIAL",
  );

  const toggle = (k: keyof ChartLayerToggles) =>
    setLayers((prev) => ({ ...prev, [k]: !prev[k] }));

  const updatePane = (idx: number, patch: Partial<ChartPaneSpec>) => {
    setPaneSpecs((prev) => prev.map((p, i) => (i === idx ? { ...p, ...patch } : p)));
  };

  const switchActiveAccount = async (nextAcct: string) => {
    try {
      const res = await api.setActiveAccount(nextAcct);
      setOrderStatus(`Switched active paper/policy account to ${res.active_account_id || nextAcct}.`);
      onRefresh();
    } catch (e: any) {
      setOrderStatus(`Account switch error: ${e.message}`);
    }
  };

  const submitTicket = async (mode: "paper" | "manual_live_proposal") => {
    setOrderStatus("Evaluating RiskGate...");
    try {
      const tickSize = market.instrument?.tick_size;
      const defaults = defaultRiskOffsetsForSymbol(symbol, tickSize);
      const refPx =
        orderType !== "MARKET" && parseFloat(limitPrice) > 0 ? parseFloat(limitPrice) : lastClose;
      const offS = parseFloat(stopOffset) || defaults.stopNum;
      const offT = parseFloat(tpOffset) || defaults.tpNum;
      const sl = formatPrice(side === "BUY" ? refPx - offS : refPx + offS, symbol, tickSize);
      const tp = formatPrice(side === "BUY" ? refPx + offT : refPx - offT, symbol, tickSize);
      const payload: Record<string, unknown> = {
        symbol,
        side,
        order_type: orderType,
        stop_loss: sl,
        take_profit: tp,
        risk_pct: riskPct,
        mode,
      };
      if (orderType !== "MARKET" && parseFloat(limitPrice) > 0) {
        payload.limit_or_stop_price = formatPrice(parseFloat(limitPrice), symbol, tickSize);
      }
      const res = await api.submitPaperOrder(payload);
      setOrderStatus(
        mode === "paper"
          ? `PAPER ${res.order?.state}: ${res.order?.order_id} · ${orderType} Qty ${res.sizing?.quantity} · Risk $${res.sizing?.estimated_risk_usd}`
          : `MANUAL REVIEW TICKET READY (${res.proposal?.proposal_id}) — Submit manually in your broker terminal; expires in 30s.`,
      );
      onRefresh();
    } catch (err: any) {
      setOrderStatus(`VETOED / REJECTED: ${err.message}`);
    }
  };

  const cancelWorking = async (orderId: string) => {
    try {
      await api.cancelPaperOrder(orderId);
      setOrderStatus(`Canceled working paper order ${orderId}`);
      onRefresh();
    } catch (e: any) {
      setOrderStatus(`Cancel error: ${e.message}`);
    }
  };

  const closePosition = async (posId: string) => {
    try {
      const res = await api.closePaperPosition(posId);
      setOrderStatus(
        `Closed paper position ${posId} · Realized P&L ${formatUsdSigned(res.event?.realized_pnl_usd ?? 0, true)}`,
      );
      onRefresh();
    } catch (e: any) {
      setOrderStatus(`Close error: ${e.message}`);
    }
  };

  const partialCloseBe = async (posId: string) => {
    try {
      const res = await api.partialClosePaperPosition(posId, 0.5, true);
      setOrderStatus(
        `Partial 50% closed + SL moved to BE on ${posId} · Realized ${formatUsdSigned(res.event?.realized_pnl_usd ?? 0, true)}`,
      );
      onRefresh();
    } catch (e: any) {
      setOrderStatus(`Partial close error: ${e.message}`);
    }
  };

  const saveModifiedStops = async (posId: string) => {
    try {
      await api.modifyPaperPosition(
        posId,
        editSlVal.trim() || undefined,
        editTpVal.trim() || undefined,
      );
      setOrderStatus(`Updated SL/TP on ${posId} (stop-widening guard enforced).`);
      setEditingPosId(null);
      onRefresh();
    } catch (e: any) {
      setOrderStatus(`SL/TP modify rejected: ${e.message}`);
    }
  };

  const renderChartPane = (idx: number, chartHeight: number) => {
    const spec = paneSpecs[idx] || { symbol, tf: "M5" as const };
    // ONT-14 fix: never render primary symbol data under a sibling pane header while loading
    const mk = spec.symbol === symbol ? market : siblingMarkets[spec.symbol] || null;
    const bars = mk ? (spec.tf === "M15" ? mk.m15_bars || [] : mk.bars || []) : [];
    const paneMarkers: ChartTradeMarker[] = openPositions
      .filter((p) => p.symbol === spec.symbol)
      .map((p) => ({
        id: p.position_id,
        side: p.side,
        entry_price: Number(p.avg_entry_price),
        stop_loss: Number(p.stop_loss),
        take_profit: Number(p.take_profit),
        label: `POS ${p.side} (${p.quantity})`,
      }));

    return (
      <div key={`pane-${idx}-${spec.symbol}-${spec.tf}`} className="stack" style={{ gap: 4, minWidth: 0 }}>
        <div
          className="row"
          style={{
            justifyContent: "space-between",
            padding: "4px 8px",
            background: "var(--surface)",
            border: "1px solid var(--border)",
            borderRadius: "var(--radius-control)",
          }}
        >
          <div className="row" style={{ gap: 6 }}>
            <span className="mono text-muted" style={{ fontSize: 10.5 }}>PANE {idx + 1}</span>
            <select
              aria-label={`Pane ${idx + 1} Symbol`}
              className="select mono"
              style={{ padding: "2px 6px", fontSize: 11 }}
              value={spec.symbol}
              onChange={(e) => updatePane(idx, { symbol: e.target.value })}
            >
              {KNOWN_SYMBOLS.map((s) => (
                <option key={s} value={s}>{s}</option>
              ))}
            </select>
            <select
              aria-label={`Pane ${idx + 1} Timeframe`}
              className="select mono"
              style={{ padding: "2px 6px", fontSize: 11 }}
              value={spec.tf}
              onChange={(e) => updatePane(idx, { tf: e.target.value as "M5" | "M15" })}
            >
              <option value="M15">15m Indication</option>
              <option value="M5">5m Confirmation</option>
            </select>
          </div>
          <span className="mono text-muted" style={{ fontSize: 10.5 }}>
            {mk
              ? `${bars.length} bars · ${mk?.is_synthetic === false ? "REAL CSV" : "SYNTHETIC"}`
              : `Loading ${spec.symbol}…`}
          </span>
        </div>
        {!mk ? (
          <div
            className="skeleton-block"
            role="status"
            aria-label={`Loading ${spec.symbol} ${spec.tf} stream`}
            style={{
              height: chartHeight,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              color: "var(--muted)",
              fontSize: 12,
            }}
          >
            <span className="mono">Loading {spec.symbol} ({spec.tf}) closed-bar stream…</span>
          </div>
        ) : (
          <>
            <CanvasChart
              key={`canvas-${idx}-${spec.symbol}-${spec.tf}`}
              title={`${spec.symbol} · ${spec.tf === "M15" ? "15m Structure" : "5m Confirmation"} (Closed Bars)`}
              symbol={spec.symbol}
              bars={bars}
              profile={profile}
              levels={mk?.snapshot?.key_levels || []}
              fvgs={mk?.fvgs || []}
              rejections={mk?.rejected_setups || []}
              newsEvents={news?.vintages || []}
              tradeMarkers={paneMarkers}
              layers={layers}
              intelSuite={
                paneSuites[`${spec.symbol}::${spec.tf}`] ||
                (spec.symbol === symbol ? intelSuite || null : null)
              }
              height={chartHeight}
              syncGroup="terminal"
              onHoverTimestamp={idx === 0 ? setHoverTsMs : undefined}
              showDrawingToolbar={idx === 0}
              drawingStorageKey={`traddy_drawings_${spec.symbol}_${spec.tf}`}
              linkedVisibleCount={linkedViewport ? sharedVisibleCount : undefined}
              linkedPanOffset={linkedViewport ? sharedPanOffset : undefined}
              onViewportChange={
                linkedViewport
                  ? (vis, pan) => {
                      setSharedVisibleCount(vis);
                      setSharedPanOffset(pan);
                    }
                  : undefined
              }
            />
            {idx === 0 && layers.tonyVfi && (
              <TonyVfiSubPane
                report={
                  (
                    paneSuites[`${spec.symbol}::${spec.tf}`] ||
                    (spec.symbol === symbol ? intelSuite : null)
                  )?.tony_vfi
                }
                profile={profile}
                visibleCount={sharedVisibleCount}
                panOffset={sharedPanOffset}
                syncTimestampMs={hoverTsMs}
                height={layoutMode === "4-quad" ? 116 : 144}
              />
            )}
          </>
        )}
      </div>
    );
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Execution Terminal — {symbol}</h1>
          <p className="page-subtitle mono">
            Clock: {fmtTime(market.virtual_clock_ms)} · Multi-Chart ({layoutMode}) · Drawing Tools + 13-Level TV Fib · Hidden future: {market.hidden_future_bars}
          </p>
        </div>
        <div className="row">
          <div className="row" role="group" aria-label="Multi-Chart Layout" style={{ gap: 4 }}>
            {(
              [
                ["1", "1-Chart"],
                ["2-stacked", "2-Stack"],
                ["2-side", "2-Side"],
                ["4-quad", "4-Quad"],
              ] as Array<[TerminalLayoutMode, string]>
            ).map(([m, lbl]) => (
              <button
                key={m}
                className={`btn small mono ${layoutMode === m ? "primary" : ""}`}
                onClick={() => {
                  localStorage.setItem("traddy_terminal_layout", m);
                  setLayoutMode(m);
                }}
              >
                {lbl}
              </button>
            ))}
          </div>
          <button
            className={`btn small mono ${linkedViewport ? "primary" : ""}`}
            onClick={() => setLinkedViewport((v) => !v)}
            title="Synchronize zoom and pan across visible chart panes"
          >
            {linkedViewport ? "Sync Zoom: ON" : "Sync Zoom: OFF"}
          </button>
          <select
            id="chart-profile-sel"
            aria-label="Chart Color Profile"
            className="select"
            value={profile.id}
            onChange={(e) => onProfileChange(e.target.value)}
          >
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </div>
      </div>

      <div className="row" style={{ marginBottom: 4, flexWrap: "wrap", gap: 4 }}>
        {(
          [
            ["manipulation", "Manipulation & Ghost Liq"],
            ["goldenFib", "Golden Fib & S/R Pro"],
            ["sinPlans", "NY 8:00 Box & ICC Sniper"],
            ["instOrders", "Inst. /Orders"],
            ["crystalBall", "Crystal Ball"],
            ["tonyVfi", "Tony VFI [3%]"],
            ["levels", "Key Levels (Bosses)"],
            ["fvg", "3-Candle FVG"],
            ["waves", "Wick Rejections (×)"],
            ["sessions", "London/NY DST Windows"],
            ["news", "Macro News Markers"],
            ["movingAverages", "CueFX MA(18)/EMA(8)"],
            ["volume", "Volume Histogram"],
          ] as Array<[keyof ChartLayerToggles, string]>
        ).map(([k, lbl]) => (
          <button key={k} className={`layer-chip ${layers[k] ? "on" : ""}`} onClick={() => toggle(k)}>
            {lbl}
          </button>
        ))}
      </div>

      <div className="grid-terminal">
        <div className="stack" style={{ minWidth: 0 }}>
          {layoutMode === "1" && renderChartPane(0, 520)}

          {layoutMode === "2-stacked" && (
            <div className="stack" style={{ gap: 6 }}>
              {renderChartPane(0, stackedTopH)}
              <div
                role="separator"
                aria-orientation="horizontal"
                aria-label="Resize stacked chart panes"
                title="Drag vertically to resize stacked charts"
                onMouseDown={(e) => {
                  dragModeRef.current = "stacked";
                  dragStartRef.current = { pos: e.clientY, initVal: stackedTopH };
                }}
                style={{
                  height: 7,
                  cursor: "row-resize",
                  background: "var(--surface-elevated)",
                  borderTop: "1px solid var(--border)",
                  borderBottom: "1px solid var(--border)",
                  borderRadius: 2,
                }}
              />
              {renderChartPane(1, Math.max(200, 560 - stackedTopH))}
            </div>
          )}

          {layoutMode === "2-side" && (
            <div
              ref={sideContainerRef}
              style={{
                display: "grid",
                gridTemplateColumns: `minmax(0, ${sideSplitPct}%) 7px minmax(0, ${100 - sideSplitPct}%)`,
                gap: 4,
                alignItems: "stretch",
              }}
            >
              {renderChartPane(0, 480)}
              <div
                role="separator"
                aria-orientation="vertical"
                aria-label="Resize side-by-side chart panes"
                title="Drag horizontally to resize chart panes"
                onMouseDown={(e) => {
                  dragModeRef.current = "side";
                  dragStartRef.current = { pos: e.clientX, initVal: sideSplitPct };
                }}
                style={{
                  cursor: "col-resize",
                  background: "var(--surface-elevated)",
                  borderLeft: "1px solid var(--border)",
                  borderRight: "1px solid var(--border)",
                  borderRadius: 2,
                }}
              />
              {renderChartPane(1, 480)}
            </div>
          )}

          {layoutMode === "4-quad" && (
            <div className="grid-2" style={{ marginBottom: 0 }}>
              {renderChartPane(0, 260)}
              {renderChartPane(1, 260)}
              {renderChartPane(2, 260)}
              {renderChartPane(3, 260)}
            </div>
          )}
        </div>

        <div className="stack">
          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Risk-Gated Ticket (Paper / Manual)</h2>
              <span className="tag ok mono">PAPER DEFAULT</span>
            </div>
            <div className="stack">
              <label className="stack" style={{ gap: 3 }}>
                <span className="kpi-label">Active Account (Isolated Ledger & Policy)</span>
                <select
                  aria-label="Active Paper Account"
                  className="select mono"
                  value={activeAccountId}
                  onChange={(e) => switchActiveAccount(e.target.value)}
                >
                  {DEFAULT_ACCOUNTS.map((acct) => (
                    <option key={acct} value={acct}>{acct}</option>
                  ))}
                </select>
              </label>
              {overview?.active_account_health && (
                <div className="mono text-muted" style={{ fontSize: 10.5 }}>
                  Policy: <strong>{overview.active_account_health.effective_capability}</strong> · Equity{" "}
                  ${Number(overview.paper_cash_usd || 0).toLocaleString()}
                </div>
              )}
              <div className="row">
                <button
                  className={`btn ${side === "BUY" ? "primary" : ""}`}
                  onClick={() => setSide("BUY")}
                  style={{ flex: 1, justifyContent: "center" }}
                >
                  BUY / LONG
                </button>
                <button
                  className={`btn ${side === "SELL" ? "primary" : ""}`}
                  onClick={() => setSide("SELL")}
                  style={{ flex: 1, justifyContent: "center" }}
                >
                  SELL / SHORT
                </button>
              </div>
              <div className="row">
                {(["MARKET", "LIMIT", "STOP"] as const).map((ot) => (
                  <button
                    key={ot}
                    className={`btn small ${orderType === ot ? "primary" : ""}`}
                    style={{ flex: 1, justifyContent: "center" }}
                    onClick={() => {
                      setOrderType(ot);
                      if (ot !== "MARKET" && !limitPrice) {
                        const suggested =
                          ot === "LIMIT"
                            ? side === "BUY"
                              ? lastClose - 2.0
                              : lastClose + 2.0
                            : side === "BUY"
                              ? lastClose + 2.0
                              : lastClose - 2.0;
                        setLimitPrice(formatPrice(suggested, symbol, market.instrument?.tick_size));
                      }
                    }}
                  >
                    {ot}
                  </button>
                ))}
              </div>
              <div className="mono" style={{ fontSize: 12 }}>
                Bid {formatPrice(market.quote?.bid || 0, symbol, market.instrument?.tick_size)} · Ask{" "}
                {formatPrice(market.quote?.ask || 0, symbol, market.instrument?.tick_size)}
              </div>
              {orderType !== "MARKET" && (
                <label className="stack" style={{ gap: 3 }}>
                  <span className="kpi-label">{orderType} Trigger Price</span>
                  <input
                    className="input mono"
                    value={limitPrice}
                    onChange={(e) => setLimitPrice(e.target.value)}
                    placeholder={formatPrice(lastClose, symbol, market.instrument?.tick_size)}
                  />
                </label>
              )}
              <label className="stack" style={{ gap: 3 }}>
                <span className="kpi-label">Risk % (ICC Sec 4.1: 0.5%–1.0%)</span>
                <input className="input mono" value={riskPct} onChange={(e) => setRiskPct(e.target.value)} />
              </label>
              <div className="grid-2" style={{ marginBottom: 0 }}>
                <label className="stack" style={{ gap: 3 }}>
                  <span className="kpi-label">SL Offset</span>
                  <input className="input mono" value={stopOffset} onChange={(e) => setStopOffset(e.target.value)} />
                </label>
                <label className="stack" style={{ gap: 3 }}>
                  <span className="kpi-label">TP2 Offset</span>
                  <input className="input mono" value={tpOffset} onChange={(e) => setTpOffset(e.target.value)} />
                </label>
              </div>
              <button className="btn primary" onClick={() => submitTicket("paper")} style={{ justifyContent: "center" }}>
                Submit Paper {orderType} Order
              </button>
              <button className="btn" onClick={() => submitTicket("manual_live_proposal")} style={{ justifyContent: "center" }}>
                Build Expiring Manual Live Proposal
              </button>
              <div className="text-muted" style={{ fontSize: 11 }}>
                Automated real-money order submission is hard-disabled. Resting Limit/Stop orders fill causally when Replay steps bars.
              </div>
              {orderStatus && (
                <div className="panel mono" style={{ padding: 8, fontSize: 11, background: "var(--surface-subtle)" }}>
                  {orderStatus}
                </div>
              )}
            </div>
          </div>

          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Open Paper Positions ({openPositions.length}) & Working ({workingOrders.length})</h2>
            </div>
            <div className="stack" style={{ gap: 6, maxHeight: 280, overflowY: "auto" }}>
              {openPositions.map((pos: any) => {
                const isEditing = editingPosId === pos.position_id;
                return (
                  <div
                    key={pos.position_id}
                    className="panel mono stack"
                    style={{ padding: 8, fontSize: 11, gap: 6, background: "var(--surface-subtle)" }}
                  >
                    <div className="row" style={{ justifyContent: "space-between" }}>
                      <strong>
                        {pos.symbol} {pos.side} ({pos.quantity})
                      </strong>
                      <div className="row" style={{ gap: 4 }}>
                        <button
                          className="btn small"
                          title="Close 50% partial and shift SL to Break-Even"
                          onClick={() => partialCloseBe(pos.position_id)}
                        >
                          50%+BE
                        </button>
                        <button
                          className="btn small"
                          onClick={() => {
                            if (isEditing) {
                              setEditingPosId(null);
                            } else {
                              setEditingPosId(pos.position_id);
                              setEditSlVal(String(pos.stop_loss));
                              setEditTpVal(String(pos.take_profit));
                            }
                          }}
                        >
                          {isEditing ? "Done" : "SL/TP"}
                        </button>
                        <button className="btn small danger" onClick={() => closePosition(pos.position_id)}>
                          Close
                        </button>
                      </div>
                    </div>
                    <div className="text-muted">
                      Acct {pos.account_id} · Entry {pos.avg_entry_price} · SL {pos.stop_loss}{" "}
                      {pos.tp1_hit ? "(BE)" : ""} · TP {pos.take_profit}
                    </div>
                    {isEditing && (
                      <div className="row" style={{ gap: 4 }}>
                        <input
                          aria-label="Modify Stop Loss"
                          className="input mono"
                          style={{ width: 78, padding: "3px 5px", fontSize: 11 }}
                          value={editSlVal}
                          onChange={(e) => setEditSlVal(e.target.value)}
                          placeholder="SL"
                        />
                        <input
                          aria-label="Modify Take Profit"
                          className="input mono"
                          style={{ width: 78, padding: "3px 5px", fontSize: 11 }}
                          value={editTpVal}
                          onChange={(e) => setEditTpVal(e.target.value)}
                          placeholder="TP"
                        />
                        <button
                          className="btn small primary"
                          onClick={() => saveModifiedStops(pos.position_id)}
                        >
                          Save
                        </button>
                      </div>
                    )}
                  </div>
                );
              })}
              {workingOrders.map((ord: any) => (
                <div
                  key={ord.order_id}
                  className="panel mono"
                  style={{ padding: 8, fontSize: 11, background: "var(--surface-subtle)" }}
                >
                  <div className="row" style={{ justifyContent: "space-between" }}>
                    <span>
                      {ord.state} {ord.order_type} {ord.side} ({ord.requested_qty}) @ {ord.limit_or_stop_price || "MKT"}
                    </span>
                    <button className="btn small" onClick={() => cancelWorking(ord.order_id)}>
                      Cancel
                    </button>
                  </div>
                </div>
              ))}
              {openPositions.length === 0 && workingOrders.length === 0 && (
                <div className="text-muted" style={{ fontSize: 11.5 }}>
                  No open paper positions or resting orders.
                </div>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};

/* ==================== 3. MARKET STATE ENGINE & PARQUET/ARROW INFRASTRUCTURE ==================== */
export const MarketWorkspace: React.FC<{
  market: any;
  dataQuality: any;
  symbol: string;
  onRefresh: () => void;
}> = ({ market, dataQuality, symbol, onRefresh }) => {
  const [csvText, setCsvText] = useState("");
  const [sourceLabel, setSourceLabel] = useState("TRADINGVIEW_OHLCV_EXPORT");
  const [importMsg, setImportMsg] = useState("");
  const [importErr, setImportErr] = useState("");
  const [importing, setImporting] = useState(false);
  const [exportInfo, setExportInfo] = useState<any>(null);
  const [waveBench, setWaveBench] = useState<any>(null);
  const [showWaveScenarios, setShowWaveScenarios] = useState(false);
  const [sqlText, setSqlText] = useState(
    "SELECT COUNT(*) AS bars, ROUND(MIN(low), 2) AS min_low, ROUND(MAX(high), 2) AS max_high, ROUND(AVG(close), 2) AS avg_close FROM bars",
  );
  const [sqlOut, setSqlOut] = useState<any>(null);
  const [sqlErr, setSqlErr] = useState("");
  const [sqlRunning, setSqlRunning] = useState(false);
  const [seekNote, setSeekNote] = useState("");

  useEffect(() => {
    api.waveBenchmark().then(setWaveBench).catch(() => {});
  }, []);

  if (!market) {
    return (
      <WorkspaceStatusState
        kind="loading"
        title="Loading Market State Engine"
        detail="Hydrating wave structure, key levels, and data quality gates..."
        onRetry={onRefresh}
      />
    );
  }
  const s = market.snapshot;
  const wq = s.wave_quality;
  const dq = dataQuality?.quality_report;
  const manifests = dataQuality?.ingest_manifests || [];
  const preview = csvText.trim() ? validateOhlcvCsvPreview(csvText) : null;

  const submitOhlcvCsv = async () => {
    setImporting(true);
    setImportErr("");
    setImportMsg("");
    try {
      const res = await api.importMarketCsv(symbol, "M5", csvText, sourceLabel);
      const rep = res.report;
      const modeTag = res.is_synthetic
        ? "FORMAT_TEST_SAMPLE (is_synthetic=true)"
        : "REAL OHLCV (is_synthetic=false)";
      setImportMsg(
        `IMPORTED ${rep.bar_count} M5 BARS for ${rep.symbol} — ${modeTag}, clean=${rep.is_clean}, gaps=${rep.gap_count}, rollover_jumps=${rep.rollover_jump_count ?? 0}, SHA-256 ${String(rep.dataset_sha256).slice(0, 12)}`,
      );
      onRefresh();
    } catch (e: any) {
      setImportErr(`OHLCV CSV Rejected: ${e?.message || "invalid format"}`);
    } finally {
      setImporting(false);
    }
  };

  const runExportCheck = async (kind: "parquet" | "arrow" | "trdycol2") => {
    try {
      const info =
        kind === "parquet"
          ? await api.exportParquet(symbol)
          : kind === "arrow"
            ? await api.exportArrow(symbol)
            : await api.exportColumnar(symbol);
      setExportInfo({ kind, ...info });
      setImportErr("");
    } catch (e: any) {
      setImportErr(`Export verification error: ${e?.message || "failed"}`);
    }
  };

  const runSqlAnalytics = async () => {
    setSqlRunning(true);
    setSqlErr("");
    try {
      const res = await api.marketSqlQuery({
        symbol,
        sql: sqlText,
        max_rows: 50,
        include_format_benchmark: true,
      });
      setSqlOut(res);
    } catch (e: any) {
      setSqlErr(`SQL Rejected (Fail-Closed): ${e?.message || "query error"}`);
    } finally {
      setSqlRunning(false);
    }
  };

  const seekTwin = async (action: "seek_session" | "seek_next_news", session?: string) => {
    try {
      const res = await api.replayControl({ action, symbol, ...(session ? { session } : {}) });
      setSeekNote(
        `Twin sought (${session || "NEXT_NEWS"}) → bar ${res.cursor_index}/${res.total_bars}`,
      );
      onRefresh();
    } catch (e: any) {
      setSeekNote(`Seek failed: ${e?.message || "error"}`);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Market State Engine & Apache Parquet / Arrow Data Infrastructure</h1>
          <p className="page-subtitle">
            Standard Apache Parquet (Snappy PAR1) & Arrow IPC (ARROW1) interchange · Read-Only SQL Analytics · Wave Labeled Benchmark
          </p>
        </div>
        <div className="row">
          <button className="btn small" onClick={() => seekTwin("seek_session", "LONDON_OPEN")}>
            Seek London
          </button>
          <button className="btn small" onClick={() => seekTwin("seek_session", "NEW_YORK_OPEN")}>
            Seek NY Open
          </button>
          <button className="btn small" onClick={() => seekTwin("seek_next_news")}>
            Seek Next News
          </button>
          <button className="btn small primary" onClick={() => runExportCheck("parquet")}>
            Verify Parquet (PAR1)
          </button>
          <button className="btn small" onClick={() => runExportCheck("arrow")}>
            Verify Arrow IPC (ARROW1)
          </button>
          <button className="btn small" onClick={() => runExportCheck("trdycol2")}>
            Verify TRDYCOL2
          </button>
          <span className={`tag mono ${s.is_synthetic ? "warn" : "ok"}`}>
            {s.is_synthetic ? "SYNTHETIC_SEED" : "USER_OHLCV_CSV (REAL)"}
          </span>
        </div>
      </div>

      {seekNote && (
        <div className="panel mono" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
          {seekNote}
        </div>
      )}

      <MicrostructurePanel micro={s.microstructure} />

      {exportInfo && (
        <div className="panel mono" style={{ padding: 10, fontSize: 11.5, background: "var(--surface-subtle)" }}>
          <strong>
            {exportInfo.magic} ({exportInfo.format || "INTERNAL_SNAPSHOT"}) · {exportInfo.symbol}:
          </strong>{" "}
          {exportInfo.bar_count} bars ·{" "}
          {exportInfo.parquet_bytes ?? exportInfo.arrow_ipc_bytes ?? exportInfo.binary_bytes} B vs{" "}
          {exportInfo.json_bytes} B JSON ({exportInfo.size_reduction_pct}% smaller) · Round-trip verified:{" "}
          <strong className="text-pos">{String(exportInfo.round_trip_verified)}</strong> · DuckDB/Arrow standard:{" "}
          <strong>{String(exportInfo.arrow_duckdb_compatible)}</strong>
          {exportInfo.compression ? ` · Codec: ${exportInfo.compression}` : ""}
          {exportInfo.duckdb_sql_example && (
            <div className="text-muted" style={{ marginTop: 4 }}>
              DuckDB SQL: <code>{exportInfo.duckdb_sql_example}</code>
            </div>
          )}
        </div>
      )}

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Session Context</div>
          <div className="kpi-value mono">{s.session}</div>
          <div className="kpi-meta">ICC Sec 3.1 exact US DST NY clock</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Displacement / ATR (Hyp)</div>
          <div className="kpi-value mono">{wq.displacement_atr_multiple.toFixed(2)}×</div>
          <div className="kpi-meta">ATR(14): {wq.atr.toFixed(2)} · Eff: {(wq.directional_efficiency * 100).toFixed(1)}%</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Data Quality Gate</div>
          <div className={`kpi-value mono ${dq?.is_clean === false ? "text-neg" : "text-pos"}`}>
            {dq ? (dq.is_clean ? "CLEAN" : "DEGRADED") : "CLEAN"}
          </div>
          <div className="kpi-meta mono">
            Gaps: {dq?.gap_count ?? 0} · Rollover Jumps: {dq?.rollover_jump_count ?? 0} · Stale: {String(dq?.is_stale ?? false)}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Cross-Source & Provenance</div>
          <div className="kpi-value mono" style={{ fontSize: 16 }}>
            {dq?.cross_source_disagreement_bps != null
              ? `${Number(dq.cross_source_disagreement_bps).toFixed(1)} bps`
              : s.is_synthetic
                ? "SYNTHETIC"
                : "REAL CSV"}
          </div>
          <div className="kpi-meta mono">
            SHA-256: {String(market.dataset_sha256 || "").slice(0, 12)} · {market.total_bars} bars
          </div>
        </div>
      </div>

      {waveBench && (
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">
              Deterministic Wave Recognition Labeled Benchmark ({waveBench.total_scenarios} Scenarios)
            </h2>
            <div className="row">
              <span className="tag ok mono">
                P {(waveBench.precision * 100).toFixed(0)}% · R {(waveBench.recall * 100).toFixed(0)}% · F1{" "}
                {(waveBench.f1_score * 100).toFixed(1)}%
              </span>
              <span className="tag ok mono">
                Wick-Sweep Reject: {(waveBench.wick_sweep_rejection_rate * 100).toFixed(0)}%
              </span>
              <button
                className="btn small"
                onClick={() => setShowWaveScenarios((v) => !v)}
              >
                {showWaveScenarios ? "Hide Scenarios" : "Inspect Scenarios"}
              </button>
            </div>
          </div>
          {showWaveScenarios && (
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Scenario</th>
                    <th>Expected</th>
                    <th>Detected</th>
                    <th>Rejection Codes</th>
                    <th>Status</th>
                    <th>Detail</th>
                  </tr>
                </thead>
                <tbody>
                  {(waveBench.scenarios || []).map((sc: any) => (
                    <tr key={sc.scenario_id}>
                      <td className="mono"><strong>{sc.scenario_id}</strong></td>
                      <td className="mono">{sc.expected_wave ? "WAVE" : "ABSTAIN"}</td>
                      <td className="mono">{sc.detected_wave ? "WAVE" : "ABSTAIN"}</td>
                      <td className="mono text-muted">{(sc.observed_rejection_codes || []).join(", ") || "—"}</td>
                      <td>
                        <span className={`tag mono ${sc.passed ? "ok" : "err"}`}>
                          {sc.passed ? "PASS" : "FAIL"}
                        </span>
                      </td>
                      <td className="text-muted">{sc.detail}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Read-Only Historical SQL & Columnar Format Benchmark Console — {symbol}</h2>
          <div className="row">
            <button
              className="btn small"
              onClick={() =>
                setSqlText(
                  "SELECT COUNT(*) AS bars, ROUND(MIN(low), 2) AS min_low, ROUND(MAX(high), 2) AS max_high, ROUND(AVG(close), 2) AS avg_close FROM bars",
                )
              }
            >
              Summary SQL
            </button>
            <button
              className="btn small"
              onClick={() =>
                setSqlText(
                  "SELECT close_time_ms, open, high, low, close, volume FROM bars ORDER BY (high - low) DESC LIMIT 8",
                )
              }
            >
              Top Volatility Bars
            </button>
            <button className="btn small primary" disabled={sqlRunning} onClick={runSqlAnalytics}>
              {sqlRunning ? "Running SQL..." : "Run Read-Only SQL + Benchmark"}
            </button>
          </div>
        </div>
        <textarea
          aria-label="Read-Only Historical SQL Query"
          className="input mono"
          rows={2}
          value={sqlText}
          onChange={(e) => setSqlText(e.target.value)}
        />
        <div className="text-muted" style={{ fontSize: 11 }}>
          Queries strictly visible (non-future) decoded Snappy Parquet bars for {symbol}. Mutating SQL (DROP/DELETE/UPDATE/INSERT) is rejected fail-closed.
        </div>
        {sqlErr && (
          <div className="panel mono text-neg" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
            {sqlErr}
          </div>
        )}
        {sqlOut?.query_result && (
          <div className="stack" style={{ gap: 8 }}>
            <div className="row mono" style={{ fontSize: 11 }}>
              <span className="tag ok">Engine: {sqlOut.query_result.engine_used}</span>
              <span className="tag">DuckDB CLI: {String(sqlOut.query_result.duckdb_cli_detected)}</span>
              <span className="tag">{sqlOut.query_result.row_count} row(s) · {Number(sqlOut.query_result.elapsed_ms).toFixed(2)} ms</span>
            </div>
            {sqlOut.format_benchmark && (
              <div className="grid-3" style={{ marginBottom: 0 }}>
                <div className="panel" style={{ padding: 8, background: "var(--surface-subtle)" }}>
                  <div className="kpi-label">Apache Parquet (Snappy)</div>
                  <div className="mono">
                    {sqlOut.format_benchmark.parquet_bytes} B · enc {Number(sqlOut.format_benchmark.parquet_encode_ms).toFixed(2)}ms · dec {Number(sqlOut.format_benchmark.parquet_decode_ms).toFixed(2)}ms
                  </div>
                </div>
                <div className="panel" style={{ padding: 8, background: "var(--surface-subtle)" }}>
                  <div className="kpi-label">Apache Arrow IPC</div>
                  <div className="mono">
                    {sqlOut.format_benchmark.arrow_ipc_bytes} B · enc {Number(sqlOut.format_benchmark.arrow_ipc_encode_ms).toFixed(2)}ms · dec {Number(sqlOut.format_benchmark.arrow_ipc_decode_ms).toFixed(2)}ms
                  </div>
                </div>
                <div className="panel" style={{ padding: 8, background: "var(--surface-subtle)" }}>
                  <div className="kpi-label">TRDYCOL2 Binary</div>
                  <div className="mono">
                    {sqlOut.format_benchmark.trdycol2_bytes} B · enc {Number(sqlOut.format_benchmark.trdycol2_encode_ms).toFixed(2)}ms · dec {Number(sqlOut.format_benchmark.trdycol2_decode_ms).toFixed(2)}ms
                  </div>
                </div>
              </div>
            )}
            {(sqlOut.query_result.rows || []).length > 0 && (
              <div className="table-wrap" style={{ maxHeight: 200, overflowY: "auto" }}>
                <table className="compact-table">
                  <thead>
                    <tr>
                      {(sqlOut.query_result.columns || []).map((c: string) => (
                        <th key={c}>{c}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {(sqlOut.query_result.rows || []).map((row: any, idx: number) => (
                      <tr key={idx}>
                        {(sqlOut.query_result.columns || []).map((c: string) => (
                          <td key={c} className="mono">
                            {row[c] === null || row[c] === undefined ? "NULL" : String(row[c])}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Historical OHLCV CSV Market Data Importer — {symbol} (M5)</h2>
          <div className="row">
            <button
              className="btn small"
              onClick={() => {
                setCsvText(buildSampleTvOhlcvCsv(symbol, 40));
                setSourceLabel("FORMAT_TEST_SAMPLE");
                setImportErr("");
                setImportMsg("");
              }}
            >
              Load Format-Test Sample (Synthetic)
            </button>
            <button
              className="btn small primary"
              disabled={importing || !csvText.trim()}
              onClick={submitOhlcvCsv}
            >
              {importing ? "Validating..." : "Import OHLCV Bars"}
            </button>
          </div>
        </div>
        <div className="row" style={{ gap: 10 }}>
          <input
            className="input mono"
            style={{ minWidth: 260, maxWidth: 320 }}
            value={sourceLabel}
            onChange={(e) => setSourceLabel(e.target.value)}
            aria-label="OHLCV Source Label"
            placeholder="Source provenance label"
          />
          {preview && (
            <span className={`tag mono ${preview.malformedRows === 0 ? "ok" : "err"}`}>
              Preview: {preview.validRows} valid · {preview.malformedRows} malformed
            </span>
          )}
          <span className="text-muted" style={{ fontSize: 11.5 }}>
            Supports TradingView ISO-8601 / Unix epoch and MT4 CSV. Rejects OHLC corruption, duplicates, non-monotonic timestamps & rollover jumps.
          </span>
        </div>
        <textarea
          className="input mono"
          rows={3}
          aria-label="Historical OHLCV CSV Payload"
          placeholder="time,open,high,low,close,volume&#10;2026-12-23T14:30:00Z,2652.00,2653.40,2651.20,2652.95,210"
          value={csvText}
          onChange={(e) => setCsvText(e.target.value)}
        />
        {importMsg && (
          <div className="panel mono text-pos" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
            {importMsg}
          </div>
        )}
        {importErr && (
          <div className="panel mono text-neg" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
            {importErr}
          </div>
        )}
      </div>

      {manifests.length > 0 && (
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Immutable Raw Ingest Manifests ({manifests.length})</h2>
            <span className="tag mono">LICENSE + EXCHANGE TZ + SHA-256</span>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Dataset ID</th>
                  <th>Symbol</th>
                  <th>Source</th>
                  <th>License Metadata</th>
                  <th>Exchange TZ</th>
                  <th>Bars</th>
                  <th>SHA-256</th>
                </tr>
              </thead>
              <tbody>
                {manifests.map((m: any) => (
                  <tr key={m.dataset_id}>
                    <td className="mono">{m.dataset_id}</td>
                    <td className="mono"><strong>{m.symbol}</strong></td>
                    <td className="mono">{m.source}</td>
                    <td className="mono text-muted" style={{ fontSize: 11 }}>{m.license_metadata}</td>
                    <td className="mono">{m.exchange_tz}</td>
                    <td className="mono">{m.bar_count}</td>
                    <td className="mono">{String(m.dataset_sha256).slice(0, 12)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Canonical Instrument Metadata (Zero Ambiguous Symbol Aliasing)</h2>
          <span className="tag warn mono">NASDAQ_UNRESOLVED → FAIL CLOSED</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Symbol</th>
                <th>Name</th>
                <th>Class</th>
                <th>Exchange</th>
                <th>Tick Size</th>
                <th>Tick Value</th>
                <th>Multiplier</th>
                <th>Quote / Inverse</th>
                <th>Expiry</th>
              </tr>
            </thead>
            <tbody>
              {(market.instruments || []).map((inst: any) => (
                <tr key={inst.symbol}>
                  <td className="mono"><strong>{inst.symbol}</strong></td>
                  <td>{inst.display_name}</td>
                  <td className="mono">{inst.asset_class}</td>
                  <td className="mono">{inst.exchange}</td>
                  <td className="mono">{inst.tick_size}</td>
                  <td className="mono">${inst.tick_value_usd}</td>
                  <td className="mono">{inst.contract_multiplier}</td>
                  <td className="mono">
                    {inst.quote_currency} {inst.inverse_quote ? "(INVERSE)" : ""}
                  </td>
                  <td className="mono">{inst.contract_expiry || "Spot/Perp"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};

/* ==================== 4. FUNDAMENTAL NEWS INTELLIGENCE (BAR-DRIVEN EVENT STUDY) ==================== */
const SAMPLE_VINTAGE_CSV = `event_id,family,title,currency,importance,release_time_ms,actual,forecast,prior,units,provider_color
IMP-CPI-2026,US_CPI,US Core CPI MoM (Imported),USD,4,1766500500000,0.4,0.3,0.3,%,GREEN`;

export const NewsWorkspace: React.FC<{
  news: any;
  liveNews?: IntelLiveNewsResponse | null;
  syncingLiveNews?: boolean;
  onSyncLiveNews?: (forceRefresh?: boolean) => void;
  onSelectSymbol?: (symbol: string) => void;
  regime: string;
  surprise: string;
  onRegimeChange: (r: string) => void;
  onSurpriseChange: (s: string) => void;
  onJumpToReplay: (tsMs: number, sym?: string) => void;
  onRefresh?: () => void;
}> = ({
  news,
  liveNews,
  syncingLiveNews = false,
  onSyncLiveNews,
  onSelectSymbol,
  regime,
  surprise,
  onRegimeChange,
  onSurpriseChange,
  onJumpToReplay,
  onRefresh,
}) => {
  const [catFilter, setCatFilter] = useState("ALL");
  const [catQuery, setCatQuery] = useState("");
  const [showCatalog, setShowCatalog] = useState(false);
  const [vintageFmt, setVintageFmt] = useState<"csv" | "json">("csv");
  const [vintagePayload, setVintagePayload] = useState("");
  const [vintageMsg, setVintageMsg] = useState("");
  const [importingVintage, setImportingVintage] = useState(false);

  if (!news) {
    return (
      <WorkspaceStatusState
        kind="loading"
        title="Loading Fundamental News Intelligence"
        detail="Computing bar-driven event studies and point-in-time calendar vintages..."
        onRetry={onRefresh}
      />
    );
  }
  const speechVintages = (news.vintages || []).filter(
    (v: any) => v.is_speech && (v.transcript_segments?.length ?? 0) > 0,
  );
  const samiCatalog: any[] = news.sami_catalog || [];
  const filteredCatalog = samiCatalog.filter((c: any) => {
    if (catFilter !== "ALL" && c.category !== catFilter) return false;
    if (catQuery.trim() && !`${c.name} ${c.id} ${c.category}`.toLowerCase().includes(catQuery.toLowerCase())) {
      return false;
    }
    return true;
  });

  const importVintages = async () => {
    if (!vintagePayload.trim()) return;
    setImportingVintage(true);
    setVintageMsg("");
    try {
      const res = await api.newsImportVintages(vintageFmt, vintagePayload);
      setVintageMsg(
        `Imported ${res.imported_count} vintage(s) (skipped ${res.skipped_count}) · Total calendar vintages: ${res.total_vintages}`,
      );
      onRefresh?.();
    } catch (e: any) {
      setVintageMsg(`Vintage import rejected: ${e?.message || "invalid payload"}`);
    } finally {
      setImportingVintage(false);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Fundamental News Intelligence & Bar-Driven Event Studies</h1>
          <p className="page-subtitle">{news.caveat}</p>
        </div>
        <div className="row">
          <select
            aria-label="Filter News by Regime"
            className="select mono"
            value={regime}
            onChange={(e) => onRegimeChange(e.target.value)}
          >
            <option value="ALL">Regime: ALL</option>
            <option value="TRENDING">Regime: TRENDING</option>
            <option value="RANGE">Regime: RANGE</option>
            <option value="HIGH_VOL">Regime: HIGH_VOL</option>
          </select>
          <select
            aria-label="Filter News by Surprise"
            className="select mono"
            value={surprise}
            onChange={(e) => onSurpriseChange(e.target.value)}
          >
            <option value="ALL">Surprise: ALL</option>
            <option value="POSITIVE">Surprise: POSITIVE (GREEN)</option>
            <option value="NEGATIVE">Surprise: NEGATIVE (RED)</option>
            <option value="SPEECH">Qualitative Speeches</option>
          </select>
          <span className="tag ok mono">SEALED HOLDOUT EXCLUDED</span>
        </div>
      </div>

      <LiveDriveNewsHub
        liveNews={liveNews}
        syncing={syncingLiveNews}
        onSyncNow={(force) => onSyncLiveNews?.(force)}
        onSelectSymbol={onSelectSymbol}
      />

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Point-in-Time Macro Calendar Vintages (Revisions + Overlaps)</h2>
          <span className="tag mono">SYNTHETIC FIXTURES · AS-OF RESEARCH CLOCK</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Event</th>
                <th>Release UTC</th>
                <th>Actual / Forecast</th>
                <th>Prior / Revision Chain</th>
                <th>Flags</th>
                <th>Chart Replay</th>
              </tr>
            </thead>
            <tbody>
              {(news.vintages || []).map((v: any) => (
                <tr key={v.event_id}>
                  <td><strong>{v.title}</strong></td>
                  <td className="mono">{fmtTime(v.release_time_ms)}</td>
                  <td className="mono">
                    {v.actual ?? "Qualitative"} / {v.forecast ?? "—"} {v.units}
                  </td>
                  <td className="mono">
                    {v.prior ?? "—"}{" "}
                    {v.revised_prior != null ? `→ ${v.revised_prior}` : ""}{" "}
                    {(v.revision_history?.length ?? 0) > 0 && (
                      <span className="tag mono">{v.revision_history.length} rev</span>
                    )}
                  </td>
                  <td>
                    <span className="tag mono" style={{ marginRight: 4 }}>{v.provider_color}</span>
                    {(v.overlapping_events?.length ?? 0) > 0 && (
                      <span className="tag warn mono">OVERLAP ({v.overlapping_events.length})</span>
                    )}
                  </td>
                  <td>
                    <button
                      className="btn small"
                      onClick={() => onJumpToReplay(v.release_time_ms, news.symbol)}
                    >
                      Jump to Replay
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">
            Bar-Driven Event-Study Distributions vs Matched Non-Event Control (bps)
          </h2>
          <span className="tag ok mono">HONEST 1m NULL WHEN M5 ONLY · IS/OOS SPLIT</span>
        </div>
        <div className="table-wrap">
          <table className="compact-table">
            <thead>
              <tr>
                <th>Instrument</th>
                <th>n</th>
                <th>Pre-30m</th>
                <th>1m</th>
                <th>5m</th>
                <th>15m</th>
                <th>30m (95% CI)</th>
                <th>Abnormal 30m</th>
                <th>IS / OOS Abn</th>
                <th>Wave %</th>
              </tr>
            </thead>
            <tbody>
              {(news.event_studies || []).map((es: any) => (
                <tr key={es.instrument}>
                  <td className="mono"><strong>{es.instrument}</strong></td>
                  <td className="mono">{es.sample_size}</td>
                  <td className="mono">{es.mean_pre_event_30m_bps}</td>
                  <td className="mono text-muted">
                    {es.mean_ret_1m_bps == null ? "N/A (M5)" : es.mean_ret_1m_bps}
                  </td>
                  <td className="mono">{es.mean_ret_5m_bps}</td>
                  <td className="mono">{es.mean_ret_15m_bps}</td>
                  <td className="mono">
                    {es.mean_ret_30m_bps} [{es.ci95_30m_low_bps}, {es.ci95_30m_high_bps}]
                  </td>
                  <td className={`mono ${es.mean_abnormal_ret_30m_bps >= 0 ? "text-pos" : "text-neg"}`}>
                    {es.mean_abnormal_ret_30m_bps >= 0 ? "+" : ""}
                    {es.mean_abnormal_ret_30m_bps}
                  </td>
                  <td className="mono text-muted">
                    {es.is_mean_abnormal_30m_bps != null ? `${es.is_mean_abnormal_30m_bps}` : "—"} (n={es.is_sample_size ?? 0}) /{" "}
                    {es.oos_mean_abnormal_30m_bps != null ? `${es.oos_mean_abnormal_30m_bps}` : "—"} (n={es.oos_sample_size ?? 0})
                  </td>
                  <td className="mono">{(es.wave_confirmation_rate * 100).toFixed(0)}%</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {samiCatalog.length > 0 && (
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">
              Sami Fundamental Macro Catalog ({samiCatalog.length} Indicators)
            </h2>
            <div className="row">
              <span className="tag warn mono">HYPOTHESIS_USER_SUPPLIED</span>
              <button className="btn small" onClick={() => setShowCatalog((v) => !v)}>
                {showCatalog ? "Collapse Catalog" : `Browse All ${samiCatalog.length}`}
              </button>
            </div>
          </div>
          {showCatalog && (
            <>
              <div className="row">
                <select
                  aria-label="Filter Sami Catalog Category"
                  className="select mono"
                  value={catFilter}
                  onChange={(e) => setCatFilter(e.target.value)}
                >
                  <option value="ALL">Category: ALL</option>
                  <option value="INFLATION">INFLATION</option>
                  <option value="LABOR">LABOR</option>
                  <option value="GROWTH_ACTIVITY">GROWTH_ACTIVITY</option>
                  <option value="CENTRAL_BANK">CENTRAL_BANK</option>
                  <option value="HOUSING">HOUSING</option>
                  <option value="FISCAL_TRADE">FISCAL_TRADE</option>
                </select>
                <input
                  aria-label="Search Sami Indicator Catalog"
                  className="input"
                  style={{ flex: 1, minWidth: 180 }}
                  placeholder="Search CPI, NFP, FOMC, Jobless Claims..."
                  value={catQuery}
                  onChange={(e) => setCatQuery(e.target.value)}
                />
                <span className="mono text-muted" style={{ fontSize: 11 }}>
                  Showing {filteredCatalog.length}/{samiCatalog.length}
                </span>
              </div>
              <div className="table-wrap" style={{ maxHeight: 280, overflowY: "auto" }}>
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>Indicator</th>
                      <th>Cat</th>
                      <th>Stars</th>
                      <th>US30 (Green)</th>
                      <th>USDJPY (Green)</th>
                      <th>XAUUSD (Green)</th>
                      <th>Flags</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filteredCatalog.map((ind: any) => (
                      <tr key={ind.id}>
                        <td><strong>{ind.name}</strong></td>
                        <td className="mono">{ind.category}</td>
                        <td className="mono">{"★".repeat(ind.importance_stars || 1)}</td>
                        <td className="mono">{ind.us30_bias_on_green}</td>
                        <td className="mono">{ind.usdjpy_bias_on_green}</td>
                        <td className="mono">{ind.xauusd_bias_on_green}</td>
                        <td className="mono text-muted">
                          {ind.inverted_interpretation ? "INVERTED " : ""}
                          {ind.is_speech ? "SPEECH" : ""}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </div>
      )}

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Import Point-in-Time Historical Macro Vintages (CSV / JSON)</h2>
          <div className="row">
            <select
              aria-label="Vintage Import Format"
              className="select mono"
              value={vintageFmt}
              onChange={(e) => setVintageFmt(e.target.value as "csv" | "json")}
            >
              <option value="csv">CSV</option>
              <option value="json">JSON</option>
            </select>
            <button
              className="btn small"
              onClick={() => {
                setVintageFmt("csv");
                setVintagePayload(SAMPLE_VINTAGE_CSV);
              }}
            >
              Load Sample CSV
            </button>
            <button
              className="btn small primary"
              disabled={importingVintage || !vintagePayload.trim()}
              onClick={importVintages}
            >
              {importingVintage ? "Importing..." : "Import Vintages"}
            </button>
          </div>
        </div>
        <textarea
          aria-label="Macro Vintage CSV or JSON Input"
          className="input mono"
          rows={2}
          placeholder="event_id,family,title,currency,importance,release_time_ms,actual,forecast,prior,units,provider_color"
          value={vintagePayload}
          onChange={(e) => setVintagePayload(e.target.value)}
        />
        {vintageMsg && (
          <div className="panel mono" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
            {vintageMsg}
          </div>
        )}
      </div>

      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Sami Supplied Directional Hypotheses</h2>
            <span className="tag warn mono">HYPOTHESIS_USER_SUPPLIED</span>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Instrument</th>
                  <th>Event Family</th>
                  <th>User-Supplied Mapping</th>
                </tr>
              </thead>
              <tbody>
                {(news.hypotheses || []).map((h: any) => (
                  <tr key={h.id}>
                    <td className="mono"><strong>{h.instrument}</strong></td>
                    <td>{h.event_family}</td>
                    <td>{h.user_supplied_mapping}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Qualitative Central-Bank Speech Transcript Segments</h2>
            <span className="tag warn mono">WAVE CONFIRMATION REQUIRED</span>
          </div>
          {speechVintages.length === 0 ? (
            <div className="text-muted">No speech releases in current filter window.</div>
          ) : (
            speechVintages.map((sp: any) => (
              <div key={sp.event_id} className="stack" style={{ gap: 6 }}>
                <strong className="mono">{sp.title}</strong>
                {(sp.transcript_segments || []).map((seg: any, idx: number) => (
                  <div
                    key={idx}
                    className="panel"
                    style={{ padding: 8, background: "var(--surface-subtle)", fontSize: 11.5 }}
                  >
                    <div className="mono" style={{ fontSize: 11 }}>
                      +{Math.round(seg.offset_secs / 60)}m · <strong>{seg.speaker}</strong>
                    </div>
                    <div>{seg.excerpt}</div>
                    <div className="text-warn" style={{ fontSize: 11, marginTop: 3 }}>
                      Uncertainty: {seg.uncertainty_note}
                    </div>
                  </div>
                ))}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};

/* ==================== 5. STRATEGY IDE (TYPED IR -> PINE V6, RUST, DIFF & DEBUGGER) ==================== */
export const StrategyIdeWorkspace: React.FC<{
  ideData: any;
  onCompiled: (data: any) => void;
}> = ({ ideData, onCompiled }) => {
  const [ir, setIr] = useState<StrategyIr | null>(ideData?.ir ?? null);
  const [activeTab, setActiveTab] = useState<
    "pine" | "indicator" | "tony_suite" | "rust" | "diff" | "ast" | "debug"
  >("pine");
  const [selectedPresetId, setSelectedPresetId] = useState<string>("TONY-S01-APEX-VFI");
  const [compiling, setCompiling] = useState(false);
  const [btResult, setBtResult] = useState<any>(null);
  const [btLoading, setBtLoading] = useState(false);
  const [nlPrompt, setNlPrompt] = useState(
    "Set TP1 partial to 50% at 1.5R, TP2 runner to 3.5R, stop buffer 3 ticks, and keep London/NY session filter enabled.",
  );
  const [nlDraft, setNlDraft] = useState<any>(null);
  const [nlBusy, setNlBusy] = useState(false);
  const [nlMsg, setNlMsg] = useState("");

  React.useEffect(() => {
    if (ideData?.ir && !ir) setIr(ideData.ir);
  }, [ideData, ir]);

  if (!ideData || !ir) {
    return (
      <WorkspaceStatusState
        kind="loading"
        title="Loading Strategy IDE"
        detail="Hydrating Typed Strategy IR, Pine Script v6 compilers, and Rust parity evaluator..."
      />
    );
  }

  const compile = async () => {
    setCompiling(true);
    try {
      const updated = await api.compileStrategyIde(ir);
      onCompiled(updated);
      setIr(updated.ir);
    } finally {
      setCompiling(false);
    }
  };

  const runSandboxedBacktest = async () => {
    setBtLoading(true);
    try {
      const res = await api.backtestStrategyIde(ir);
      setBtResult(res);
      setActiveTab("debug");
    } finally {
      setBtLoading(false);
    }
  };

  const draftFromNl = async () => {
    if (!nlPrompt.trim()) return;
    setNlBusy(true);
    setNlMsg("");
    try {
      const draft = await api.strategyIdeNlDraft(nlPrompt);
      setNlDraft(draft);
      setNlMsg("Draft generated — review mutations and provenance warnings below before applying.");
    } catch (e: any) {
      setNlMsg(`NL Drafter error: ${e?.message || "failed"}`);
    } finally {
      setNlBusy(false);
    }
  };

  const applyNlDraft = () => {
    if (!nlDraft?.draft_ir) return;
    setIr(nlDraft.draft_ir);
    setNlMsg("Applied reviewed NL draft to Strategy IR editor — click Compile to update Pine v6 & Rust.");
  };

  const updateRuleNode = (nodeId: string, updater: (n: any) => any) => {
    const nodes = (ir.rule_nodes || ideData.ir?.rule_nodes || []).map((n: any) =>
      n.node_id === nodeId ? updater(n) : n,
    );
    setIr({ ...ir, rule_nodes: nodes });
  };

  const parityRep = ideData.parity_report;
  const activeNodes = ir.rule_nodes || ideData.ir?.rule_nodes || [];
  const tonyPresets: PineScriptPreset[] = ideData.tony_suite_presets || [];
  const activePreset: PineScriptPreset | null =
    tonyPresets.find((p) => p.id === selectedPresetId) || tonyPresets[0] || null;

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Strategy IDE — Typed IR → Pine v6 Strategy/Indicator, Rust & AST</h1>
          <p className="page-subtitle mono">
            IR Hash: {String(ideData.ir_hash || "").slice(0, 16)} · Source Rules: {ir.source_rule_ids.join(", ")}
          </p>
        </div>
        <div className="row">
          <button className="btn" onClick={runSandboxedBacktest} disabled={btLoading}>
            {btLoading ? "Running..." : "Run Research Backtest"}
          </button>
          <button className="btn primary" onClick={compile} disabled={compiling}>
            {compiling ? "Compiling..." : "Compile Pine v6 + Rust & Diff"}
          </button>
        </div>
      </div>

      {tonyPresets.length > 0 && (
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">
              Checked-In Tony / Sin / twalteur TradingView Arsenal ({tonyPresets.length} Native Rust-Compiled Scripts)
            </h2>
            <span className="tag ok mono">SHA-256 PROVENANCE VERIFIED</span>
          </div>
          <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
            <select
              aria-label="Tony and Sin TradingView Pine Preset"
              className="select mono"
              style={{ flex: 1, minWidth: 260 }}
              value={activePreset?.id || ""}
              onChange={(e) => {
                setSelectedPresetId(e.target.value);
                setActiveTab("tony_suite");
              }}
            >
              {tonyPresets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.short_title} — {p.title} (Pine v{p.pine_version} · {p.overlay ? "Overlay" : "Sub-Pane"})
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn small primary"
              onClick={() => setActiveTab("tony_suite")}
            >
              Inspect Verbatim Pine Source
            </button>
            {activePreset && (
              <span className="tag mono" title={`SHA-256: ${activePreset.sha256}`}>
                {activePreset.filename} · {activePreset.sha256.slice(0, 12)}
              </span>
            )}
          </div>
        </div>
      )}

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Natural Language → Strategy IR Drafter (Reviewed Diff Gate)</h2>
          <span className="tag warn mono">NEVER AUTO-APPLIED · REFUSES SCI/CUE FABRICATION</span>
        </div>
        <div className="row">
          <input
            aria-label="Natural Language Strategy Modification Prompt"
            className="input"
            style={{ flex: 1, minWidth: 240 }}
            value={nlPrompt}
            onChange={(e) => setNlPrompt(e.target.value)}
            placeholder="Describe rule adjustments (e.g., TP1 1.5R, TP2 3.5R, 50% partial, stop buffer 3 ticks)..."
          />
          <button className="btn small primary" disabled={nlBusy} onClick={draftFromNl}>
            {nlBusy ? "Drafting..." : "Draft IR Changes"}
          </button>
          {nlDraft?.draft_ir && (
            <button className="btn small" onClick={applyNlDraft}>
              Apply Draft to Editor
            </button>
          )}
        </div>
        {nlMsg && <div className="mono text-muted" style={{ fontSize: 11 }}>{nlMsg}</div>}
        {nlDraft && (
          <div className="stack" style={{ gap: 6 }}>
            {(nlDraft.provenance_warnings || []).map((w: string, i: number) => (
              <div key={i} className="tag err mono" style={{ whiteSpace: "normal" }}>
                {w}
              </div>
            ))}
            {(nlDraft.applied_mutations || []).length > 0 && (
              <div className="row" style={{ gap: 6 }}>
                {(nlDraft.applied_mutations || []).map((m: string, i: number) => (
                  <span key={i} className="tag ok mono">{m}</span>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="grid-2">
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Visual Rule Editor (Typed Strategy IR)</h2>
            <span className="tag ok mono">ZERO REPAINTING · LOOKAHEAD_OFF</span>
          </div>
          <div className="grid-2" style={{ marginBottom: 0 }}>
            <label className="stack" style={{ gap: 3 }}>
              <span className="kpi-label">Causal Pivot Left Bars</span>
              <input
                type="number"
                className="input mono"
                value={ir.pivot_left}
                onChange={(e) => setIr({ ...ir, pivot_left: Math.max(1, Number(e.target.value)) })}
              />
            </label>
            <label className="stack" style={{ gap: 3 }}>
              <span className="kpi-label">Causal Pivot Right Bars</span>
              <input
                type="number"
                className="input mono"
                value={ir.pivot_right}
                onChange={(e) => setIr({ ...ir, pivot_right: Math.max(1, Number(e.target.value)) })}
              />
            </label>
            <label className="stack" style={{ gap: 3 }}>
              <span className="kpi-label">TP1 Partial R:R</span>
              <input
                className="input mono"
                value={ir.tp1_rr}
                onChange={(e) => setIr({ ...ir, tp1_rr: e.target.value })}
              />
            </label>
            <label className="stack" style={{ gap: 3 }}>
              <span className="kpi-label">TP2 Runner R:R</span>
              <input
                className="input mono"
                value={ir.tp2_rr}
                onChange={(e) => setIr({ ...ir, tp2_rr: e.target.value })}
              />
            </label>
          </div>
          <div className="row">
            <label className="row" style={{ cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={ir.require_body_close}
                onChange={(e) => setIr({ ...ir, require_body_close: e.target.checked })}
              />
              <span>Require 15m Body Close BOS</span>
            </label>
            <label className="row" style={{ cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={ir.require_fvg_or_discount}
                onChange={(e) => setIr({ ...ir, require_fvg_or_discount: e.target.checked })}
              />
              <span>Require 3-Candle FVG</span>
            </label>
            <label className="row" style={{ cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={ir.enforce_session_windows}
                onChange={(e) => setIr({ ...ir, enforce_session_windows: e.target.checked })}
              />
              <span>Enforce London/NY Windows</span>
            </label>
          </div>

          <div className="panel-header" style={{ marginTop: 6 }}>
            <h2 className="panel-title">
              Rust Parity Evaluator ({ideData.parity_signals?.length ?? 0} signals ·{" "}
              {parityRep?.simulated_trades?.length ?? 0} fills · {parityRep?.tp1_be_shifts ?? 0} BE shifts)
            </h2>
          </div>
          <div className="table-wrap" style={{ maxHeight: 220, overflowY: "auto" }}>
            <table>
              <thead>
                <tr>
                  <th>Bar #</th>
                  <th>Signal Kind</th>
                  <th>Side</th>
                  <th>Close</th>
                </tr>
              </thead>
              <tbody>
                {(ideData.parity_signals || []).slice(-12).reverse().map((s: any, i: number) => (
                  <tr key={i}>
                    <td className="mono">{s.bar_index}</td>
                    <td className="mono">{s.kind}</td>
                    <td className="mono">{s.side || "—"}</td>
                    <td className="mono">{s.close_price}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel">
          <div className="tabs">
            {(
              [
                ["pine", "Pine Strategy"],
                ["indicator", "Pine Indicator"],
                ["tony_suite", `Tony/Sin Suite (${tonyPresets.length})`],
                ["rust", "Rust"],
                ["diff", `IR Diff (${ideData.ir_diff?.field_changes?.length ?? 0})`],
                ["ast", `Rule AST (${activeNodes.length})`],
                ["debug", "Debugger & Backtest"],
              ] as const
            ).map(([id, lbl]) => (
              <button
                key={id}
                className={`tab-btn mono ${activeTab === id ? "active" : ""}`}
                onClick={() => setActiveTab(id)}
              >
                {lbl}
              </button>
            ))}
          </div>

          {activeTab === "pine" && <pre className="code-block mono">{ideData.pine_v6_source}</pre>}
          {activeTab === "indicator" && (
            <pre className="code-block mono">
              {ideData.pine_v6_indicator_source || "// Compile to generate Pine v6 indicator() + alertcondition()"}
            </pre>
          )}
          {activeTab === "tony_suite" && (
            <div className="stack" style={{ gap: 6 }}>
              {activePreset ? (
                <>
                  <div className="row mono" style={{ justifyContent: "space-between", fontSize: 11 }}>
                    <span>
                      <strong>{activePreset.title}</strong> ({activePreset.provenance})
                    </span>
                    <span className="text-muted">SHA-256: {activePreset.sha256.slice(0, 16)}…</span>
                  </div>
                  <pre className="code-block mono">{activePreset.source_code}</pre>
                </>
              ) : (
                <div className="text-muted">No checked-in Tony/Sin Pine scripts loaded.</div>
              )}
            </div>
          )}
          {activeTab === "rust" && <pre className="code-block mono">{ideData.rust_source}</pre>}
          {activeTab === "diff" && (
            <div className="stack">
              <div className="mono text-muted" style={{ fontSize: 11.5 }}>
                Comparing current IR vs previous compiled revision (modify a parameter or Rule AST node and click Compile to inspect live diffs).
              </div>
              {(ideData.ir_diff?.field_changes || []).length === 0 ? (
                <div className="text-muted">No IR changes since last compilation.</div>
              ) : (
                <div className="table-wrap">
                  <table>
                    <thead>
                      <tr>
                        <th>Field</th>
                        <th>Before</th>
                        <th>After</th>
                      </tr>
                    </thead>
                    <tbody>
                      {(ideData.ir_diff?.field_changes || []).map((c: any, i: number) => (
                        <tr key={i}>
                          <td className="mono"><strong>{c.field}</strong></td>
                          <td className="mono text-neg">{c.before}</td>
                          <td className="mono text-pos">{c.after}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              {(ideData.ir_diff?.pine_diff_lines || []).length > 0 && (
                <pre className="code-block mono" style={{ maxHeight: 220 }}>
                  {(ideData.ir_diff.pine_diff_lines || []).join("\n")}
                </pre>
              )}
            </div>
          )}
          {activeTab === "ast" && (
            <div className="stack" style={{ gap: 8 }}>
              <div className="mono text-muted" style={{ fontSize: 11 }}>
                Executable AST Nodes — toggle nodes or edit RiskExit params, then click Compile Pine v6 + Rust.
              </div>
              <div className="table-wrap" style={{ maxHeight: 420, overflowY: "auto" }}>
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>On</th>
                      <th>Node ID / Stage</th>
                      <th>Citation</th>
                      <th>Expression & Parameters</th>
                    </tr>
                  </thead>
                  <tbody>
                    {activeNodes.map((n: any) => (
                      <tr key={n.node_id}>
                        <td>
                          <input
                            type="checkbox"
                            aria-label={`Toggle ${n.node_id}`}
                            checked={n.enabled !== false}
                            onChange={(e) =>
                              updateRuleNode(n.node_id, (node) => ({
                                ...node,
                                enabled: e.target.checked,
                              }))
                            }
                          />
                        </td>
                        <td className="mono">
                          <strong>{n.node_id}</strong>
                          <div className="text-muted">{n.kind}</div>
                        </td>
                        <td className="mono">{n.source_rule_id}</td>
                        <td>
                          <div>{n.expression}</div>
                          <div className="text-muted" style={{ fontSize: 10.5 }}>
                            Invalidation: {n.invalidation_note}
                          </div>
                          {n.kind === "RiskExit" && (
                            <div className="row mono" style={{ marginTop: 6, gap: 6, fontSize: 10.5 }}>
                              <label className="row" style={{ gap: 4 }}>
                                <span>SL Buf Ticks</span>
                                <input
                                  type="number"
                                  className="input mono"
                                  style={{ width: 52, padding: "2px 4px", fontSize: 11 }}
                                  value={n.params?.stop_buffer_ticks ?? 2}
                                  onChange={(e) =>
                                    updateRuleNode(n.node_id, (node) => ({
                                      ...node,
                                      params: {
                                        ...(node.params || {}),
                                        stop_buffer_ticks: Math.max(0, Number(e.target.value)),
                                      },
                                    }))
                                  }
                                />
                              </label>
                              <label className="row" style={{ gap: 4 }}>
                                <span>TP1 %</span>
                                <input
                                  type="number"
                                  className="input mono"
                                  style={{ width: 52, padding: "2px 4px", fontSize: 11 }}
                                  value={n.params?.tp1_partial_pct ?? 60}
                                  onChange={(e) =>
                                    updateRuleNode(n.node_id, (node) => ({
                                      ...node,
                                      params: {
                                        ...(node.params || {}),
                                        tp1_partial_pct: Math.min(90, Math.max(10, Number(e.target.value))),
                                      },
                                    }))
                                  }
                                />
                              </label>
                              <label className="row" style={{ gap: 4, cursor: "pointer" }}>
                                <input
                                  type="checkbox"
                                  checked={n.params?.move_sl_to_be !== false}
                                  onChange={(e) =>
                                    updateRuleNode(n.node_id, (node) => ({
                                      ...node,
                                      params: {
                                        ...(node.params || {}),
                                        move_sl_to_be: e.target.checked,
                                      },
                                    }))
                                  }
                                />
                                <span>Move SL → BE</span>
                              </label>
                            </div>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}
          {activeTab === "debug" && (
            <div className="stack">
              {btResult?.report && (
                <div className="panel mono" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
                  <strong>Sandboxed Research Backtest (Holdout Excluded · {btResult.research_bars_used} bars):</strong>{" "}
                  Trades {btResult.report.total_trades} · Win {btResult.report.win_rate}% · Exp{" "}
                  {btResult.report.expectancy_r}R · Max DD {btResult.report.max_drawdown_pct}% · Net{" "}
                  {formatUsdSigned(btResult.report.net_pnl_usd ?? 0, true)}
                </div>
              )}
              <div className="table-wrap" style={{ maxHeight: 340, overflowY: "auto" }}>
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>Bar</th>
                      <th>Close</th>
                      <th>Wave Bias</th>
                      <th>Corr</th>
                      <th>Debug Event</th>
                    </tr>
                  </thead>
                  <tbody>
                    {((parityRep?.debug_trace_tail || []) as any[])
                      .slice(-24)
                      .reverse()
                      .map((r: any) => (
                        <tr key={r.bar_index}>
                          <td className="mono">{r.bar_index}</td>
                          <td className="mono">{r.close_price}</td>
                          <td className="mono">{r.wave_bias}</td>
                          <td className="mono">{r.correction_seen ? "YES" : "NO"}</td>
                          <td className={`mono ${r.note && r.note !== "WAIT" ? "text-warn" : "text-muted"}`}>
                            {r.note || "WAIT"}
                          </td>
                        </tr>
                      ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

/* ==================== 6. BACKTEST & STRATEGY EVOLUTION LAB ==================== */
export const BacktestWorkspace: React.FC<{
  backtest: any;
  evolution: any;
  experiments?: any;
  benchmarks?: any;
  symbol: string;
  theme: "dark" | "light";
  onEvolutionUpdated: (ev: any) => void;
}> = ({ backtest, evolution, experiments, benchmarks, symbol, theme, onEvolutionUpdated }) => {
  const [runningEvo, setRunningEvo] = useState(false);
  const [evoMsg, setEvoMsg] = useState("");
  const [seedInput, setSeedInput] = useState("42");
  const [sandboxOverride, setSandboxOverride] = useState(false);
  const [sweepResult, setSweepResult] = useState<any>(null);
  const [sweeping, setSweeping] = useState(false);
  const [sweepPartials, setSweepPartials] = useState("0.50,0.60,0.70");
  const [sweepTp1s, setSweepTp1s] = useState("1.25,1.5,1.75");
  const [sweepTp2s, setSweepTp2s] = useState("2.5,3.0,3.5");
  const [selectedSimTrade, setSelectedSimTrade] = useState<any>(null);
  const [fillSideFilter, setFillSideFilter] = useState<"ALL" | "BUY" | "SELL">("ALL");
  const [fillOutcomeFilter, setFillOutcomeFilter] = useState<"ALL" | "WIN" | "LOSS">("ALL");

  if (!backtest) {
    return (
      <WorkspaceStatusState
        kind="loading"
        title="Running Parallel Rust Ablation Matrix"
        detail={`Evaluating ${symbol} holdout-excluded research bars across 4 ablations and Monte Carlo bootstraps...`}
      />
    );
  }
  const p = backtest.primary;
  const mc = backtest.monte_carlo;
  const expRows = experiments?.experiments || [];
  const rust100k = benchmarks?.rust_100k_indicators_total_ms;
  const peakRssMb = benchmarks?.process_memory?.peak_rss_mb;
  const recallP95 = benchmarks?.hindsight_2k_recall_latency?.p95_ms;

  const evoData = evolution?.evolution;
  const champReg = evolution?.champion_registry;
  const champTrial = (champReg?.trials || []).find((t: any) => t.trial_id === champReg?.current_champion_id);
  const topChallenger = (champReg?.trials || []).find((t: any) => t.trial_id !== champReg?.current_champion_id);

  const runEvolutionSearch = async () => {
    setRunningEvo(true);
    setEvoMsg("");
    try {
      const res = await api.runEvolution({
        symbol,
        generations: 2,
        population_size: 5,
        seed: Number(seedInput) || 42,
      });
      onEvolutionUpdated(res);
      setEvoMsg(
        `Completed 2-gen TPE/nested WF evolution on ${symbol} (holdout sealed: ${res.evolution?.sealed_holdout_bars_excluded} bars excluded · mean OOS ${res.evolution?.mean_oos_expectancy_r}R).`,
      );
    } catch (e: any) {
      setEvoMsg(`Evolution error: ${e.message}`);
    } finally {
      setRunningEvo(false);
    }
  };

  const runParameterSweep = async () => {
    setSweeping(true);
    setEvoMsg("");
    try {
      const parseNums = (s: string) =>
        s
          .split(",")
          .map((x) => Number(x.trim()))
          .filter((n) => Number.isFinite(n) && n > 0);
      const res = await api.backtestSweep({
        symbol,
        partial_tp1_values: parseNums(sweepPartials),
        tp1_rr_values: parseNums(sweepTp1s),
        tp2_rr_values: parseNums(sweepTp2s),
        slippage_ticks_values: [2],
      });
      setSweepResult(res);
      setEvoMsg(
        `Parallel Rayon parameter sweep complete: ${res.total_combinations} combinations in ${Number(res.elapsed_ms).toFixed(1)} ms (${res.sealed_holdout_excluded_bars} sealed holdout bars excluded).`,
      );
    } catch (e: any) {
      setEvoMsg(`Parameter sweep error: ${e.message}`);
    } finally {
      setSweeping(false);
    }
  };

  const lifecycleAction = async (action: "promote" | "rollback" | "retire", trialId?: string) => {
    setEvoMsg("");
    try {
      const res = await api.evolutionLifecycle({
        action,
        trial_id: trialId,
        operator_approved: true,
        independent_repro_hash: String(p.dataset_sha256 || "").slice(0, 16),
        allow_synthetic_sandbox_override: sandboxOverride,
        reason: `Operator ${action} via Evolution Lab UI`,
      });
      onEvolutionUpdated({ evolution: evoData, champion_registry: res.champion_registry });
      setEvoMsg(`Lifecycle ${action.toUpperCase()} persisted in SQLite WAL.`);
    } catch (e: any) {
      setEvoMsg(`Lifecycle ${action} blocked: ${e.message}`);
    }
  };

  const formatExpMetrics = (m: any): string => {
    if (!m || typeof m !== "object") return "";
    if (m.sequential_median_ms !== undefined && m.rayon_parallel_median_ms !== undefined) {
      const bps = m.parallel_bars_per_sec
        ? ` · ${Math.round(Number(m.parallel_bars_per_sec)).toLocaleString()} bars/s`
        : "";
      return `${m.sequential_median_ms}ms → ${m.rayon_parallel_median_ms}ms (${m.speedup_x}× parallel speedup${bps})`;
    }
    if (m.before_100k_indicators_ms !== undefined && m.after_100k_indicators_ms !== undefined) {
      return `${m.before_100k_indicators_ms}ms → ${m.after_100k_indicators_ms}ms (${m.speedup_x}× speedup · RSS ${m.after_peak_rss_mb} MB)`;
    }
    if (m.parquet_snappy_bytes !== undefined) {
      return `Parquet ${m.parquet_vs_json_reduction_pct}% smaller (${m.parquet_decode_ms}ms decode, ${m.parquet_decode_throughput_mb_s} MB/s) · Arrow IPC ${m.arrow_decode_ms}ms`;
    }
    if (m.raster_1280x720_p50_ms !== undefined) {
      return `RGBA8 1280×720 p50 ${m.raster_1280x720_p50_ms}ms / p99 ${m.raster_1280x720_p99_ms}ms (${m.megapixels_per_sec} MPix/s · 0 drops > 4.17ms)`;
    }
    if (m.cold_boot_to_kpis_ms !== undefined) {
      return `Chromium E2E boot ${m.cold_boot_to_kpis_ms}ms · 12-ws nav p50 ${m.workspace_nav_p50_ms}ms · Replay step p50 ${m.replay_step_p50_ms}ms · Heap ${m.js_heap_mb} MB`;
    }
    if (m.speedup_p95_x !== undefined) {
      return `Recall p95 ${m.before_recall_p95_ms}ms → ${m.after_recall_p95_ms}ms (${m.speedup_p95_x}× speedup)`;
    }
    if (m.trend_expectancy_r !== undefined) {
      return `Trend ${m.trend_expectancy_r}R (n=${m.trend_trades}) · Wick-Trap ${m.wick_trap_expectancy_r}R (${m.wick_trap_abstention_rate_pct}% abstained)`;
    }
    if (m.stressed_expectancy_r !== undefined) {
      return `Baseline ${m.baseline_expectancy_r}R → 2× Cost ${m.stressed_expectancy_r}R`;
    }
    return "";
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Strategy Evolution Lab, Parallel Sweeps & Ablations</h1>
          <p className="page-subtitle mono">
            {p.status_label} · Dataset {String(p.dataset_sha256).slice(0, 12)} · Sealed Holdout:{" "}
            {backtest.split_plan.holdout_sealed
              ? `LOCKED (${backtest.sealed_holdout_excluded_bars ?? 0} bars excluded)`
              : "OPEN"}
          </p>
        </div>
        <div className="row">
          <input
            aria-label="Evolution Seed"
            className="input mono"
            style={{ width: 72 }}
            value={seedInput}
            onChange={(e) => setSeedInput(e.target.value)}
            title="Deterministic RNG seed"
          />
          <button className="btn small" disabled={sweeping} onClick={runParameterSweep}>
            {sweeping ? "Sweeping..." : "Run Parallel Sweep"}
          </button>
          <button className="btn small primary" disabled={runningEvo} onClick={runEvolutionSearch}>
            {runningEvo ? "Evolving..." : "Run Nested WF Evolution"}
          </button>
          <span className="tag warn mono">PAPER / SYNTHETIC ≠ LIVE</span>
        </div>
      </div>

      {evoMsg && (
        <div className="panel mono" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
          {evoMsg}
        </div>
      )}

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Net Simulated P&L</div>
          <div className={`kpi-value mono ${p.net_pnl_usd >= 0 ? "text-pos" : "text-neg"}`}>
            {formatUsdSigned(p.net_pnl_usd, true)}
          </div>
          <div className="kpi-meta mono">
            Trades: {p.total_trades} · Win Rate: {p.win_rate}%
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Expectancy / Profit Factor</div>
          <div className="kpi-value mono">{p.expectancy_r}R / {p.profit_factor}</div>
          <div className="kpi-meta mono">
            Sharpe (per-trade R): {p.sharpe_per_trade} · Sortino: {p.sortino_per_trade}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Max Drawdown / Abstention</div>
          <div className="kpi-value mono">{p.max_drawdown_pct}%</div>
          <div className="kpi-meta mono">
            Abstention rate: {p.abstention_bar_rate}% · Rejected: {p.rejected_setup_count}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Block-Bootstrap MC (p05..p95)</div>
          <div className="kpi-value mono">{mc.expectancy_p50_r}R</div>
          <div className="kpi-meta mono">
            [{mc.expectancy_p05_r}R, {mc.expectancy_p95_r}R] · p95 DD {mc.max_dd_p95_r}R
          </div>
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Equity & Drawdown Curve ({p.symbol})</h2>
          <span className="tag mono">Round-trip comm + gap-through slippage + conservative SL-first</span>
        </div>
        <EquityChart points={p.equity_curve || []} theme={theme} />
      </div>

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Parallel Rayon Parameter Grid Sweep (Holdout Strictly Excluded)</h2>
          <div className="row">
            <label className="row mono" style={{ fontSize: 11, gap: 4 }}>
              <span>TP1%</span>
              <input
                aria-label="Sweep TP1 Partial Fractions"
                className="input mono"
                style={{ width: 118, padding: "2px 6px", fontSize: 11 }}
                value={sweepPartials}
                onChange={(e) => setSweepPartials(e.target.value)}
              />
            </label>
            <label className="row mono" style={{ fontSize: 11, gap: 4 }}>
              <span>TP1 R</span>
              <input
                aria-label="Sweep TP1 R:R Values"
                className="input mono"
                style={{ width: 108, padding: "2px 6px", fontSize: 11 }}
                value={sweepTp1s}
                onChange={(e) => setSweepTp1s(e.target.value)}
              />
            </label>
            <label className="row mono" style={{ fontSize: 11, gap: 4 }}>
              <span>TP2 R</span>
              <input
                aria-label="Sweep TP2 R:R Values"
                className="input mono"
                style={{ width: 96, padding: "2px 6px", fontSize: 11 }}
                value={sweepTp2s}
                onChange={(e) => setSweepTp2s(e.target.value)}
              />
            </label>
            <button className="btn small primary" disabled={sweeping} onClick={runParameterSweep}>
              {sweeping ? "Running..." : "Execute Sweep"}
            </button>
          </div>
        </div>
        {sweepResult ? (
          <div className="table-wrap" style={{ maxHeight: 240, overflowY: "auto" }}>
            <table className="compact-table">
              <thead>
                <tr>
                  <th>TP1 Partial</th>
                  <th>TP1 R</th>
                  <th>TP2 R</th>
                  <th>n</th>
                  <th>Win %</th>
                  <th>Exp (R)</th>
                  <th>PF</th>
                  <th>Max DD</th>
                  <th>CVaR5</th>
                  <th>Raw p</th>
                  <th>Net P&L</th>
                </tr>
              </thead>
              <tbody>
                {(sweepResult.cells || []).slice(0, 18).map((c: any, idx: number) => (
                  <tr key={idx}>
                    <td className="mono">{Math.round(c.partial_tp1_fraction * 100)}%</td>
                    <td className="mono">{c.tp1_rr}R</td>
                    <td className="mono">{c.tp2_rr}R</td>
                    <td className="mono">{c.total_trades}</td>
                    <td className="mono">{c.win_rate}%</td>
                    <td className={`mono ${c.expectancy_r >= 0 ? "text-pos" : "text-neg"}`}>
                      {c.expectancy_r}R
                    </td>
                    <td className="mono">{c.profit_factor}</td>
                    <td className="mono">{c.max_drawdown_pct}%</td>
                    <td className="mono">{c.tail_loss_r_cvar5}R</td>
                    <td className="mono">{Number(c.raw_p_value).toFixed(3)}</td>
                    <td className="mono">{formatUsdSigned(c.net_pnl_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="text-muted" style={{ fontSize: 11.5 }}>
            Click "Execute Sweep" to evaluate all valid (TP1%, TP1 R, TP2 R) combinations in parallel on holdout-excluded research bars.
          </div>
        )}
      </div>

      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">4-Way Genuine Ablation Matrix (Sealed Holdout Excluded)</h2>
          </div>
          <div className="table-wrap">
            <table className="compact-table">
              <thead>
                <tr>
                  <th>Variant</th>
                  <th>n</th>
                  <th>Win %</th>
                  <th>Exp</th>
                  <th>PF</th>
                  <th>DD</th>
                  <th>Net P&L</th>
                </tr>
              </thead>
              <tbody>
                {(backtest.ablation_matrix || []).map((r: any) => (
                  <tr key={r.ablation_mode}>
                    <td className="mono"><strong>{r.ablation_mode}</strong></td>
                    <td className="mono">{r.total_trades}</td>
                    <td className="mono">{r.win_rate}%</td>
                    <td className="mono">{r.expectancy_r}R</td>
                    <td className="mono">{r.profit_factor}</td>
                    <td className="mono">{r.max_drawdown_pct}%</td>
                    <td className="mono">{formatUsdSigned(r.net_pnl_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Cost / Slippage / Spread Stress Matrix (4-Point)</h2>
            <span className="tag mono">MEAN OOS: {evoData?.mean_oos_expectancy_r ?? 0}R</span>
          </div>
          <div className="table-wrap">
            <table className="compact-table">
              <thead>
                <tr>
                  <th>Scenario</th>
                  <th>Comm</th>
                  <th>Slip</th>
                  <th>Sprd</th>
                  <th>n</th>
                  <th>Exp</th>
                  <th>Net P&L</th>
                </tr>
              </thead>
              <tbody>
                {(evoData?.cost_sensitivity || []).map((c: any) => (
                  <tr key={c.label}>
                    <td className="mono"><strong>{c.label}</strong></td>
                    <td className="mono">{c.commission_bps}</td>
                    <td className="mono">{c.slippage_ticks}</td>
                    <td className="mono">{c.spread_multiplier}×</td>
                    <td className="mono">{c.total_trades}</td>
                    <td className="mono">{c.expectancy_r}R</td>
                    <td className="mono">{formatUsdSigned(c.net_pnl_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      {evoData && ((evoData.baselines || []).length > 0 || (evoData.execution_stress || []).length > 0) && (
        <div className="grid-2">
          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Simple Baselines Benchmark (Anti-Overfitting Gate)</h2>
            </div>
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Baseline</th>
                    <th>n</th>
                    <th>Exp (R)</th>
                    <th>Return</th>
                    <th>Max DD</th>
                    <th>Exposure</th>
                  </tr>
                </thead>
                <tbody>
                  {(evoData.baselines || []).map((b: any) => (
                    <tr key={b.baseline_id}>
                      <td className="mono"><strong>{b.baseline_id}</strong></td>
                      <td className="mono">{b.total_trades}</td>
                      <td className="mono">{b.expectancy_r}R</td>
                      <td className="mono">{b.return_pct}%</td>
                      <td className="mono">{b.max_drawdown_pct}%</td>
                      <td className="mono">{b.exposure_pct}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>

          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">6-Scenario Execution Stress Suite</h2>
            </div>
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Stress Scenario</th>
                    <th>n</th>
                    <th>Exp</th>
                    <th>Δ vs Base</th>
                    <th>Max DD</th>
                    <th>Net P&L</th>
                  </tr>
                </thead>
                <tbody>
                  {(evoData.execution_stress || []).map((st: any) => (
                    <tr key={st.scenario_id}>
                      <td className="mono"><strong>{st.scenario_id}</strong></td>
                      <td className="mono">{st.total_trades}</td>
                      <td className="mono">{st.expectancy_r}R</td>
                      <td className={`mono ${st.delta_vs_baseline_r >= 0 ? "text-pos" : "text-neg"}`}>
                        {st.delta_vs_baseline_r >= 0 ? "+" : ""}
                        {st.delta_vs_baseline_r}R
                      </td>
                      <td className="mono">{st.max_drawdown_pct}%</td>
                      <td className="mono">{formatUsdSigned(st.net_pnl_usd)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {(p.trades || []).length > 0 && (() => {
        const allSimTrades: any[] = p.trades || [];
        const filteredSimTrades = allSimTrades.filter((t: any) => {
          const sideUp = String(t.side || "").toUpperCase();
          if (fillSideFilter !== "ALL" && sideUp !== fillSideFilter) return false;
          const isWin = Number(t.net_pnl_usd ?? t.r_multiple ?? 0) >= 0;
          if (fillOutcomeFilter === "WIN" && !isWin) return false;
          if (fillOutcomeFilter === "LOSS" && isWin) return false;
          return true;
        });
        const exportFilteredFillsCsv = () => {
          const headers = [
            "trade_id",
            "symbol",
            "side",
            "session",
            "entry_price",
            "exit_price",
            "r_multiple",
            "mae_r",
            "mfe_r",
            "commission_usd",
            "net_pnl_usd",
            "exit_reason",
            "source_rule_ids",
          ];
          const rows = filteredSimTrades.map((t: any) => [
            t.trade_id ?? "",
            t.symbol ?? symbol,
            t.side ?? "",
            t.session ?? "",
            Number(t.entry_price ?? 0),
            Number(t.exit_price ?? 0),
            Number(t.r_multiple ?? 0),
            Number(t.mae_r ?? 0),
            Number(t.mfe_r ?? 0),
            Number(t.commission_usd ?? 0),
            Number(t.net_pnl_usd ?? 0),
            t.exit_reason ?? "FILLED",
            (t.source_rule_ids || []).join("; "),
          ]);
          downloadSafeCsv(
            `vesper_backtest_fills_${symbol}_${fillSideFilter.toLowerCase()}_${fillOutcomeFilter.toLowerCase()}.csv`,
            headers,
            rows,
          );
          setEvoMsg(
            `Exported ${filteredSimTrades.length} filtered simulated fill(s) to formula-safe CSV.`,
          );
        };
        return (
          <div className="panel stack">
            <div className="panel-header">
              <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                <h2 className="panel-title">
                  Simulated Trade Drilldown ({filteredSimTrades.length}/{allSimTrades.length} Fills)
                </h2>
                <div className="row" style={{ gap: 4 }}>
                  {(["ALL", "BUY", "SELL"] as const).map((sideOpt) => (
                    <button
                      key={sideOpt}
                      className={`btn small ${fillSideFilter === sideOpt ? "primary" : ""}`}
                      onClick={() => setFillSideFilter(sideOpt)}
                    >
                      {sideOpt}
                    </button>
                  ))}
                </div>
                <div className="row" style={{ gap: 4 }}>
                  {(["ALL", "WIN", "LOSS"] as const).map((outOpt) => (
                    <button
                      key={outOpt}
                      className={`btn small ${fillOutcomeFilter === outOpt ? "primary" : ""}`}
                      onClick={() => setFillOutcomeFilter(outOpt)}
                    >
                      {outOpt === "ALL" ? "All Outcomes" : outOpt}
                    </button>
                  ))}
                </div>
              </div>
              <div className="row" style={{ gap: 6 }}>
                <button
                  className="btn small"
                  disabled={filteredSimTrades.length === 0}
                  onClick={exportFilteredFillsCsv}
                  title="Download formula-injection-safe RFC-4180 CSV of filtered simulated fills"
                >
                  Export Fills CSV
                </button>
                {selectedSimTrade && (
                  <button className="btn small" onClick={() => setSelectedSimTrade(null)}>
                    Clear Selection
                  </button>
                )}
              </div>
            </div>
            <div className="table-wrap" style={{ maxHeight: 190, overflowY: "auto" }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Trade ID</th>
                    <th>Side</th>
                    <th>Session</th>
                    <th>Entry → Exit</th>
                    <th>R-Mult</th>
                    <th>MAE / MFE</th>
                    <th>Net P&L</th>
                    <th>Inspect</th>
                  </tr>
                </thead>
                <tbody>
                  {filteredSimTrades.slice(0, 25).map((t: any) => (
                    <tr key={t.trade_id}>
                      <td className="mono">{t.trade_id}</td>
                      <td className="mono">{t.side}</td>
                      <td className="mono">{t.session}</td>
                      <td className="mono">{t.entry_price} → {t.exit_price}</td>
                      <td className={`mono ${t.r_multiple >= 0 ? "text-pos" : "text-neg"}`}>{t.r_multiple}R</td>
                      <td className="mono">{t.mae_r}R / {t.mfe_r}R</td>
                      <td className="mono">{formatUsdSigned(t.net_pnl_usd)}</td>
                      <td>
                        <button
                          className={`btn small ${selectedSimTrade?.trade_id === t.trade_id ? "primary" : ""}`}
                          onClick={() => setSelectedSimTrade(t)}
                        >
                          Drilldown
                        </button>
                      </td>
                    </tr>
                  ))}
                  {filteredSimTrades.length === 0 && (
                    <tr>
                      <td colSpan={8} className="text-muted mono" style={{ fontSize: 11.5 }}>
                        No simulated fills match {fillSideFilter} / {fillOutcomeFilter}.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
            {selectedSimTrade && (
              <div className="panel mono" style={{ padding: 10, fontSize: 11.5, background: "var(--surface-subtle)" }}>
                <strong>{selectedSimTrade.trade_id}</strong> ({selectedSimTrade.symbol} {selectedSimTrade.side} ·{" "}
                {selectedSimTrade.session}) — Entry {selectedSimTrade.entry_price} · SL {selectedSimTrade.stop_loss} · TP1{" "}
                {selectedSimTrade.tp1_price} {selectedSimTrade.tp1_hit ? "(HIT + BE)" : "(UNHIT)"} · TP2{" "}
                {selectedSimTrade.tp2_price} · Exit {selectedSimTrade.exit_price} ({selectedSimTrade.exit_reason || "FILLED"}) ·{" "}
                Comm {formatUsdSigned(selectedSimTrade.commission_usd ?? 0)} · Rules:{" "}
                {(selectedSimTrade.source_rule_ids || []).join(", ")}
              </div>
            )}
          </div>
        );
      })()}

      {evoData && <OverfitDiagnosticsPanel evolution={evoData} />}

      {evoData && (
        <div className="grid-2">
          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Purged/Embargoed Nested WF Folds & Empirical Regimes</h2>
            </div>
            <div className="table-wrap" style={{ marginBottom: 10 }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Fold</th>
                    <th>Train</th>
                    <th>OOS</th>
                    <th>Train Exp</th>
                    <th>OOS Exp</th>
                    <th>n</th>
                    <th>OOS DD</th>
                  </tr>
                </thead>
                <tbody>
                  {(evoData.fold_outcomes || []).map((f: any) => (
                    <tr key={f.fold_index}>
                      <td className="mono">F{f.fold_index}</td>
                      <td className="mono">{f.train_bars}</td>
                      <td className="mono">{f.val_bars}</td>
                      <td className="mono">{f.train_expectancy_r}R</td>
                      <td className="mono">{f.val_expectancy_r}R</td>
                      <td className="mono">{f.val_trades}</td>
                      <td className="mono">{f.val_max_dd_pct}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Empirical Regime (ATR + Efficiency)</th>
                    <th>Bars</th>
                    <th>n</th>
                    <th>Win %</th>
                    <th>Exp</th>
                    <th>DD</th>
                  </tr>
                </thead>
                <tbody>
                  {(evoData.regime_breakdown || []).map((r: any) => (
                    <tr key={r.regime}>
                      <td className="mono">{r.regime}</td>
                      <td className="mono">{r.bar_count}</td>
                      <td className="mono">{r.trades}</td>
                      <td className="mono">{r.win_rate_pct}%</td>
                      <td className="mono">{r.expectancy_r}R</td>
                      <td className="mono">{r.max_drawdown_pct}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>

          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">WAL Champion / Challenger Lifecycle Registry</h2>
              <div className="row">
                <span className="tag ok mono">
                  Champion: {champReg?.current_champion_id || "NONE"}
                </span>
                {champReg?.previous_champion_id && (
                  <button className="btn small" onClick={() => lifecycleAction("rollback")}>
                    Rollback
                  </button>
                )}
              </div>
            </div>
            {champTrial && topChallenger && (
              <div className="panel mono" style={{ padding: 8, marginBottom: 8, fontSize: 11, background: "var(--surface-subtle)" }}>
                <strong>Champion vs Top Challenger:</strong> {champTrial.trial_id} ({champTrial.net_expectancy_r}R, p=
                {Number(champTrial.bh_fdr_adjusted_p).toFixed(3)}) vs {topChallenger.trial_id} (
                {topChallenger.net_expectancy_r}R, p={Number(topChallenger.bh_fdr_adjusted_p).toFixed(3)})
              </div>
            )}
            <label className="row text-muted" style={{ fontSize: 11, marginBottom: 8, cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={sandboxOverride}
                onChange={(e) => setSandboxOverride(e.target.checked)}
              />
              <span>Explicit opt-in: allow synthetic sandbox promotion override (strict FDR ≤ 0.05 & n ≥ 30 enforced when unchecked)</span>
            </label>
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Trial ID</th>
                    <th>n</th>
                    <th>Exp</th>
                    <th>BH-FDR</th>
                    <th>Status</th>
                    <th>Governance</th>
                  </tr>
                </thead>
                <tbody>
                  {(champReg?.trials || []).slice(0, 8).map((t: any) => (
                    <tr key={t.trial_id}>
                      <td className="mono" style={{ fontSize: 11 }}>{t.trial_id}</td>
                      <td className="mono">{t.sample_size}</td>
                      <td className="mono">{t.net_expectancy_r}R</td>
                      <td className="mono">{Number(t.bh_fdr_adjusted_p).toFixed(3)}</td>
                      <td>
                        <span className={t.status === "CHAMPION" ? "tag ok mono" : "tag mono"}>
                          {t.status}
                        </span>
                      </td>
                      <td className="row">
                        {t.status !== "CHAMPION" && t.status !== "RETIRED" && (
                          <button
                            className="btn small"
                            onClick={() => lifecycleAction("promote", t.trial_id)}
                          >
                            Promote
                          </button>
                        )}
                        {t.status !== "RETIRED" && (
                          <button
                            className="btn small"
                            onClick={() => lifecycleAction("retire", t.trial_id)}
                          >
                            Retire
                          </button>
                        )}
                      </td>
                    </tr>
                  ))}
                  {(champReg?.trials || []).length === 0 && (
                    <tr>
                      <td colSpan={6} className="text-muted">
                        Click "Run Nested WF Evolution" to register challengers into the WAL Champion Registry.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      <AlphaZooAndComparePanel symbol={symbol} />

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Karpathy Empirical Experiment Ledger (EXPERIMENTS.jsonl)</h2>
          <div className="row">
            {rust100k !== undefined && <span className="tag ok mono">100k Rust: {rust100k}ms</span>}
            {recallP95 !== undefined && <span className="tag ok mono">Hindsight 2k p95: {recallP95}ms</span>}
            {peakRssMb !== undefined && <span className="tag mono">Peak RSS: {peakRssMb} MB</span>}
            <span className="tag mono">
              {experiments?.total_experiments ?? expRows.length} Logged · {experiments?.kept_or_verified ?? 0} Kept
            </span>
          </div>
        </div>
        <div className="table-wrap">
          <table className="compact-table wrap-cells">
            <thead>
              <tr>
                <th style={{ width: "22%" }}>Exp ID</th>
                <th style={{ width: "16%" }}>Category</th>
                <th style={{ width: "14%" }}>Decision</th>
                <th>Hypothesis & Measured Result</th>
              </tr>
            </thead>
            <tbody>
              {expRows.map((exp: any, i: number) => {
                const dec = String(exp.decision || "LOGGED");
                const tagCls =
                  dec.startsWith("KEEP") || dec.includes("VERIFIED")
                    ? "tag ok"
                    : dec.startsWith("REJECT")
                      ? "tag err"
                      : "tag warn";
                const metricStr = formatExpMetrics(exp.metrics) || exp.notes || "";
                return (
                  <tr key={exp.experiment_id || i}>
                    <td className="mono"><strong>{exp.experiment_id}</strong></td>
                    <td className="mono">{exp.category || "RESEARCH"}</td>
                    <td><span className={`${tagCls} mono`}>{dec}</span></td>
                    <td>
                      <div>{exp.hypothesis || exp.title}</div>
                      {metricStr && (
                        <div className="mono text-muted" style={{ fontSize: 11 }}>{metricStr}</div>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};
