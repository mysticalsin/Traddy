import React, { useState } from "react";
import { api } from "../api";
import { CanvasChart } from "../components/CanvasChart";
import { KnowledgeGraphSvg } from "../components/KnowledgeGraphSvg";
import { DEFAULT_LAYERS } from "./WorkspacesPrimary";
import type { ChartProfile } from "../types";
import { formatUsdSigned } from "../utils/format";

/* ==================== 7. REPLAY STUDIO (MARKET DIGITAL TWIN) ==================== */
export const ReplayWorkspace: React.FC<{
  market: any;
  symbol: string;
  profile: ChartProfile;
  onRefresh: () => void;
}> = ({ market, symbol, profile, onRefresh }) => {
  const [blindMode, setBlindMode] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [statusNote, setStatusNote] = useState("");

  React.useEffect(() => {
    if (!playing) return;
    const id = setInterval(async () => {
      await api.replayControl({ action: "step", symbol, steps: 1 });
      onRefresh();
    }, 900);
    return () => clearInterval(id);
  }, [playing, symbol, onRefresh]);

  if (!market) return <div className="panel">Loading Market Digital Twin...</div>;

  const ctrl = async (action: string, extra: Record<string, unknown> = {}) => {
    const res = await api.replayControl({ action, symbol, ...extra });
    setStatusNote(`Twin ${action} → bar ${res.cursor_index}/${res.total_bars}`);
    onRefresh();
  };

  const quickSimOrder = async (side: "BUY" | "SELL") => {
    const px = parseFloat(market.quote?.ask || "2650");
    try {
      const res = await api.submitPaperOrder({
        symbol,
        side,
        stop_loss: (side === "BUY" ? px - 4.5 : px + 4.5).toFixed(2),
        take_profit: (side === "BUY" ? px + 13.5 : px - 13.5).toFixed(2),
        risk_pct: "0.5",
        mode: "paper",
      });
      setStatusNote(`Simulated ${side} filled @ ${px.toFixed(2)} (${res.order?.order_id})`);
      onRefresh();
    } catch (e: any) {
      setStatusNote(`RiskGate Veto: ${e.message}`);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Replay Studio — Market Digital Twin (TradeZella-Inspired)</h1>
          <p className="page-subtitle mono">
            {blindMode ? "BLIND PRACTICE MODE (Symbol & Clock Masked)" : `${symbol} · Virtual Bar ${market.cursor_index}/${market.total_bars}`} · Future bars strictly hidden: {market.hidden_future_bars}
          </p>
        </div>
        <div className="row">
          <button className={`btn ${blindMode ? "primary" : ""}`} onClick={() => setBlindMode((b) => !b)}>
            {blindMode ? "Blind Practice: ON" : "Guided Blind Practice"}
          </button>
          <button className="btn" onClick={() => ctrl("checkpoint")}>Checkpoint</button>
          <button className="btn" onClick={() => ctrl("restore")}>Restore</button>
        </div>
      </div>

      <div className="panel row" style={{ justifyContent: "space-between" }}>
        <div className="row">
          <button className="btn primary" onClick={() => setPlaying((p) => !p)}>
            {playing ? "Pause" : "Play Twin"}
          </button>
          <button className="btn" onClick={() => ctrl("step", { steps: 1 })}>Step +1 Bar (5m)</button>
          <button className="btn" onClick={() => ctrl("step", { steps: 3 })}>Step +15m (3 Bars)</button>
          <button className="btn" onClick={() => ctrl("reset")}>Reset</button>
        </div>
        <div className="row">
          <label className="mono text-muted" htmlFor="seek-scrubber" style={{ fontSize: 11 }}>Seek:</label>
          <input
            id="seek-scrubber"
            type="range"
            min={30}
            max={Math.max(31, market.total_bars - 1)}
            value={market.cursor_index}
            onChange={(e) => ctrl("seek", { index: Number(e.target.value) })}
            style={{ width: 200 }}
          />
          <button className="btn" onClick={() => quickSimOrder("BUY")}>Sim Buy</button>
          <button className="btn" onClick={() => quickSimOrder("SELL")}>Sim Sell</button>
        </div>
      </div>

      {statusNote && <div className="mono text-muted" style={{ fontSize: 11 }}>{statusNote}</div>}

      <CanvasChart
        title={blindMode ? "BLIND PRACTICE SCENARIO · 5m Synchronized Replay" : `${symbol} · 5m Digital Twin Replay (Future Hidden)`}
        bars={market.bars || []}
        profile={profile}
        levels={market.snapshot?.key_levels || []}
        fvgs={market.fvgs || []}
        rejections={market.rejected_setups || []}
        layers={DEFAULT_LAYERS}
        height={390}
      />
    </div>
  );
};

/* ==================== 8. JOURNAL & AI TRADING COACH ==================== */
const SAMPLE_BROKER_CSV = `timestamp,symbol,side,qty,entry_price,exit_price,commission,net_pnl,notes
2026-12-18T14:35:00Z,XAUUSD,BUY,0.20,2651.20,2664.80,1.60,270.40,NY Open 15m BOS + FVG + 5m CHoCH
2026-12-19T13:10:00Z,MNQ,SELL,1,21185.00,21198.50,1.24,-28.24,Stopped behind local creator
2026-12-22T14:40:00Z,XAUUSD,BUY,0.20,2658.40,2673.90,1.60,308.40,TP1 50% + Runner to HTF target`;

export const JournalWorkspace: React.FC<{
  backtest: any;
  actualFills?: any;
  onRefreshActualFills?: () => void;
}> = ({ backtest, actualFills, onRefreshActualFills }) => {
  const [filterSession, setFilterSession] = useState("ALL");
  const [accountAlias, setAccountAlias] = useState("FTMO-Live-Review");
  const [csvText, setCsvText] = useState("");
  const [importMsg, setImportMsg] = useState("");

  if (!backtest) return <div className="panel">Loading Trade Journal & AI Coach...</div>;
  const p = backtest.primary;
  const trades = (p.trades || []).filter((t: any) => filterSession === "ALL" || t.session === filterSession);
  const importedRows = actualFills?.fills || [];

  const handleImportCsv = async () => {
    if (!csvText.trim()) {
      setImportMsg("Paste broker fill CSV rows or click 'Load Sample CSV' first.");
      return;
    }
    try {
      const res = await api.importJournalCsv(csvText, accountAlias);
      setImportMsg(
        `Imported ${res.added} ACTUAL_BROKER_IMPORT fills (net $${res.summary?.total_net_pnl_usd ?? "0.00"}${
          res.errors?.length ? `, ${res.errors.length} skipped rows` : ""
        }).`,
      );
      if (onRefreshActualFills) onRefreshActualFills();
    } catch (e: any) {
      setImportMsg(`Import error: ${e.message}`);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Trading Journal & AI Trading Coach</h1>
          <p className="page-subtitle">
            TradeZella-inspired daily P&L calendar, MAE/MFE attribution, Actual Broker CSV import, and ICC coaching drills
          </p>
        </div>
        <select className="select" value={filterSession} onChange={(e) => setFilterSession(e.target.value)}>
          <option value="ALL">All Sessions</option>
          <option value="LONDON_OPEN">London Open (~08:00 EST)</option>
          <option value="NEW_YORK_OPEN">New York Open (~09:30 EST)</option>
          <option value="LONDON_NY_OVERLAP">London/NY Overlap</option>
        </select>
      </div>

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Avg Win / Loss (R)</div>
          <div className="kpi-value mono">+{p.avg_win_r}R / {p.avg_loss_r}R</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Avg MFE / MAE (R)</div>
          <div className="kpi-value mono">{p.avg_mfe_r}R / {p.avg_mae_r}R</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Win / Loss Streaks</div>
          <div className="kpi-value mono">{p.longest_win_streak}W / {p.longest_loss_streak}L</div>
        </div>
        <div className="panel">
          <div className="kpi-label">Journal Provenance</div>
          <div className="kpi-value mono">{importedRows.length > 0 ? "SEGREGATED" : "SIMULATED"}</div>
          <div className="kpi-meta mono">
            {importedRows.length} Actual CSV · {trades.length} Synthetic
          </div>
        </div>
      </div>

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Actual Broker Fill CSV Importer</h2>
          <span className="tag ok mono">ACTUAL_BROKER_IMPORT (NEVER MIXED WITH SYNTHETIC)</span>
        </div>
        <div className="row" style={{ gap: 8 }}>
          <input
            aria-label="Broker Account Alias"
            className="input mono"
            style={{ width: 220 }}
            value={accountAlias}
            onChange={(e) => setAccountAlias(e.target.value)}
            placeholder="Account Alias"
          />
          <button className="btn small" onClick={() => setCsvText(SAMPLE_BROKER_CSV)}>
            Load Sample CSV
          </button>
          <button className="btn small primary" onClick={handleImportCsv}>
            Import Actual Fills
          </button>
          {actualFills && actualFills.imported_count > 0 && (
            <span className="tag mono">
              Actual Net: ${actualFills.total_net_pnl_usd} · Win Rate {Number(actualFills.win_rate_pct).toFixed(1)}%
            </span>
          )}
        </div>
        <textarea
          aria-label="Broker Fill CSV Input"
          className="input mono"
          rows={4}
          style={{ width: "100%", fontSize: 11, resize: "vertical" }}
          placeholder="timestamp,symbol,side,qty,entry_price,exit_price,commission,net_pnl,notes"
          value={csvText}
          onChange={(e) => setCsvText(e.target.value)}
        />
        {importMsg && (
          <div className="mono text-muted" style={{ fontSize: 11 }}>
            {importMsg}
          </div>
        )}
        {importedRows.length > 0 && (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Fill ID</th>
                  <th>Provenance</th>
                  <th>Account</th>
                  <th>Timestamp</th>
                  <th>Symbol</th>
                  <th>Side</th>
                  <th>Entry → Exit</th>
                  <th>Comm</th>
                  <th>Net P&L</th>
                  <th>Notes</th>
                </tr>
              </thead>
              <tbody>
                {importedRows.map((f: any) => (
                  <tr key={f.fill_id}>
                    <td className="mono">{f.fill_id}</td>
                    <td><span className="tag ok mono">{f.provenance}</span></td>
                    <td className="mono">{f.account_alias}</td>
                    <td className="mono">{f.timestamp}</td>
                    <td className="mono"><strong>{f.symbol}</strong></td>
                    <td className="mono">{f.side}</td>
                    <td className="mono">{f.entry_price} → {f.exit_price}</td>
                    <td className="mono">${Number(f.commission_usd).toFixed(2)}</td>
                    <td className={`mono ${Number(f.net_pnl_usd) >= 0 ? "text-pos" : "text-neg"}`}>
                      {Number(f.net_pnl_usd) < 0 ? `-$${Math.abs(Number(f.net_pnl_usd)).toFixed(2)}` : `$${Number(f.net_pnl_usd).toFixed(2)}`}
                    </td>
                    <td className="text-muted">{f.notes}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Daily P&L Calendar (Synthetic Simulation)</h2>
          <span className="tag warn mono">SYNTHETIC_SIMULATION</span>
        </div>
        <div className="cal-grid">
          {(p.daily_calendar || []).map((c: any) => (
            <div key={c.date_utc} className={`cal-cell ${c.net_pnl_usd >= 0 ? "pos" : "neg"}`}>
              <div className="mono text-muted" style={{ fontSize: 10.5 }}>{c.date_utc}</div>
              <div className={`mono ${c.net_pnl_usd >= 0 ? "text-pos" : "text-neg"}`} style={{ fontSize: 15, fontWeight: 600 }}>
                {c.net_pnl_usd >= 0 ? "+" : ""}${c.net_pnl_usd.toFixed(2)}
              </div>
              <div className="mono text-muted" style={{ fontSize: 10.5 }}>
                {c.trade_count} trades · {c.win_count}W
              </div>
            </div>
          ))}
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">AI Trading Coach — Rule Adherence Diagnostics</h2>
          <span className="tag mono">OBSERVATION vs INFERENCE SEPARATED</span>
        </div>
        <div className="grid-3" style={{ marginBottom: 0 }}>
          {(backtest.coach_findings || []).map((f: any) => (
            <div key={f.finding_id} className="panel" style={{ background: "var(--surface-subtle)" }}>
              <div className="row" style={{ justifyContent: "space-between", marginBottom: 6 }}>
                <span className="tag mono">{f.category}</span>
                <span className="mono text-muted" style={{ fontSize: 10.5 }}>{f.source_rule_id}</span>
              </div>
              <div style={{ marginBottom: 6 }}><strong>Observation:</strong> {f.observation}</div>
              <div className="text-muted" style={{ marginBottom: 6 }}><strong>Inference:</strong> {f.inference}</div>
              <div className="mono" style={{ fontSize: 11 }}><strong>Drill:</strong> {f.recommended_drill}</div>
            </div>
          ))}
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Simulated Trade Log ({trades.length})</h2>
          <span className="tag warn mono">SYNTHETIC_SIMULATION</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>ID</th>
                <th>Side</th>
                <th>Session</th>
                <th>Entry → Exit</th>
                <th>R-Mult</th>
                <th>MAE / MFE</th>
                <th>Exit Reason</th>
                <th>Net P&L</th>
              </tr>
            </thead>
            <tbody>
              {trades.map((t: any) => (
                <tr key={t.trade_id}>
                  <td className="mono">{t.trade_id}</td>
                  <td className="mono">{t.side}</td>
                  <td className="mono">{t.session}</td>
                  <td className="mono">{t.entry_price} → {t.exit_price}</td>
                  <td className={`mono ${t.r_multiple >= 0 ? "text-pos" : "text-neg"}`}>{t.r_multiple}R</td>
                  <td className="mono">{t.mae_r}R / {t.mfe_r}R</td>
                  <td className="mono">{t.exit_reason}</td>
                  <td className={`mono ${Number(t.net_pnl_usd) >= 0 ? "text-pos" : "text-neg"}`}>${t.net_pnl_usd}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};

/* ==================== 9. FUNDED ACCOUNT CENTER ==================== */
export const FundedAccountsWorkspace: React.FC<{
  funded: any;
  adapterStatus: any;
  onRefreshAdapterStatus: () => void;
}> = ({ funded, adapterStatus, onRefreshAdapterStatus }) => {
  const [bridgeMsg, setBridgeMsg] = useState("");
  const [busy, setBusy] = useState(false);

  if (!funded) return <div className="panel">Loading Funded Account Center...</div>;

  const sendSampleTvAlert = async () => {
    setBusy(true);
    setBridgeMsg("");
    try {
      const now = Date.now();
      const res = await api.sendTvAlert({
        event_id: `TV-UI-${now}`,
        bar_time_ms: now - 400,
        arrival_time_ms: now,
        strategy_hash: "icc-canonical-v1",
        symbol: "XAUUSD",
        feed: "OANDA",
        side: "BUY",
        signal_price: "2654.20",
        stop_loss: "2649.00",
        take_profit: "2669.80",
        evidence_id: "ICC-R05",
        is_closed_bar: true,
      });
      setBridgeMsg(
        `TV FORWARD-PAPER ALERT ACCEPTED (${res.alert?.event_id}) · Mode: PAPER_LEDGER_ONLY · Total accepted: ${res.accepted_count}`,
      );
      onRefreshAdapterStatus();
    } catch (e: any) {
      setBridgeMsg(`TV Alert Rejected: ${e?.message || "invalid"}`);
    } finally {
      setBusy(false);
    }
  };

  const sendSampleMt5Snapshot = async () => {
    setBusy(true);
    setBridgeMsg("");
    try {
      const res = await api.sendMtSnapshot({
        adapter: "mt5-mql5-readonly",
        timestamp_utc: Math.floor(Date.now() / 1000),
        account_type: "BROKER_DEMO",
        currency: "USD",
        symbol: "XAUUSD",
        bid: "2654.00",
        ask: "2654.20",
        balance: "100000.00",
        equity: "100184.50",
        open_orders: 0,
        read_only: true,
      });
      setBridgeMsg(
        `MT5 READ-ONLY SNAPSHOT RECORDED (${res.snapshot?.adapter} · ${res.snapshot?.account_type} · Equity ${formatUsdSigned(res.snapshot?.equity)}) · Total WAL snapshots: ${res.total_snapshots}`,
      );
      onRefreshAdapterStatus();
    } catch (e: any) {
      setBridgeMsg(`MT5 Snapshot Rejected: ${e?.message || "invalid"}`);
    } finally {
      setBusy(false);
    }
  };

  const tvAlerts = adapterStatus?.forward_tv_alerts?.accepted || [];
  const mtSnaps = adapterStatus?.mt_readonly_snapshots?.recent || [];

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Funded Account Center & Broker Adapter Registry</h1>
          <p className="page-subtitle">
            Fail-closed provider compliance · Unknown policy locks to ObservationOnly · No cross-firm copying
          </p>
        </div>
        <span className="tag err mono">TOPSTEP REMOTE ORDER TRIGGERS: HARD DENIED</span>
      </div>

      <div className="panel" style={{ borderColor: "var(--warning)" }}>
        <div className="mono" style={{ fontSize: 12 }}>
          <strong>MANDATORY V4 TOPSTEP COMPLIANCE OVERRIDE</strong> — Source verified 2026-12-25:{" "}
          {funded.topstep_mandatory_override?.source_url} · ProjectX API is separately billed and simulated-eligible only (never Live Funded). Personal device required: Cloudflare & GrokBot MCP strictly block order routing/triggering.
        </div>
      </div>

      <div className="panel stack">
        <div className="panel-header">
          <h2 className="panel-title">Live Forward-Paper TV Alert & MT4/MT5 Read-Only Bridge (SQLite WAL)</h2>
          <div className="row">
            <button className="btn small" disabled={busy} onClick={sendSampleTvAlert}>
              Test Closed-Bar TV Paper Alert
            </button>
            <button className="btn small primary" disabled={busy} onClick={sendSampleMt5Snapshot}>
              Test MT5 Read-Only Snapshot
            </button>
          </div>
        </div>
        {bridgeMsg && (
          <div className="panel mono text-pos" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
            {bridgeMsg}
          </div>
        )}
        <div className="grid-2" style={{ marginBottom: 0 }}>
          <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
            <div className="kpi-label">TradingView Forward Paper Ledger</div>
            <div className="kpi-value mono" style={{ fontSize: 18 }}>
              {adapterStatus?.forward_tv_alerts?.accepted_count ?? 0} accepted /{" "}
              {adapterStatus?.forward_tv_alerts?.rejected_count ?? 0} rejected
            </div>
            <div className="kpi-meta">
              POST /api/adapter/tv-alert · Closed-bar + deduplicated · Paper-only
            </div>
            {tvAlerts.length > 0 && (
              <div className="mono" style={{ marginTop: 8, fontSize: 11 }}>
                Latest: {tvAlerts[tvAlerts.length - 1].event_id} · {tvAlerts[tvAlerts.length - 1].side}{" "}
                {tvAlerts[tvAlerts.length - 1].symbol} @ {tvAlerts[tvAlerts.length - 1].signal_price}
              </div>
            )}
          </div>
          <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
            <div className="kpi-label">MetaTrader 4/5 Read-Only Snapshots</div>
            <div className="kpi-value mono" style={{ fontSize: 18 }}>
              {adapterStatus?.mt_readonly_snapshots?.count ?? 0} persisted
            </div>
            <div className="kpi-meta">
              POST /api/adapter/mt-snapshot · TraddyReadOnlyExporter.mq4 / .mq5 (read_only=true enforced)
            </div>
            {mtSnaps.length > 0 && (
              <div className="mono" style={{ marginTop: 8, fontSize: 11 }}>
                Latest: {mtSnaps[0].adapter} · {mtSnaps[0].symbol} · Balance {formatUsdSigned(mtSnaps[0].balance)} · Equity{" "}
                {formatUsdSigned(mtSnaps[0].equity)}
              </div>
            )}
          </div>
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Versioned Account & Prop-Firm Policies</h2>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Account ID</th>
                <th>Firm / Terminal</th>
                <th>Stage</th>
                <th>Review Status</th>
                <th>Remote MCP Orders</th>
                <th>Limits (Daily / DD)</th>
                <th>Compliance Notes</th>
              </tr>
            </thead>
            <tbody>
              {(funded.policies || []).map((p: any) => (
                <tr key={p.account_id}>
                  <td className="mono"><strong>{p.account_id}</strong></td>
                  <td>{p.firm} · {p.terminal}</td>
                  <td className="mono">{p.stage}</td>
                  <td>
                    <span className={p.review_status === "VERIFIED_USER_SIGNED" ? "tag ok" : "tag warn"}>
                      {p.review_status}
                    </span>
                  </td>
                  <td className="mono text-neg">{p.remote_mcp_order_trigger_allowed ? "ALLOWED" : "DENIED"}</td>
                  <td className="mono">
                    {p.daily_loss_limit_usd ? `$${p.daily_loss_limit_usd}` : "UNSET (LOCKED)"} /{" "}
                    {p.trailing_drawdown_limit_usd ? `$${p.trailing_drawdown_limit_usd}` : "UNSET"}
                  </td>
                  <td className="text-muted">{p.notes}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Broker & Terminal Adapters</h2>
          <span className="tag ok mono">ZERO LIVE ORDER ENDPOINTS</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Adapter</th>
                <th>Protocol</th>
                <th>Status</th>
                <th>Read-Only</th>
                <th>Paper Sim</th>
                <th>Live Endpoint</th>
              </tr>
            </thead>
            <tbody>
              {(funded.adapters || []).map((a: any) => (
                <tr key={a.id}>
                  <td><strong>{a.name}</strong></td>
                  <td className="mono">{a.protocol}</td>
                  <td className="mono">{a.status}</td>
                  <td className="mono">{a.read_only_supported ? "YES" : "NO"}</td>
                  <td className="mono">{a.paper_simulation_supported ? "YES" : "NO"}</td>
                  <td className="mono text-neg">{a.live_order_endpoint_exposed ? "YES" : "DISABLED"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};

/* ==================== 10. COURSE & SOURCE LIBRARY ==================== */
export const LibraryWorkspace: React.FC<{ library: any }> = ({ library }) => {
  const [ns, setNs] = useState("ALL");
  if (!library) return <div className="panel">Loading Source Manifest & Rule Library...</div>;
  const rules = (library.rules || []).filter((r: any) => ns === "ALL" || r.namespace === ns);
  const manifest = library.source_manifest || {};

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Instructor Course Library & SHA-256 Source Provenance</h1>
          <p className="page-subtitle">
            Strict namespace separation (ICC, Sami, CueBanks, SCI) · Zero fabricated rules for missing originals
          </p>
        </div>
        <div className="row">
          {["ALL", "ICC", "SAMI", "CUE_BANKS", "SCI"].map((tab) => (
            <button key={tab} className={`btn small ${ns === tab ? "primary" : ""}`} onClick={() => setNs(tab)}>
              {tab}
            </button>
          ))}
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Versioned Rule Cards ({rules.length})</h2>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Rule ID</th>
                <th>Namespace</th>
                <th>Status</th>
                <th>Executable</th>
                <th>Source Locator & SHA-256</th>
                <th>Summary</th>
              </tr>
            </thead>
            <tbody>
              {rules.map((r: any) => (
                <tr key={r.id}>
                  <td className="mono"><strong>{r.id}</strong></td>
                  <td className="mono">{r.namespace}</td>
                  <td>
                    <span className={r.status === "APPROVED_VERIFIED" ? "tag ok" : r.status === "HYPOTHESIS_USER_SUPPLIED" ? "tag warn" : "tag err"}>
                      {r.status}
                    </span>
                  </td>
                  <td className="mono">{r.executable ? "YES" : "BLOCKED"}</td>
                  <td className="mono" style={{ fontSize: 11 }}>
                    {r.locator}
                    <div className="text-muted">{r.source_sha256 ? r.source_sha256.slice(0, 16) : "NO SOURCE HASH"}</div>
                  </td>
                  <td>{r.summary}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Explicit Missing-Source Blockers (Never Fabricated)</h2>
          <span className="tag err mono">{(manifest.missing_sources_blockers || []).length} OPEN BLOCKERS</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Namespace</th>
                <th>Missing Asset</th>
                <th>Status</th>
                <th>Impact</th>
              </tr>
            </thead>
            <tbody>
              {(manifest.missing_sources_blockers || []).map((b: any, i: number) => (
                <tr key={i}>
                  <td className="mono"><strong>{b.namespace}</strong></td>
                  <td>{b.asset}</td>
                  <td className="mono text-warn">{b.status}</td>
                  <td className="text-muted">{b.impact}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};

/* ==================== 11. SWARM AGENTS, MODEL ROUTER & OBSERVATION ==================== */
export const SwarmWorkspace: React.FC<{
  swarm: any;
  orchestrator: any;
  onRefreshOrchestrator: () => void;
}> = ({ swarm, orchestrator, onRefreshOrchestrator }) => {
  const [runningIter, setRunningIter] = useState(false);
  const [iterNote, setIterNote] = useState("");

  if (!swarm) return <div className="panel">Loading Adversarial Swarm & Model Router...</div>;
  const adv = swarm.adversarial_verdict;
  const router = swarm.model_router;
  const gRef = swarm.google_subscription_reference;
  const latestIter =
    orchestrator?.history && orchestrator.history.length > 0
      ? orchestrator.history[orchestrator.history.length - 1]
      : null;

  const triggerRalphIter = async () => {
    setRunningIter(true);
    setIterNote("");
    try {
      const res = await api.runOrchestratorIteration();
      setIterNote(res.iteration?.summary || "Ralph iteration recorded.");
      onRefreshOrchestrator();
    } catch (e: any) {
      setIterNote(`Orchestrator Error: ${e?.message || "failed"}`);
    } finally {
      setRunningIter(false);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Adversarial Research Swarm, Model Router & Observation</h1>
          <p className="page-subtitle">
            8 blinded independent reviewers + Judge · Persistent Ralph Loop + Karpathy Orchestrator · Quota-aware $0 API ceiling
          </p>
        </div>
        <span className="tag ok mono">BUDGET CEILING: {formatUsdSigned(router.incremental_api_budget_usd)}</span>
      </div>

      {orchestrator && (
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">
              Persistent Ralph Loop + Karpathy Autonomous Orchestrator ({orchestrator.protocol})
            </h2>
            <div className="row">
              <span
                className={`tag mono ${
                  orchestrator.termination_state === "HALTED_EXTERNAL_BLOCKERS_ONLY"
                    ? "warn"
                    : "ok"
                }`}
              >
                {orchestrator.termination_state}
              </span>
              <button
                className="btn small primary"
                disabled={runningIter}
                onClick={triggerRalphIter}
              >
                {runningIter ? "Evaluating 5 Assets..." : "Run Bounded Ralph Iteration"}
              </button>
            </div>
          </div>

          <div className="grid-4" style={{ marginBottom: 0 }}>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Durable Swarm Files</div>
              <div className="kpi-value mono" style={{ fontSize: 18 }}>
                {orchestrator.durable_files_present}/{orchestrator.durable_files_total}
              </div>
              <div className="kpi-meta">Section 3 WAL + Disk Memory</div>
            </div>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Requirements Verified</div>
              <div className="kpi-value mono" style={{ fontSize: 18 }}>
                {orchestrator.verified_requirements}/{orchestrator.total_requirements}
              </div>
              <div className="kpi-meta">Logged experiments: {orchestrator.logged_experiments}</div>
            </div>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Bounded Budget Used</div>
              <div className="kpi-value mono" style={{ fontSize: 18 }}>
                {orchestrator.iterations_executed}/{orchestrator.max_iterations_budget}
              </div>
              <div className="kpi-meta">
                Stagnant streak: {orchestrator.consecutive_stagnant_iterations}/
                {orchestrator.max_stagnant_before_halt}
              </div>
            </div>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">External Blockers</div>
              <div className="kpi-value mono" style={{ fontSize: 18 }}>
                {(orchestrator.external_blockers || []).length}
              </div>
              <div className="kpi-meta">Anti-Stagnation (§12) Guarded</div>
            </div>
          </div>

          {iterNote && (
            <div className="panel mono" style={{ padding: 8, fontSize: 11.5, background: "var(--surface-subtle)" }}>
              {iterNote}
            </div>
          )}

          {latestIter && (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Instrument</th>
                    <th>Provenance</th>
                    <th>Research Bars</th>
                    <th>Trades</th>
                    <th>Win Rate</th>
                    <th>Expectancy</th>
                    <th>Max DD</th>
                    <th>Exact p-value</th>
                    <th>BH-FDR p</th>
                  </tr>
                </thead>
                <tbody>
                  {(latestIter.cross_asset_results || []).map((r: any) => (
                    <tr key={r.symbol}>
                      <td className="mono"><strong>{r.symbol}</strong></td>
                      <td>
                        <span className={`tag mono ${r.is_synthetic ? "warn" : "ok"}`}>
                          {r.is_synthetic ? "SYNTHETIC" : "REAL CSV"}
                        </span>
                      </td>
                      <td className="mono">{r.total_bars}</td>
                      <td className="mono">{r.total_trades}</td>
                      <td className="mono">{Number(r.win_rate_pct).toFixed(1)}%</td>
                      <td className="mono">{Number(r.expectancy_r).toFixed(2)}R</td>
                      <td className="mono">{Number(r.max_drawdown_pct).toFixed(2)}%</td>
                      <td className="mono">{Number(r.raw_p_value).toFixed(4)}</td>
                      <td className="mono">
                        {Number(r.bh_fdr_adjusted_p).toFixed(4)}{" "}
                        {r.survives_fdr_05 ? "(PASS)" : "(NO PROMO)"}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Adversarial 8+1 Blinded Debate — {adv.verdict_id}</h2>
          <span className={adv.approved_for_risk_gate ? "tag ok" : "tag warn"}>{adv.judge_summary}</span>
        </div>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Role</th>
                <th>Blinded</th>
                <th>Stance</th>
                <th>Conf</th>
                <th>Rationale</th>
                <th>Counterexample</th>
              </tr>
            </thead>
            <tbody>
              {(adv.submissions || []).map((s: any) => (
                <tr key={s.role}>
                  <td className="mono"><strong>{s.role}</strong></td>
                  <td className="mono">{s.blinded_before_peer_visibility ? "YES" : "NO"}</td>
                  <td>
                    <span className={s.stance === "VETO" ? "tag err" : s.stance === "SUPPORT" ? "tag ok" : "tag"}>
                      {s.stance}
                    </span>
                  </td>
                  <td className="mono">{(s.confidence * 100).toFixed(0)}%</td>
                  <td>{s.rationale}</td>
                  <td className="text-muted">{s.counterexample}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div className="grid-2">
        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">CLI & Local Model Router ({router.mode})</h2>
            <span className="tag mono">
              Google CLI Ref: {gRef.free_individual_daily_cli_quota}/{gRef.google_ai_pro_daily_cli_quota}/{gRef.google_ai_ultra_daily_cli_quota} req/d
            </span>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Provider</th>
                  <th>Installed</th>
                  <th>Scope</th>
                  <th>Compliance / Quota Note</th>
                </tr>
              </thead>
              <tbody>
                {(router.providers || []).map((p: any) => (
                  <tr key={p.id}>
                    <td className="mono"><strong>{p.id}</strong></td>
                    <td>
                      <span className={p.installed ? "tag ok" : "tag"}>
                        {p.installed ? p.version || "FOUND" : "NOT INSTALLED"}
                      </span>
                    </td>
                    <td className="mono">{p.is_local ? "LOCAL ($0)" : "OPT-IN EXT"}</td>
                    <td className="text-muted" style={{ fontSize: 11 }}>{p.compliance_note}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel">
          <div className="panel-header">
            <h2 className="panel-title">Read-Only Observation Adapters (Hover / NVIDIA NOCA / AXUI)</h2>
            <span className="tag ok mono">LIVE SUBMIT CLICK: DISABLED</span>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Backend</th>
                  <th>Upstream / Commit</th>
                  <th>License</th>
                  <th>Status</th>
                </tr>
              </thead>
              <tbody>
                {(swarm.observation_manifests || []).map((m: any) => (
                  <tr key={m.backend}>
                    <td className="mono"><strong>{m.backend}</strong></td>
                    <td className="mono" style={{ fontSize: 11 }}>
                      {m.upstream_repo || "OS Native"} {m.pinned_commit ? `@ ${m.pinned_commit}` : ""}
                    </td>
                    <td className="mono">{m.license || "—"}</td>
                    <td className="mono">{m.status}</td>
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

/* ==================== 12. HINDSIGHT MEMORY & KNOWLEDGE GRAPH ==================== */
export const MemoryWorkspace: React.FC<{ memory: any; onRefresh: () => void }> = ({ memory, onRefresh }) => {
  const [query, setQuery] = useState("15m body close BOS wick sweep");
  const [hits, setHits] = useState<any[] | null>(null);
  const [reflectTopic, setReflectTopic] = useState("London Open wick sweeps");
  const [reflectResult, setReflectResult] = useState<string>("");
  const [probeReport, setProbeReport] = useState<any>(null);
  const [probing, setProbing] = useState(false);

  if (!memory) return <div className="panel">Loading Hindsight Memory & Knowledge Graph...</div>;

  const runRecall = async () => {
    const res = await api.recallMemory({ text: query, top_k: 6 });
    setHits(res.hits || []);
  };

  const runReflect = async () => {
    const res = await api.reflectMemory(reflectTopic);
    setReflectResult(`Generated Hypothesis ${res.hypothesis_id} (ApprovedRules untouched; requires OOS + human sign-off): ${res.proposal}`);
    onRefresh();
  };

  const runUpstreamProbe = async () => {
    setProbing(true);
    try {
      const rep = await api.probeHindsightUpstream();
      setProbeReport(rep);
    } finally {
      setProbing(false);
    }
  };

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">Hindsight Memory & Source Provenance Knowledge Graph</h1>
          <p className="page-subtitle mono">
            Upstream: hindsightai/hindsight@{memory.upstream_contract?.pinned_upstream_commit || "fc7ea87f381d"} ({memory.upstream_endpoint}/v1/default/banks/&#123;bank_id&#125;) · Local SQLite WAL + 128-d Vector Fallback · Strict as-of Filter
          </p>
        </div>
        <div className="row">
          <button className="btn small" disabled={probing} onClick={runUpstreamProbe}>
            {probing ? "Probing :8888..." : "Probe Upstream Hindsight (:8888)"}
          </button>
          <span className="tag ok mono">ZERO FUTURE LEAKAGE VERIFIED</span>
        </div>
      </div>

      {probeReport && (
        <div className="panel mono" style={{ padding: 10, fontSize: 11.5, background: "var(--surface-subtle)" }}>
          <strong>Upstream Wire Probe ({probeReport.endpoint_url}):</strong>{" "}
          {probeReport.upstream_reachable
            ? `HTTP ${probeReport.http_status} SYNCED`
            : `LOCAL SQLITE WAL FALLBACK ACTIVE (${probeReport.error || "offline"})`}
        </div>
      )}

      <div className="grid-4">
        {Object.entries(memory.bank_counts || {}).map(([bank, count]) => (
          <div key={bank} className="panel" style={{ padding: 10 }}>
            <div className="kpi-label">{bank}</div>
            <div className="kpi-value mono" style={{ fontSize: 18 }}>{String(count)}</div>
          </div>
        ))}
      </div>

      <div className="panel">
        <div className="panel-header">
          <h2 className="panel-title">Knowledge Graph (Instructor → Lesson → Rule → Exception → Strategy → Experiment)</h2>
        </div>
        <KnowledgeGraphSvg
          nodes={memory.knowledge_graph?.nodes || []}
          edges={memory.knowledge_graph?.edges || []}
        />
      </div>

      <div className="grid-2">
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Hindsight Hybrid Recall (Strict as-of Clock)</h2>
          </div>
          <div className="row">
            <input className="input" style={{ flex: 1 }} value={query} onChange={(e) => setQuery(e.target.value)} />
            <button className="btn primary" onClick={runRecall}>Recall</button>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Bank</th>
                  <th>Score</th>
                  <th>Content</th>
                </tr>
              </thead>
              <tbody>
                {(hits ?? (memory.records || []).slice(0, 6).map((r: any) => ({ record: r, combined_score: r.confidence }))).map((h: any) => (
                  <tr key={h.record.id}>
                    <td className="mono">{h.record.bank}</td>
                    <td className="mono">{h.combined_score}</td>
                    <td>{h.record.content}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Hindsight Reflect (Hypothesis Only — Never Auto-Mutates Rules)</h2>
          </div>
          <div className="row">
            <input className="input" style={{ flex: 1 }} value={reflectTopic} onChange={(e) => setReflectTopic(e.target.value)} />
            <button className="btn" onClick={runReflect}>Synthesize Hypothesis</button>
          </div>
          {reflectResult && (
            <div className="panel mono" style={{ background: "var(--surface-subtle)", fontSize: 11.5 }}>
              {reflectResult}
            </div>
          )}
          <div className="text-muted" style={{ fontSize: 11.5 }}>
            Reflections write exclusively to <code>RESEARCH_HYPOTHESES</code> after outcomes are known. Promoting any reflection to an executable strategy rule requires independent out-of-sample walk-forward evidence and explicit operator approval.
          </div>
        </div>
      </div>
    </div>
  );
};
