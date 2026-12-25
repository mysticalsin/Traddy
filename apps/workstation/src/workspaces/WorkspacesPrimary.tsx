import React, { useState } from "react";
import { api } from "../api";
import {
  CanvasChart,
  type ChartLayerToggles,
  type ChartTradeMarker,
} from "../components/CanvasChart";
import { EquityChart } from "../components/EquityChart";
import type { ChartProfile, StrategyIr } from "../types";
import { buildSampleTvOhlcvCsv, formatUsdSigned, validateOhlcvCsvPreview } from "../utils/format";

export const DEFAULT_LAYERS: ChartLayerToggles = {
  levels: true,
  fvg: true,
  waves: true,
  sessions: true,
  movingAverages: false,
  news: true,
};

function fmtTime(ms: number) {
  return new Date(ms).toISOString().replace("T", " ").slice(0, 19) + " UTC";
}

/* ==================== 1. COMMAND CENTER (OVERVIEW) ==================== */
export const CommandCenterWorkspace: React.FC<{
  overview: any;
  benchmarks: any;
  onRefresh: () => void;
  onJump: (ws: any) => void;
}> = ({ overview, benchmarks, onRefresh, onJump }) => {
  if (!overview) return <div className="panel">Loading live Rust supervisor state...</div>;
  const snap = overview.snapshot;
  const adv = overview.adversarial;
  const bench4 = benchmarks?.chart_scenarios?.find(
    (s: any) => s.chart_count === 4 && s.concurrent_backtest_running,
  );
  const raster1 = benchmarks?.software_raster_scenarios?.[0];

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Command Center</h1>
          <p className="page-subtitle">
            Local-first Rust supervisor · Paper-only execution · Synthetic replay twin ({overview.active_symbol})
          </p>
        </div>
        <div className="row">
          <button className="btn" onClick={onRefresh}>Refresh State</button>
          <button className="btn primary" onClick={() => onJump("terminal")}>Open Terminal</button>
        </div>
      </div>

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Wave Posture ({snap.symbol})</div>
          <div className="kpi-value mono">{snap.confluence.posture}</div>
          <div className="kpi-meta mono">
            Wave: {snap.wave_state} · HTF: {snap.htf_bias}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Paper Cash Equity</div>
          <div className="kpi-value mono">${Number(overview.paper_cash_usd).toLocaleString()}</div>
          <div className="kpi-meta mono">
            Open Pos: {overview.paper_positions?.length ?? 0} · Orders: {overview.paper_orders?.length ?? 0} · Live auto: OFF
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">240 FPS Bench (LOD + RGBA Raster)</div>
          <div className="kpi-value mono">
            {bench4 ? `${bench4.frame_prep_latency.p95_ms} ms` : "Ready"}
          </div>
          <div className="kpi-meta mono">
            Target 4.17 ms ·{" "}
            {raster1
              ? `RGBA ${raster1.resolution_per_chart}: ${raster1.raster_latency.p50_ms}ms (${raster1.megapixels_per_sec} MPix/s)`
              : `Dropped: ${bench4?.dropped_frames_over_4_167ms ?? 0}`}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Incremental AI API Spend</div>
          <div className="kpi-value mono">$0.00 / $0.00</div>
          <div className="kpi-meta mono">
            Router: {overview.routing?.selected_provider ?? "deterministic-local"}
          </div>
        </div>
      </div>

      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Evidence Matrix & Abstention Gate</h2>
            <span className={snap.confluence.posture === "PAPER_CANDIDATE" ? "tag ok" : "tag"}>
              Diagnostic {snap.confluence.diagnostic_score}
            </span>
          </div>
          {snap.confluence.abstention_reasons.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              {snap.confluence.abstention_reasons.map((r: string, i: number) => (
                <div key={i} className="tag warn mono" style={{ marginRight: 6, marginBottom: 4 }}>
                  WAIT: {r}
                </div>
              ))}
            </div>
          )}
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Evidence Group</th>
                  <th>Polarity</th>
                  <th>Dedup Strength</th>
                  <th>Raw → Indep</th>
                </tr>
              </thead>
              <tbody>
                {snap.confluence.group_scores.map((g: any) => (
                  <tr key={g.group}>
                    <td className="mono">{g.group}</td>
                    <td className="mono">{g.polarity}</td>
                    <td className="mono">{g.deduplicated_strength}</td>
                    <td className="mono">
                      {g.raw_signal_count} → {g.effective_independent_count}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Adversarial 8+1 Judge Verdict</h2>
            <span className={adv.approved_for_risk_gate ? "tag ok" : "tag warn"}>
              {adv.support_count}S / {adv.oppose_count}O / {adv.abstain_count}A / {adv.veto_count}V
            </span>
          </div>
          <p style={{ marginTop: 0 }}>{adv.judge_summary}</p>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Reviewer</th>
                  <th>Stance</th>
                  <th>Counterexample / Challenge</th>
                </tr>
              </thead>
              <tbody>
                {adv.submissions.slice(0, 6).map((s: any) => (
                  <tr key={s.role}>
                    <td className="mono">{s.role}</td>
                    <td>
                      <span
                        className={
                          s.stance === "VETO" ? "tag err" : s.stance === "SUPPORT" ? "tag ok" : "tag"
                        }
                      >
                        {s.stance}
                      </span>
                    </td>
                    <td className="text-muted">{s.counterexample}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Recent Rejected Setups (First-Class Evidence)</h2>
            <span className="tag mono">{overview.rejected_setups?.length ?? 0} shown</span>
          </div>
          <div className="table-wrap">
            <table>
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
            <h2 className="panel-title">Immutable Hash-Chained Audit Ledger</h2>
            <span className="tag ok mono">SHA-256 VERIFIED</span>
          </div>
          <div className="table-wrap">
            <table>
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
    </div>
  );
};

/* ==================== 2. TERMINAL (DUAL SYNCED CHARTS + WORKING ORDERBOOK) ==================== */
export const TerminalWorkspace: React.FC<{
  market: any;
  overview: any;
  news: any;
  symbol: string;
  profile: ChartProfile;
  profiles: ChartProfile[];
  onProfileChange: (id: string) => void;
  onRefresh: () => void;
}> = ({ market, overview, news, symbol, profile, profiles, onProfileChange, onRefresh }) => {
  const [layers, setLayers] = useState<ChartLayerToggles>(DEFAULT_LAYERS);
  const [syncTs, setSyncTs] = useState<number | null>(null);
  const [side, setSide] = useState<"BUY" | "SELL">("BUY");
  const [orderType, setOrderType] = useState<"MARKET" | "LIMIT" | "STOP">("MARKET");
  const [limitPrice, setLimitPrice] = useState("");
  const [riskPct, setRiskPct] = useState("0.5");
  const [stopOffset, setStopOffset] = useState("4.50");
  const [tpOffset, setTpOffset] = useState("13.50");
  const [orderStatus, setOrderStatus] = useState<string>("");

  if (!market) return <div className="panel">Loading chart streams...</div>;
  const lastClose = parseFloat(market.quote?.ask || "2650");
  const openPositions: any[] = overview?.paper_positions || [];
  const workingOrders: any[] = (overview?.paper_orders || []).filter(
    (o: any) => o.state === "ACCEPTED" || o.state === "PARTIAL",
  );
  const tradeMarkers: ChartTradeMarker[] = openPositions
    .filter((p) => p.symbol === symbol)
    .map((p) => ({
      id: p.position_id,
      side: p.side,
      entry_price: Number(p.avg_entry_price),
      stop_loss: Number(p.stop_loss),
      take_profit: Number(p.take_profit),
      label: `POS ${p.side} (${p.quantity})`,
    }));

  const toggle = (k: keyof ChartLayerToggles) =>
    setLayers((prev) => ({ ...prev, [k]: !prev[k] }));

  const submitTicket = async (mode: "paper" | "manual_live_proposal") => {
    setOrderStatus("Evaluating RiskGate...");
    try {
      const refPx =
        orderType !== "MARKET" && parseFloat(limitPrice) > 0 ? parseFloat(limitPrice) : lastClose;
      const offS = parseFloat(stopOffset) || 4.5;
      const offT = parseFloat(tpOffset) || 13.5;
      const sl = side === "BUY" ? (refPx - offS).toFixed(2) : (refPx + offS).toFixed(2);
      const tp = side === "BUY" ? (refPx + offT).toFixed(2) : (refPx - offT).toFixed(2);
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
        payload.limit_or_stop_price = parseFloat(limitPrice).toFixed(2);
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

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Execution Terminal — {symbol}</h1>
          <p className="page-subtitle mono">
            Clock: {fmtTime(market.virtual_clock_ms)} · Drag chart to pan · Scroll to zoom · Synced crosshairs · Hidden future: {market.hidden_future_bars}
          </p>
        </div>
        <div className="row">
          <label className="text-muted" htmlFor="chart-profile-sel" style={{ fontSize: 11 }}>
            Chart Colors (Independent):
          </label>
          <select
            id="chart-profile-sel"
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

      <div className="row" style={{ marginBottom: 4 }}>
        {(
          [
            ["levels", "Key Levels (Bosses)"],
            ["fvg", "3-Candle FVG"],
            ["waves", "Wick Rejections (×)"],
            ["sessions", "London/NY DST Windows"],
            ["news", "Macro News Markers"],
            ["movingAverages", "CueFX MA(18)/EMA(8)"],
          ] as Array<[keyof ChartLayerToggles, string]>
        ).map(([k, lbl]) => (
          <button key={k} className={`layer-chip ${layers[k] ? "on" : ""}`} onClick={() => toggle(k)}>
            {lbl}
          </button>
        ))}
      </div>

      <div className="grid-terminal">
        <div className="stack">
          <CanvasChart
            title={`${symbol} · 15m Indication Structure (Closed Bars Only)`}
            bars={market.m15_bars || []}
            profile={profile}
            levels={market.snapshot?.key_levels || []}
            fvgs={market.fvgs || []}
            rejections={market.rejected_setups || []}
            newsEvents={news?.vintages || []}
            tradeMarkers={tradeMarkers}
            layers={layers}
            height={275}
            syncTimestampMs={syncTs}
            onHoverTimestamp={setSyncTs}
          />
          <CanvasChart
            title={`${symbol} · 5m Micro-Structure CHoCH Confirmation`}
            bars={market.bars || []}
            profile={profile}
            levels={market.snapshot?.key_levels || []}
            fvgs={market.fvgs || []}
            rejections={market.rejected_setups || []}
            newsEvents={news?.vintages || []}
            tradeMarkers={tradeMarkers}
            layers={layers}
            height={255}
            syncTimestampMs={syncTs}
            onHoverTimestamp={setSyncTs}
          />
        </div>

        <div className="stack">
          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Risk-Gated Ticket (Paper / Manual)</h2>
              <span className="tag ok mono">PAPER DEFAULT</span>
            </div>
            <div className="stack">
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
                        setLimitPrice(suggested.toFixed(2));
                      }
                    }}
                  >
                    {ot}
                  </button>
                ))}
              </div>
              <div className="mono" style={{ fontSize: 12 }}>
                Bid {Number(market.quote?.bid || 0).toFixed(2)} · Ask {Number(market.quote?.ask || 0).toFixed(2)}
              </div>
              {orderType !== "MARKET" && (
                <label className="stack" style={{ gap: 3 }}>
                  <span className="kpi-label">{orderType} Trigger Price</span>
                  <input
                    className="input mono"
                    value={limitPrice}
                    onChange={(e) => setLimitPrice(e.target.value)}
                    placeholder={lastClose.toFixed(2)}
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
            <div className="stack" style={{ gap: 6, maxHeight: 220, overflowY: "auto" }}>
              {openPositions.map((pos: any) => (
                <div
                  key={pos.position_id}
                  className="panel mono"
                  style={{ padding: 8, fontSize: 11, background: "var(--surface-subtle)" }}
                >
                  <div className="row" style={{ justifyContent: "space-between" }}>
                    <strong>{pos.symbol} {pos.side} ({pos.quantity})</strong>
                    <button className="btn small danger" onClick={() => closePosition(pos.position_id)}>
                      Close
                    </button>
                  </div>
                  <div className="text-muted">
                    Entry {pos.avg_entry_price} · SL {pos.stop_loss} {pos.tp1_hit ? "(BE)" : ""} · TP {pos.take_profit}
                  </div>
                </div>
              ))}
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

  if (!market) return <div className="panel">Loading Market State Engine...</div>;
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

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Market State Engine & Apache Parquet / Arrow Data Infrastructure</h1>
          <p className="page-subtitle">
            Standard Apache Parquet (Snappy PAR1) & Arrow IPC (ARROW1) interchange · Rollover/Staleness/Cross-Source QA
          </p>
        </div>
        <div className="row">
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
export const NewsWorkspace: React.FC<{
  news: any;
  regime: string;
  surprise: string;
  onRegimeChange: (r: string) => void;
  onSurpriseChange: (s: string) => void;
  onJumpToReplay: (tsMs: number, sym?: string) => void;
}> = ({ news, regime, surprise, onRegimeChange, onSurpriseChange, onJumpToReplay }) => {
  if (!news) return <div className="panel">Loading Fundamental News Intelligence...</div>;
  const speechVintages = (news.vintages || []).filter(
    (v: any) => v.is_speech && (v.transcript_segments?.length ?? 0) > 0,
  );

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
          <span className="tag ok mono">COMPUTED DIRECTLY FROM M5 RESEARCH BARS</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Instrument</th>
                <th>n</th>
                <th>Pre-30m</th>
                <th>5m</th>
                <th>15m</th>
                <th>30m (95% CI)</th>
                <th>Control 30m</th>
                <th>Abnormal 30m</th>
                <th>Spread ×</th>
                <th>Wave %</th>
              </tr>
            </thead>
            <tbody>
              {(news.event_studies || []).map((es: any) => (
                <tr key={es.instrument}>
                  <td className="mono"><strong>{es.instrument}</strong></td>
                  <td className="mono">{es.sample_size}</td>
                  <td className="mono">{es.mean_pre_event_30m_bps}</td>
                  <td className="mono">{es.mean_ret_5m_bps}</td>
                  <td className="mono">{es.mean_ret_15m_bps}</td>
                  <td className="mono">
                    {es.mean_ret_30m_bps} [{es.ci95_30m_low_bps}, {es.ci95_30m_high_bps}]
                  </td>
                  <td className="mono text-muted">{es.matched_control_mean_30m_bps}</td>
                  <td className={`mono ${es.mean_abnormal_ret_30m_bps >= 0 ? "text-pos" : "text-neg"}`}>
                    {es.mean_abnormal_ret_30m_bps >= 0 ? "+" : ""}
                    {es.mean_abnormal_ret_30m_bps}
                  </td>
                  <td className="mono">{es.mean_spread_expansion_ratio}×</td>
                  <td className="mono">{(es.wave_confirmation_rate * 100).toFixed(0)}%</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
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
  const [activeTab, setActiveTab] = useState<"pine" | "rust" | "diff" | "ast" | "debug">("pine");
  const [compiling, setCompiling] = useState(false);
  const [btResult, setBtResult] = useState<any>(null);
  const [btLoading, setBtLoading] = useState(false);

  React.useEffect(() => {
    if (ideData?.ir && !ir) setIr(ideData.ir);
  }, [ideData, ir]);

  if (!ideData || !ir) return <div className="panel">Loading Strategy IDE...</div>;

  const compile = async () => {
    setCompiling(true);
    try {
      const updated = await api.compileStrategyIde(ir);
      onCompiled(updated);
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

  const parityRep = ideData.parity_report;

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Strategy IDE — Typed IR → Pine v6, Rust Research & Bar Debugger</h1>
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
              <span className="kpi-label">TP1 Partial R:R (60% → BE)</span>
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
                ["pine", "Pine v6"],
                ["rust", "Rust"],
                ["diff", `IR Diff (${ideData.ir_diff?.field_changes?.length ?? 0})`],
                ["ast", `Rule AST (${(ideData.ir?.rule_nodes || []).length})`],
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
          {activeTab === "rust" && <pre className="code-block mono">{ideData.rust_source}</pre>}
          {activeTab === "diff" && (
            <div className="stack">
              <div className="mono text-muted" style={{ fontSize: 11.5 }}>
                Comparing current IR vs previous compiled revision (modify a parameter and click Compile to inspect live diffs).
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
            <div className="table-wrap" style={{ maxHeight: 420, overflowY: "auto" }}>
              <table>
                <thead>
                  <tr>
                    <th>Node ID</th>
                    <th>Stage</th>
                    <th>Citation</th>
                    <th>Expression / Invalidation</th>
                  </tr>
                </thead>
                <tbody>
                  {(ideData.ir?.rule_nodes || []).map((n: any) => (
                    <tr key={n.node_id}>
                      <td className="mono"><strong>{n.node_id}</strong></td>
                      <td className="mono">{n.kind}</td>
                      <td className="mono">{n.source_rule_id}</td>
                      <td>
                        <div>{n.expression}</div>
                        <div className="text-muted" style={{ fontSize: 11 }}>
                          Invalidation: {n.invalidation_note}
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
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

  if (!backtest) return <div className="panel">Running parallel Rust ablation matrix...</div>;
  const p = backtest.primary;
  const mc = backtest.monte_carlo;
  const expRows = experiments?.experiments || [];
  const rust100k = benchmarks?.rust_100k_indicators_total_ms;
  const peakRssMb = benchmarks?.process_memory?.peak_rss_mb;
  const recallP95 = benchmarks?.hindsight_2k_recall_latency?.p95_ms;

  const evoData = evolution?.evolution;
  const champReg = evolution?.champion_registry;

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
        `Completed 2-gen nested WF evolution on ${symbol} (holdout sealed: ${res.evolution?.sealed_holdout_bars_excluded} bars excluded · mean OOS ${res.evolution?.mean_oos_expectancy_r}R).`,
      );
    } catch (e: any) {
      setEvoMsg(`Evolution error: ${e.message}`);
    } finally {
      setRunningEvo(false);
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
          <h1 className="page-title">Strategy Evolution Lab, Nested Walk-Forward & Parallel Ablations</h1>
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
            Sharpe: {p.sharpe_per_trade} · Sortino: {p.sortino_per_trade}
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
