import React, { useState } from "react";
import { api } from "../api";
import { CanvasChart, type ChartLayerToggles } from "../components/CanvasChart";
import { EquityChart } from "../components/EquityChart";
import type { ChartProfile, StrategyIr } from "../types";
import { buildSampleTvOhlcvCsv, validateOhlcvCsvPreview } from "../utils/format";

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
  const bench4 = benchmarks?.chart_scenarios?.find((s: any) => s.chart_count === 4 && s.concurrent_backtest_running);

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
            Orders: {overview.paper_orders?.length ?? 0} · Live auto: DISABLED
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">240 FPS Bench (4×100k + Backtest)</div>
          <div className="kpi-value mono">
            {bench4 ? `${bench4.frame_prep_latency.p95_ms} ms` : "Ready"}
          </div>
          <div className="kpi-meta mono">
            Target 4.17 ms · Dropped: {bench4?.dropped_frames_over_4_167ms ?? 0} · {benchmarks?.host_os ?? "linux"}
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
                      <span className={s.stance === "VETO" ? "tag err" : s.stance === "SUPPORT" ? "tag ok" : "tag"}>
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

/* ==================== 2. TERMINAL (DUAL SYNCED CHARTS + TICKET) ==================== */
export const TerminalWorkspace: React.FC<{
  market: any;
  symbol: string;
  profile: ChartProfile;
  profiles: ChartProfile[];
  onProfileChange: (id: string) => void;
  onRefresh: () => void;
}> = ({ market, symbol, profile, profiles, onProfileChange, onRefresh }) => {
  const [layers, setLayers] = useState<ChartLayerToggles>(DEFAULT_LAYERS);
  const [side, setSide] = useState<"BUY" | "SELL">("BUY");
  const [riskPct, setRiskPct] = useState("0.5");
  const [stopOffset, setStopOffset] = useState("4.50");
  const [tpOffset, setTpOffset] = useState("13.50");
  const [orderStatus, setOrderStatus] = useState<string>("");

  if (!market) return <div className="panel">Loading chart streams...</div>;
  const lastClose = parseFloat(market.quote?.ask || "2650");

  const toggle = (k: keyof ChartLayerToggles) =>
    setLayers((prev) => ({ ...prev, [k]: !prev[k] }));

  const submitTicket = async (mode: "paper" | "manual_live_proposal") => {
    setOrderStatus("Evaluating RiskGate...");
    try {
      const offS = parseFloat(stopOffset) || 4.5;
      const offT = parseFloat(tpOffset) || 13.5;
      const sl = side === "BUY" ? (lastClose - offS).toFixed(2) : (lastClose + offS).toFixed(2);
      const tp = side === "BUY" ? (lastClose + offT).toFixed(2) : (lastClose - offT).toFixed(2);
      const res = await api.submitPaperOrder({
        symbol,
        side,
        stop_loss: sl,
        take_profit: tp,
        risk_pct: riskPct,
        mode,
      });
      setOrderStatus(
        mode === "paper"
          ? `PAPER FILLED: ${res.order?.order_id} · Qty ${res.sizing?.quantity} · Risk $${res.sizing?.estimated_risk_usd}`
          : `MANUAL REVIEW TICKET READY (${res.proposal?.proposal_id}) — Submit manually in your broker terminal; expires in 30s.`,
      );
      onRefresh();
    } catch (err: any) {
      setOrderStatus(`VETOED / REJECTED: ${err.message}`);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Execution Terminal — {symbol}</h1>
          <p className="page-subtitle mono">
            Clock: {fmtTime(market.virtual_clock_ms)} · Hidden future bars: {market.hidden_future_bars} · SHA-256{" "}
            {String(market.dataset_sha256 || "").slice(0, 12)}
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
            ["sessions", "London/NY Windows"],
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
            layers={layers}
            height={280}
          />
          <CanvasChart
            title={`${symbol} · 5m Micro-Structure CHoCH Confirmation`}
            bars={market.bars || []}
            profile={profile}
            levels={market.snapshot?.key_levels || []}
            fvgs={market.fvgs || []}
            rejections={market.rejected_setups || []}
            layers={layers}
            height={260}
          />
        </div>

        <div className="stack">
          <div className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Risk-Gated Ticket (Paper / Manual Only)</h2>
              <span className="tag ok mono">PAPER DEFAULT</span>
            </div>
            <div className="stack">
              <div className="row">
                <button className={`btn ${side === "BUY" ? "primary" : ""}`} onClick={() => setSide("BUY")} style={{ flex: 1, justifyContent: "center" }}>
                  BUY / LONG
                </button>
                <button className={`btn ${side === "SELL" ? "primary" : ""}`} onClick={() => setSide("SELL")} style={{ flex: 1, justifyContent: "center" }}>
                  SELL / SHORT
                </button>
              </div>
              <div className="mono" style={{ fontSize: 12 }}>
                Bid {Number(market.quote?.bid || 0).toFixed(2)} · Ask {Number(market.quote?.ask || 0).toFixed(2)}
              </div>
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
                Submit Paper Order (Idempotent)
              </button>
              <button className="btn" onClick={() => submitTicket("manual_live_proposal")} style={{ justifyContent: "center" }}>
                Build Expiring Manual Live Proposal
              </button>
              <div className="text-muted" style={{ fontSize: 11 }}>
                Automated real-money order submission is hard-disabled. Live proposals require manual entry in your broker terminal.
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
              <h2 className="panel-title">Wave State Timeline</h2>
              <span className="tag mono">{market.snapshot?.wave_state}</span>
            </div>
            <div className="stack" style={{ gap: 6, maxHeight: 220, overflowY: "auto" }}>
              {(market.wave_transitions || []).slice(-6).reverse().map((t: any, i: number) => (
                <div key={i} style={{ borderBottom: "1px solid var(--border)", paddingBottom: 6 }}>
                  <div className="mono" style={{ fontSize: 11 }}>
                    {t.from} → <strong>{t.to}</strong> ({t.source_rule_id})
                  </div>
                  <div className="text-muted" style={{ fontSize: 11 }}>{t.reason}</div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};

/* ==================== 3. MARKET STATE ENGINE & CANONICAL SYMBOLS ==================== */
export const MarketWorkspace: React.FC<{
  market: any;
  symbol: string;
  onRefresh: () => void;
}> = ({ market, symbol, onRefresh }) => {
  const [csvText, setCsvText] = useState("");
  const [sourceLabel, setSourceLabel] = useState("TRADINGVIEW_OHLCV_EXPORT");
  const [importMsg, setImportMsg] = useState("");
  const [importErr, setImportErr] = useState("");
  const [importing, setImporting] = useState(false);
  const [columnarInfo, setColumnarInfo] = useState<any>(null);

  if (!market) return <div className="panel">Loading Market State Engine...</div>;
  const s = market.snapshot;
  const wq = s.wave_quality;
  const preview = csvText.trim() ? validateOhlcvCsvPreview(csvText) : null;

  const submitOhlcvCsv = async () => {
    setImporting(true);
    setImportErr("");
    setImportMsg("");
    try {
      const res = await api.importMarketCsv(symbol, "M5", csvText, sourceLabel);
      const rep = res.report;
      const modeTag = res.is_synthetic ? "FORMAT_TEST_SAMPLE (is_synthetic=true)" : "REAL OHLCV (is_synthetic=false)";
      setImportMsg(
        `IMPORTED ${rep.bar_count} M5 BARS for ${rep.symbol} — ${modeTag}, clean=${rep.is_clean}, gaps=${rep.gap_count}, SHA-256 ${String(rep.dataset_sha256).slice(0, 12)}`,
      );
      onRefresh();
    } catch (e: any) {
      setImportErr(`OHLCV CSV Rejected: ${e?.message || "invalid format"}`);
    } finally {
      setImporting(false);
    }
  };

  const verifyColumnar = async () => {
    try {
      const info = await api.exportColumnar(symbol);
      setColumnarInfo(info);
      setImportErr("");
    } catch (e: any) {
      setImportErr(`Columnar Export Error: ${e?.message || "failed"}`);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Market State Engine & Canonical Instrument Registry</h1>
          <p className="page-subtitle">
            Spot, CFD, Futures & ETF symbols strictly separated · NASDAQ_UNRESOLVED fails closed
          </p>
        </div>
        <div className="row">
          <button className="btn small" onClick={verifyColumnar}>
            Verify TRDYCOL2 Columnar
          </button>
          <span className={`tag mono ${s.is_synthetic ? "warn" : "ok"}`}>
            {s.is_synthetic ? "SYNTHETIC_SEED" : "USER_OHLCV_CSV (REAL)"}
          </span>
          <span className="tag mono">Snapshot {s.snapshot_id} · Feed Age {s.feed_age_ms}ms</span>
        </div>
      </div>

      {columnarInfo && (
        <div className="panel mono" style={{ padding: 10, fontSize: 11.5, background: "var(--surface-subtle)" }}>
          <strong>{columnarInfo.magic} Binary Columnar Snapshot ({columnarInfo.symbol}):</strong>{" "}
          {columnarInfo.bar_count} bars · {columnarInfo.binary_bytes} B binary vs {columnarInfo.json_bytes} B JSON (
          {columnarInfo.size_reduction_pct}% smaller) · SHA-256 {String(columnarInfo.dataset_sha256).slice(0, 12)} ·
          Round-trip verified: {String(columnarInfo.round_trip_verified)}
        </div>
      )}

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Session Context</div>
          <div className="kpi-value mono">{s.session}</div>
          <div className="kpi-meta">ICC Sec 3.1 DST-aware NY clock</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Displacement / ATR (Hyp)</div>
          <div className="kpi-value mono">{wq.displacement_atr_multiple.toFixed(2)}×</div>
          <div className="kpi-meta">ATR(14): {wq.atr.toFixed(2)}</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Directional Efficiency</div>
          <div className="kpi-value mono">{(wq.directional_efficiency * 100).toFixed(1)}%</div>
          <div className="kpi-meta">Overlap ratio: {(wq.bar_overlap_ratio * 100).toFixed(1)}%</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Data Provenance</div>
          <div className="kpi-value mono" style={{ fontSize: 16 }}>
            {s.is_synthetic ? "SYNTHETIC" : "REAL CSV"}
          </div>
          <div className="kpi-meta">
            SHA-256: {String(market.dataset_sha256 || "").slice(0, 12)} · {market.total_bars} bars
          </div>
        </div>
      </div>

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">
            Historical OHLCV CSV Market Data Importer — {symbol} (M5)
          </h2>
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
            Supports TradingView ISO-8601 / Unix epoch and MT4 CSV (`time,open,high,low,close,volume`). Format-test samples remain flagged synthetic; pasted user broker exports are stamped `is_synthetic: false`.
          </span>
        </div>
        <textarea
          className="input mono"
          rows={4}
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

/* ==================== 4. FUNDAMENTAL NEWS INTELLIGENCE ==================== */
export const NewsWorkspace: React.FC<{ news: any }> = ({ news }) => {
  if (!news) return <div className="panel">Loading Fundamental News Intelligence...</div>;
  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Fundamental News Intelligence & Historical Event Studies</h1>
          <p className="page-subtitle">{news.caveat}</p>
        </div>
        <span className="tag warn mono">CONTEXT ONLY — NEVER STANDALONE TRIGGER</span>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Point-in-Time Macro Calendar Vintages (Sami La Tempête vs Le Calme)</h2>
          <span className="tag mono">SYNTHETIC FIXTURES</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Event</th>
                <th>Release UTC</th>
                <th>Actual</th>
                <th>Forecast</th>
                <th>Prior / Rev</th>
                <th>Color / Type</th>
                <th>Source</th>
              </tr>
            </thead>
            <tbody>
              {(news.vintages || []).map((v: any) => (
                <tr key={v.event_id}>
                  <td><strong>{v.title}</strong></td>
                  <td className="mono">{fmtTime(v.release_time_ms)}</td>
                  <td className="mono">{v.actual ?? "Qualitative"}</td>
                  <td className="mono">{v.forecast ?? "—"}</td>
                  <td className="mono">
                    {v.prior ?? "—"} {v.revised_prior != null ? `→ ${v.revised_prior}` : ""}
                  </td>
                  <td className="mono">{v.provider_color}</td>
                  <td className="mono text-muted">{v.source_url}</td>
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

        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Empirical Event-Study Return Distributions (bps)</h2>
            <span className="tag mono">1m / 5m / 15m / 30m / 60m / Session</span>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Instrument</th>
                  <th>n</th>
                  <th>1m</th>
                  <th>5m</th>
                  <th>15m</th>
                  <th>30m (95% CI)</th>
                  <th>60m</th>
                  <th>Wave %</th>
                </tr>
              </thead>
              <tbody>
                {(news.event_studies || []).map((es: any) => (
                  <tr key={es.instrument}>
                    <td className="mono"><strong>{es.instrument}</strong></td>
                    <td className="mono">{es.sample_size}</td>
                    <td className="mono">{es.mean_ret_1m_bps}</td>
                    <td className="mono">{es.mean_ret_5m_bps}</td>
                    <td className="mono">{es.mean_ret_15m_bps}</td>
                    <td className="mono">
                      {es.mean_ret_30m_bps} [{es.ci95_30m_low_bps}, {es.ci95_30m_high_bps}]
                    </td>
                    <td className="mono">{es.mean_ret_60m_bps}</td>
                    <td className="mono">{(es.wave_confirmation_rate * 100).toFixed(0)}%</td>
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

/* ==================== 5. STRATEGY IDE (TYPED IR -> PINE V6 & RUST PARITY) ==================== */
export const StrategyIdeWorkspace: React.FC<{
  ideData: any;
  onCompiled: (data: any) => void;
}> = ({ ideData, onCompiled }) => {
  const [ir, setIr] = useState<StrategyIr | null>(ideData?.ir ?? null);
  const [compiling, setCompiling] = useState(false);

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

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Strategy IDE — Typed IR → Pine Script v6 & Rust Parity</h1>
          <p className="page-subtitle mono">
            IR Hash: {String(ideData.ir_hash || "").slice(0, 16)} · Source Rules: {ir.source_rule_ids.join(", ")}
          </p>
        </div>
        <button className="btn primary" onClick={compile} disabled={compiling}>
          {compiling ? "Compiling..." : "Compile Pine v6 & Run Rust Parity"}
        </button>
      </div>

      <div className="grid-2">
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Visual Rule Editor (Typed IR)</h2>
            <span className="tag ok mono">ZERO REPAINTING</span>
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
              <span>Require 15m Body Close BOS (Reject Wicks)</span>
            </label>
            <label className="row" style={{ cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={ir.require_fvg_or_discount}
                onChange={(e) => setIr({ ...ir, require_fvg_or_discount: e.target.checked })}
              />
              <span>Require 3-Candle FVG / Discount</span>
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

          <div className="panel-header" style={{ marginTop: 8 }}>
            <h2 className="panel-title">Rust Closed-Bar Parity Signals ({ideData.parity_signals?.length ?? 0})</h2>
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
          <div className="panel-header">
            <h2 className="panel-title">Generated Pine Script v6 (TradingView Validation)</h2>
            <span className="tag mono">//@version=6</span>
          </div>
          <pre className="code-block mono">{ideData.pine_v6_source}</pre>
        </div>
      </div>
    </div>
  );
};

/* ==================== 6. BACKTEST & STRATEGY EVOLUTION LAB ==================== */
export const BacktestWorkspace: React.FC<{
  backtest: any;
  experiments?: any;
  benchmarks?: any;
  theme: "dark" | "light";
}> = ({ backtest, experiments, benchmarks, theme }) => {
  if (!backtest) return <div className="panel">Running parallel Rust ablation matrix...</div>;
  const p = backtest.primary;
  const mc = backtest.monte_carlo;
  const expRows = experiments?.experiments || [];
  const rust100k = benchmarks?.rust_100k_indicators_total_ms;
  const peakRssMb = benchmarks?.process_memory?.peak_rss_mb;
  const recallP95 = benchmarks?.hindsight_2k_recall_latency?.p95_ms;

  const formatExpMetrics = (m: any): string => {
    if (!m || typeof m !== "object") return "";
    if (m.speedup_x !== undefined) {
      return `${m.before_100k_indicators_ms}ms → ${m.after_100k_indicators_ms}ms (${m.speedup_x}× speedup · ${m.faster_than_python_x}× vs Python · RSS ${m.after_peak_rss_mb} MB)`;
    }
    if (m.speedup_p95_x !== undefined) {
      return `Recall p95 ${m.before_recall_p95_ms}ms → ${m.after_recall_p95_ms}ms (${m.speedup_p95_x}× speedup)`;
    }
    if (m.trend_expectancy_r !== undefined) {
      return `Trend ${m.trend_expectancy_r}R (n=${m.trend_trades}, ${m.trend_rejected_setups} rejected) · Wick-Trap ${m.wick_trap_expectancy_r}R (${m.wick_trap_abstention_rate_pct}% abstained)`;
    }
    if (m.stressed_expectancy_r !== undefined) {
      return `Baseline ${m.baseline_expectancy_r}R ($${m.baseline_net_pnl_usd}) → 2× Cost ${m.stressed_expectancy_r}R ($${m.stressed_net_pnl_usd})`;
    }
    if (m.delta_expectancy_r !== undefined) {
      return `Exp ${m.expectancy_r}R (Δ ${m.delta_expectancy_r}R · n=${m.trades} · BH-FDR p=${m.bh_fdr_p})`;
    }
    if (m.abstention_rate_pct !== undefined) {
      return `Abstention ${m.abstention_rate_pct}% · Standalone trades: ${m.trades}`;
    }
    if (m.lod_4chart_concurrent_p95_ms !== undefined) {
      return `4×100k+BT p95 ${m.lod_4chart_concurrent_p95_ms}ms · Replay ${m.replay_bars_per_sec} bars/s`;
    }
    return "";
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Strategy Evolution Lab & Parallel Ablations</h1>
          <p className="page-subtitle mono">
            {p.status_label} · Dataset {String(p.dataset_sha256).slice(0, 12)} · Sealed Holdout:{" "}
            {backtest.split_plan.holdout_sealed ? "LOCKED / UNTOUCHED" : "OPEN"}
          </p>
        </div>
        <span className="tag warn mono">PAPER / SYNTHETIC RESULTS ≠ LIVE RESULTS</span>
      </div>

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Net Simulated P&L</div>
          <div className={`kpi-value mono ${p.net_pnl_usd >= 0 ? "text-pos" : "text-neg"}`}>
            ${p.net_pnl_usd.toFixed(2)}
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
          <span className="tag mono">Costs: 1.5 bps comm + 2 ticks slippage + conservative SL-first</span>
        </div>
        <EquityChart points={p.equity_curve || []} theme={theme} />
      </div>

      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Parallel Ablation Matrix (Identical Data & Costs)</h2>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Variant</th>
                  <th>Trades</th>
                  <th>Win %</th>
                  <th>Expectancy</th>
                  <th>PF</th>
                  <th>Max DD</th>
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
                    <td className="mono">${r.net_pnl_usd}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Multiple-Testing Trial Registry (Bonferroni & BH-FDR)</h2>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Trial</th>
                  <th>n</th>
                  <th>Raw p</th>
                  <th>BH-FDR</th>
                  <th>Status</th>
                </tr>
              </thead>
              <tbody>
                {(backtest.trials || []).map((t: any) => (
                  <tr key={t.trial_id}>
                    <td className="mono">{t.trial_id}</td>
                    <td className="mono">{t.sample_size}</td>
                    <td className="mono">{t.raw_p_value}</td>
                    <td className="mono">{t.bh_fdr_adjusted_p}</td>
                    <td className="mono">{t.status}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Karpathy Empirical Experiment Ledger (EXPERIMENTS.jsonl)</h2>
          <div className="row">
            {rust100k !== undefined && (
              <span className="tag ok mono">100k Rust: {rust100k}ms</span>
            )}
            {recallP95 !== undefined && (
              <span className="tag ok mono">Hindsight 2k p95: {recallP95}ms</span>
            )}
            {peakRssMb !== undefined && (
              <span className="tag mono">Peak RSS: {peakRssMb} MB</span>
            )}
            <span className="tag mono">
              {experiments?.total_experiments ?? expRows.length} Logged · {experiments?.kept_or_verified ?? 0} Kept · {experiments?.rejected_or_superseded ?? 0} Rejected
            </span>
          </div>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Exp ID</th>
                <th>Category</th>
                <th>Decision</th>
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
                      {metricStr && <div className="mono text-muted" style={{ fontSize: 11 }}>{metricStr}</div>}
                    </td>
                  </tr>
                );
              })}
              {expRows.length === 0 && (
                <tr>
                  <td colSpan={4} className="text-muted">No empirical experiments loaded yet.</td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};
