import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Check,
  Copy,
  Play,
  RefreshCw,
  Search,
  ShieldCheck,
  Terminal,
  Users,
} from "lucide-react";
import { api, vibePaths } from "../api";
import { SegmentedControl, ToggleSwitch } from "./AgentlyPrimitives";
import { formatUsdSigned, humanizeEnum } from "../utils/format";
import {
  fmtFinite,
  fmtPct,
  fmtSignedNum,
  fmtSignedPct,
} from "../workspaces/RiskOptionsWorkspace";
import type {
  AlertRule,
  AlignedComparisonPoint,
  AlphaFamily,
  AlphaZooReport,
  DeskPreset,
  DeskRunRecord,
  McpManifestResponse,
  OutboxDelivery,
  ResearchPlaybook,
  ScheduleStateResponse,
  ShadowAccountApiResponse,
  ShadowEquityPoint,
  StrategyCompareApiResponse,
} from "../types";

/* ==================== 1. ALPHA ZOO, COST REPLAY & STRATEGY COMPARISON (BACKTEST) ==================== */

const StrategyCompareSvg: React.FC<{
  points: AlignedComparisonPoint[];
  nameA: string;
  nameB: string;
}> = ({ points, nameA, nameB }) => {
  if (!points || points.length < 2) {
    return (
      <div className="ag-svg-wrap text-muted mono" style={{ padding: 20, fontSize: 11.5, textAlign: "center" }}>
        Select two strategies with at least 2 overlapping bars to render the base-100 overlay.
      </div>
    );
  }
  const W = 720;
  const H = 200;
  const padL = 50;
  const padR = 16;
  const padT = 14;
  const padB = 26;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const vals = points.flatMap((p) => [p.normalized_a, p.normalized_b, 100]).filter(Number.isFinite);
  let minY = Math.min(...vals);
  let maxY = Math.max(...vals);
  if (Math.abs(maxY - minY) < 1e-6) {
    minY -= 2;
    maxY += 2;
  }
  const margin = (maxY - minY) * 0.08;
  minY -= margin;
  maxY += margin;

  const xOf = (i: number) => padL + (i / Math.max(1, points.length - 1)) * plotW;
  const yOf = (v: number) => padT + (1 - (v - minY) / Math.max(1e-6, maxY - minY)) * plotH;

  const ptsA = points.map((p, i) => `${xOf(i).toFixed(1)},${yOf(p.normalized_a).toFixed(1)}`).join(" ");
  const ptsB = points.map((p, i) => `${xOf(i).toFixed(1)},${yOf(p.normalized_b).toFixed(1)}`).join(" ");
  const baseY = yOf(100);

  return (
    <div className="ag-svg-wrap">
      <div className="row" style={{ justifyContent: "space-between", marginBottom: 6 }}>
        <div className="row mono" style={{ gap: 12, fontSize: 10.5 }}>
          <span className="row" style={{ gap: 5 }}>
            <span style={{ width: 14, height: 2, background: "var(--positive)", display: "inline-block" }} />
            <span>A: {nameA}</span>
          </span>
          <span className="row" style={{ gap: 5 }}>
            <span style={{ width: 14, height: 0, borderTop: "1.8px dashed var(--warning)", display: "inline-block" }} />
            <span>B: {nameB}</span>
          </span>
        </div>
        <span className="mono text-muted" style={{ fontSize: 10.5 }}>
          Base-100 Shared-Date Normalized ({points.length} bars)
        </span>
      </div>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        style={{ width: "100%", height: "auto", display: "block" }}
        role="img"
        aria-label={`Shared-date equity comparison between ${nameA} and ${nameB}`}
      >
        {[maxY - margin, 100, minY + margin].map((v, i) => {
          const y = yOf(v);
          const isBase = Math.abs(v - 100) < 1e-6;
          return (
            <g key={i}>
              <line
                x1={padL}
                y1={y}
                x2={W - padR}
                y2={y}
                stroke={isBase ? "var(--border-strong)" : "var(--line0)"}
                strokeDasharray={isBase ? "4 3" : undefined}
              />
              <text x={padL - 7} y={y + 3.5} textAnchor="end" fill="var(--muted)" fontSize="10" className="mono">
                {v.toFixed(1)}
              </text>
            </g>
          );
        })}
        <line x1={padL} y1={baseY} x2={W - padR} y2={baseY} stroke="var(--border-strong)" strokeDasharray="3 3" />
        <polyline points={ptsB} fill="none" stroke="var(--warning)" strokeWidth={1.7} strokeDasharray="4 3" />
        <polyline points={ptsA} fill="none" stroke="var(--positive)" strokeWidth={2.2} strokeLinejoin="round" />
        <text x={padL} y={H - 6} fill="var(--muted)" fontSize="9.5" className="mono">
          Bar 0
        </text>
        <text x={W - padR} y={H - 6} textAnchor="end" fill="var(--muted)" fontSize="9.5" className="mono">
          Bar {points.length - 1}
        </text>
      </svg>
    </div>
  );
};

export const AlphaZooAndComparePanel: React.FC<{ symbol: string }> = ({ symbol }) => {
  // Alpha Zoo + Cost Replay state
  const [slippageBps, setSlippageBps] = useState(5);
  const [impactCoeff, setImpactCoeff] = useState(0.1);
  const [borrowRatePct, setBorrowRatePct] = useState(3.0);
  const [familyFilter, setFamilyFilter] = useState<"ALL" | AlphaFamily>("ALL");
  const [zoo, setZoo] = useState<AlphaZooReport | null>(
    () => api.peek<AlphaZooReport>(vibePaths.alphaZoo(symbol, 5, 0.1, 0.03)) ?? null,
  );
  const [zooBusy, setZooBusy] = useState(false);
  const [zooErr, setZooErr] = useState("");

  // Strategy Comparison + Decay state
  const [compareData, setCompareData] = useState<StrategyCompareApiResponse | null>(
    () => api.peek<StrategyCompareApiResponse>(vibePaths.strategyCompare(symbol)) ?? null,
  );
  const [stratA, setStratA] = useState<string>("");
  const [stratB, setStratB] = useState<string>("");
  const [startIdx, setStartIdx] = useState<number>(0);
  const [endIdx, setEndIdx] = useState<number>(0);
  const [compareBusy, setCompareBusy] = useState(false);

  const loadZoo = useCallback(async () => {
    setZooErr("");
    try {
      const res = await api.alphaZoo(symbol, slippageBps, impactCoeff, borrowRatePct / 100);
      setZoo(res);
    } catch (e: any) {
      setZooErr(e?.message || "Alpha Zoo unavailable");
    }
  }, [symbol, slippageBps, impactCoeff, borrowRatePct]);

  const runCostReplay = async () => {
    setZooBusy(true);
    setZooErr("");
    try {
      const res = await api.runAlphaBench({
        symbol,
        capital: 100000,
        slippage_bps: slippageBps,
        impact_coefficient: impactCoeff,
        borrow_rate: borrowRatePct / 100,
        max_participation: 0.1,
      });
      setZoo(res);
    } catch (e: any) {
      setZooErr(e?.message || "Cost replay failed");
    } finally {
      setZooBusy(false);
    }
  };

  const loadCompare = useCallback(
    async (opts?: { a?: string; b?: string; start_idx?: number; end_idx?: number }) => {
      setCompareBusy(true);
      try {
        const res = await api.strategyCompare(symbol, opts);
        setCompareData(res);
        setStratA(res.strategy_a_id || "");
        setStratB(res.strategy_b_id || "");
        if (opts?.start_idx === undefined) {
          setStartIdx(0);
        }
        if (opts?.end_idx === undefined) {
          setEndIdx(Math.max(0, (res.total_shared_bars || 1) - 1));
        }
      } catch {
        // leave previous state cleanly
      } finally {
        setCompareBusy(false);
      }
    },
    [symbol],
  );

  useEffect(() => {
    loadZoo();
  }, [symbol]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    loadCompare();
  }, [loadCompare]);

  const filteredFactors = useMemo(() => {
    const list = zoo?.factors || [];
    if (familyFilter === "ALL") return list;
    return list.filter((f) => f.family === familyFilter);
  }, [zoo, familyFilter]);

  const availableStrategies = useMemo(() => {
    const raw = compareData?.available_strategies || [];
    return raw.map((item) => {
      if (typeof item === "string") return { id: item, name: humanizeEnum(item) };
      const id = item.id || item.strategy_id || item.name;
      return { id, name: item.name || id };
    });
  }, [compareData]);

  const maxBarIdx = Math.max(1, (compareData?.total_shared_bars || 2) - 1);
  const cmp = compareData?.comparison;
  const cost = zoo?.cost_replay;

  return (
    <div className="stack">
      {/* 16-Factor Causal Alpha Zoo + Interactive Cost Replay */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">16-Factor Causal Alpha Zoo & Lagged Cost Replay ({symbol})</h2>
            <span className="tag ok mono">LOOKAHEAD BANNED · CAUSAL PREFIX</span>
            {zoo?.top_factor_id && (
              <span className="tag mono">Top Factor: {zoo.top_factor_id}</span>
            )}
          </div>
          <SegmentedControl
            size="sm"
            ariaLabel="Alpha Factor Family Filter"
            value={familyFilter}
            onChange={setFamilyFilter}
            options={[
              { value: "ALL", label: "All (16)" },
              { value: "ALPHA101", label: "Alpha101" },
              { value: "QLIB158", label: "Qlib158" },
              { value: "GTJA191", label: "GTJA191" },
              { value: "ACADEMIC", label: "Academic" },
            ]}
          />
        </div>

        {zooErr && (
          <div className="mono text-neg" style={{ fontSize: 11.5 }}>
            {zooErr}
          </div>
        )}

        {/* Interactive Cost Replay Controls */}
        <div
          className="panel stack"
          style={{ padding: 12, background: "var(--surface-subtle)", gap: 10 }}
        >
          <div className="row" style={{ justifyContent: "space-between", gap: 12 }}>
            <div className="row" style={{ gap: 14, flex: 1 }}>
              <label className="row mono" style={{ fontSize: 11, gap: 6 }}>
                <span className="text-muted">Slippage</span>
                <input
                  aria-label="Alpha Cost Replay Slippage bps"
                  type="range"
                  className="ag-range"
                  style={{ width: 88 }}
                  min={0}
                  max={30}
                  step={1}
                  value={slippageBps}
                  onChange={(e) => setSlippageBps(Number(e.target.value))}
                />
                <strong>{slippageBps} bps</strong>
              </label>
              <label className="row mono" style={{ fontSize: 11, gap: 6 }}>
                <span className="text-muted">Impact</span>
                <input
                  aria-label="Alpha Cost Replay Impact Coefficient"
                  type="range"
                  className="ag-range"
                  style={{ width: 88 }}
                  min={0}
                  max={0.5}
                  step={0.02}
                  value={impactCoeff}
                  onChange={(e) => setImpactCoeff(Number(e.target.value))}
                />
                <strong>{impactCoeff.toFixed(2)}</strong>
              </label>
              <label className="row mono" style={{ fontSize: 11, gap: 6 }}>
                <span className="text-muted">Borrow</span>
                <input
                  aria-label="Alpha Cost Replay Short Borrow Percent"
                  type="range"
                  className="ag-range"
                  style={{ width: 88 }}
                  min={0}
                  max={15}
                  step={0.5}
                  value={borrowRatePct}
                  onChange={(e) => setBorrowRatePct(Number(e.target.value))}
                />
                <strong>{borrowRatePct.toFixed(1)}%</strong>
              </label>
            </div>
            <button className="btn small primary" disabled={zooBusy} onClick={runCostReplay}>
              {zooBusy ? "Replaying..." : "Run Cost Replay"}
            </button>
          </div>

          {cost && (
            <div className="ag-grid-5">
              <div>
                <div className="kpi-label">Gross → Net Return</div>
                <div className="mono" style={{ fontSize: 13.5, fontWeight: 570 }}>
                  {fmtSignedPct(cost.gross_return_pct, 2)} →{" "}
                  <span className={cost.net_return_pct >= 0 ? "text-pos" : "text-neg"}>
                    {fmtSignedPct(cost.net_return_pct, 2)}
                  </span>
                </div>
              </div>
              <div>
                <div className="kpi-label">Gross → Net Sharpe</div>
                <div className="mono" style={{ fontSize: 13.5, fontWeight: 570 }}>
                  {fmtFinite(cost.gross_sharpe, 2)} → {fmtFinite(cost.net_sharpe, 2)}
                </div>
              </div>
              <div>
                <div className="kpi-label">Cost Drag</div>
                <div className="mono text-warn" style={{ fontSize: 13.5, fontWeight: 570 }}>
                  {fmtFinite(cost.cost_drag_bps, 1)} bps
                </div>
              </div>
              <div>
                <div className="kpi-label">Turnover / Bar</div>
                <div className="mono" style={{ fontSize: 13.5, fontWeight: 570 }}>
                  {fmtPct(cost.turnover_pct, 1, false)}
                </div>
              </div>
              <div>
                <div className="kpi-label">ADV Utilization</div>
                <div className="mono" style={{ fontSize: 13.5, fontWeight: 570 }}>
                  {fmtPct(cost.adv_utilization_pct, 1, false)} ({cost.capped_rebalances} cap)
                </div>
              </div>
            </div>
          )}
        </div>

        {/* 16-Factor Table */}
        <div className="table-wrap" style={{ maxHeight: 310, overflowY: "auto" }}>
          <table className="compact-table">
            <thead>
              <tr>
                <th>Factor</th>
                <th>Family</th>
                <th>Formula</th>
                <th>1b IC</th>
                <th>3b IC</th>
                <th>6b IC</th>
                <th>12b IC</th>
                <th>Best ICIR</th>
                <th>Status</th>
              </tr>
            </thead>
            <tbody>
              {filteredFactors.map((f) => {
                const icAt = (h: number) =>
                  f.horizons.find((m) => m.horizon_bars === h)?.spearman_rank_ic;
                const statusCls =
                  f.status === "ALIVE" ? "ok" : f.status === "REVERSED" ? "warn" : "";
                return (
                  <tr key={f.id}>
                    <td className="mono">
                      <strong>{f.name}</strong>
                    </td>
                    <td className="mono text-muted">{f.family}</td>
                    <td className="mono text-muted" style={{ fontSize: 10.5 }}>
                      {f.formula}
                    </td>
                    {[1, 3, 6, 12].map((h) => {
                      const v = icAt(h);
                      return (
                        <td
                          key={h}
                          className={`mono ${
                            v !== undefined && v > 0.03
                              ? "text-pos"
                              : v !== undefined && v < -0.03
                                ? "text-neg"
                                : "text-muted"
                          }`}
                        >
                          {fmtSignedNum(v, 3)}
                        </td>
                      );
                    })}
                    <td
                      className={`mono ${
                        f.best_icir >= 0.25
                          ? "text-pos"
                          : f.best_icir <= -0.25
                            ? "text-warn"
                            : "text-muted"
                      }`}
                    >
                      <strong>{fmtSignedNum(f.best_icir, 2)}</strong> ({f.best_horizon_bars}b)
                    </td>
                    <td>
                      <span className={`tag mono ${statusCls}`}>{f.status}</span>
                    </td>
                  </tr>
                );
              })}
              {filteredFactors.length === 0 && (
                <tr>
                  <td colSpan={9} className="text-muted mono">
                    Loading 16 strictly causal OHLCV factors for {symbol}...
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Shared-Date Strategy Comparison & Decay Scanner */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">Shared-Date Strategy Comparison & Edge Decay Scanner</h2>
            {cmp && (
              <span className="tag mono">
                Aligned: {cmp.aligned_points} shared bars · Gap {fmtSignedNum(cmp.return_gap_pp, 2)} pp
              </span>
            )}
          </div>
          <div className="row" style={{ gap: 6 }}>
            <select
              aria-label="Compare Strategy A"
              className="select mono"
              value={stratA}
              onChange={(e) => {
                const nextA = e.target.value;
                setStratA(nextA);
                loadCompare({ a: nextA, b: stratB, start_idx: startIdx, end_idx: endIdx });
              }}
            >
              {availableStrategies.map((s) => (
                <option key={s.id} value={s.id}>
                  A: {s.name}
                </option>
              ))}
            </select>
            <select
              aria-label="Compare Strategy B"
              className="select mono"
              value={stratB}
              onChange={(e) => {
                const nextB = e.target.value;
                setStratB(nextB);
                loadCompare({ a: stratA, b: nextB, start_idx: startIdx, end_idx: endIdx });
              }}
            >
              {availableStrategies.map((s) => (
                <option key={s.id} value={s.id}>
                  B: {s.name}
                </option>
              ))}
            </select>
            <button
              className="btn small"
              disabled={compareBusy}
              onClick={() =>
                loadCompare({ a: stratA, b: stratB, start_idx: startIdx, end_idx: endIdx })
              }
            >
              <RefreshCw size={11} /> Align
            </button>
          </div>
        </div>

        {/* Shared Date Window Sliders */}
        {compareData && compareData.total_shared_bars > 2 && (
          <div className="row mono" style={{ justifyContent: "space-between", fontSize: 11, gap: 14 }}>
            <label className="row" style={{ flex: 1, gap: 8 }}>
              <span className="text-muted">Start Bar ({startIdx})</span>
              <input
                aria-label="Comparison Window Start Index"
                type="range"
                className="ag-range"
                style={{ flex: 1 }}
                min={0}
                max={Math.max(0, endIdx - 2)}
                value={startIdx}
                onChange={(e) => {
                  const next = Number(e.target.value);
                  setStartIdx(next);
                  loadCompare({ a: stratA, b: stratB, start_idx: next, end_idx: endIdx });
                }}
              />
            </label>
            <label className="row" style={{ flex: 1, gap: 8 }}>
              <span className="text-muted">End Bar ({endIdx})</span>
              <input
                aria-label="Comparison Window End Index"
                type="range"
                className="ag-range"
                style={{ flex: 1 }}
                min={Math.min(maxBarIdx, startIdx + 2)}
                max={maxBarIdx}
                value={endIdx}
                onChange={(e) => {
                  const next = Number(e.target.value);
                  setEndIdx(next);
                  loadCompare({ a: stratA, b: stratB, start_idx: startIdx, end_idx: next });
                }}
              />
            </label>
          </div>
        )}

        {cmp && (
          <>
            <div className="grid-4" style={{ marginBottom: 0 }}>
              <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Return Gap (A − B)</div>
                <div
                  className={`kpi-value mono ${cmp.return_gap_pp >= 0 ? "text-pos" : "text-neg"}`}
                  style={{ fontSize: 19 }}
                >
                  {fmtSignedNum(cmp.return_gap_pp, 2)} pp
                </div>
                <div className="kpi-meta mono">
                  A {fmtSignedPct(cmp.strategy_a.period_return_pct, 2)} vs B{" "}
                  {fmtSignedPct(cmp.strategy_b.period_return_pct, 2)}
                </div>
              </div>
              <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Signed Max DD (A vs B)</div>
                <div className="kpi-value mono" style={{ fontSize: 18 }}>
                  {fmtFinite(cmp.strategy_a.max_drawdown_pct, 2)}% vs{" "}
                  {fmtFinite(cmp.strategy_b.max_drawdown_pct, 2)}%
                </div>
                <div
                  className={`kpi-meta mono ${cmp.max_drawdown_gap_pp >= 0 ? "text-pos" : "text-neg"}`}
                >
                  Δ {fmtSignedNum(cmp.max_drawdown_gap_pp, 2)} pp (
                  {cmp.max_drawdown_gap_pp >= 0 ? "A shallower" : "B shallower"})
                </div>
              </div>
              <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Sharpe Ratio (A vs B)</div>
                <div className="kpi-value mono" style={{ fontSize: 18 }}>
                  {fmtFinite(cmp.strategy_a.sharpe, 2)} vs {fmtFinite(cmp.strategy_b.sharpe, 2)}
                </div>
                <div className="kpi-meta mono">Gap {fmtSignedNum(cmp.sharpe_gap, 2)}</div>
              </div>
              <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Calmar Ratio (A vs B)</div>
                <div className="kpi-value mono" style={{ fontSize: 18 }}>
                  {fmtFinite(cmp.strategy_a.calmar, 2)} vs {fmtFinite(cmp.strategy_b.calmar, 2)}
                </div>
                <div className="kpi-meta mono">{cmp.aligned_points} aligned dates</div>
              </div>
            </div>

            <StrategyCompareSvg
              points={cmp.normalized_curve || []}
              nameA={cmp.strategy_a.name}
              nameB={cmp.strategy_b.name}
            />
          </>
        )}

        {/* Strategy Decay Scanner Cards */}
        {(compareData?.decay_reports || []).length > 0 && (
          <div className="grid-3" style={{ marginBottom: 0 }}>
            {compareData!.decay_reports.map((d) => {
              const statusCls =
                d.status === "HEALTHY" ? "ok" : d.status === "WATCH" ? "warn" : "err";
              const gateCls =
                d.recommendation_gate === "RECOMMENDABLE"
                  ? "ok"
                  : d.recommendation_gate === "CAUTION_MONITOR"
                    ? "warn"
                    : "err";
              return (
                <div
                  key={d.strategy_id}
                  className="panel stack"
                  style={{ padding: 11, background: "var(--surface-subtle)", gap: 6 }}
                >
                  <div className="row" style={{ justifyContent: "space-between" }}>
                    <strong className="mono" style={{ fontSize: 11.5 }}>
                      {d.name}
                    </strong>
                    <span className={`tag mono ${statusCls}`}>{d.status}</span>
                  </div>
                  <div className="row mono" style={{ justifyContent: "space-between", fontSize: 11 }}>
                    <span className="text-muted">Gate</span>
                    <span className={`tag mono ${gateCls}`}>{d.recommendation_gate}</span>
                  </div>
                  <div className="mono" style={{ fontSize: 11 }}>
                    Sharpe Full {fmtFinite(d.full_sample_sharpe, 2)} → Recent{" "}
                    <strong>{fmtFinite(d.recent_window_sharpe, 2)}</strong>
                  </div>
                  <div className="mono text-muted" style={{ fontSize: 10.5 }}>
                    Edge Retention {fmtPct(d.edge_retention_ratio, 0)} · Half-Life{" "}
                    {d.estimated_half_life_bars !== null
                      ? `${fmtFinite(d.estimated_half_life_bars, 0)}b`
                      : "∞"}{" "}
                    · DD Trend {fmtSignedNum(d.rolling_drawdown_trend_pp, 2)} pp
                  </div>
                  <div className="text-muted" style={{ fontSize: 11 }}>
                    {d.diagnostic_note}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
};

/* ==================== 2. SHADOW ACCOUNT PANEL (JOURNAL WORKSPACE) ==================== */

const ShadowEquitySvg: React.FC<{
  startingEquity: number;
  actualCurve: ShadowEquityPoint[];
  shadowCurve: ShadowEquityPoint[];
}> = ({ startingEquity, actualCurve, shadowCurve }) => {
  const n = Math.min(actualCurve.length, shadowCurve.length);
  if (n < 1) {
    return (
      <div className="ag-svg-wrap text-muted mono" style={{ padding: 18, fontSize: 11.5, textAlign: "center" }}>
        No closed trades in this provenance stream yet to project a Shadow ICC replay curve.
      </div>
    );
  }
  const actualVals = [startingEquity, ...actualCurve.slice(0, n).map((p) => p.equity)];
  const shadowVals = [startingEquity, ...shadowCurve.slice(0, n).map((p) => p.equity)];
  const all = [...actualVals, ...shadowVals].filter(Number.isFinite);
  let minY = Math.min(...all);
  let maxY = Math.max(...all);
  if (Math.abs(maxY - minY) < 1e-6) {
    minY -= 100;
    maxY += 100;
  }
  const pad = (maxY - minY) * 0.1;
  minY -= pad;
  maxY += pad;

  const W = 720;
  const H = 195;
  const padL = 68;
  const padR = 16;
  const padT = 14;
  const padB = 24;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const xOf = (i: number) => padL + (i / Math.max(1, actualVals.length - 1)) * plotW;
  const yOf = (v: number) => padT + (1 - (v - minY) / Math.max(1e-6, maxY - minY)) * plotH;

  const ptsActual = actualVals.map((v, i) => `${xOf(i).toFixed(1)},${yOf(v).toFixed(1)}`).join(" ");
  const ptsShadow = shadowVals.map((v, i) => `${xOf(i).toFixed(1)},${yOf(v).toFixed(1)}`).join(" ");

  return (
    <div className="ag-svg-wrap">
      <div className="row" style={{ justifyContent: "space-between", marginBottom: 6 }}>
        <div className="row mono" style={{ gap: 14, fontSize: 10.5 }}>
          <span className="row" style={{ gap: 5 }}>
            <span style={{ width: 14, height: 2, background: "var(--positive)", display: "inline-block" }} />
            <span>Shadow ICC Rule-Gated Equity</span>
          </span>
          <span className="row" style={{ gap: 5 }}>
            <span style={{ width: 14, height: 0, borderTop: "1.8px dashed var(--negative)", display: "inline-block" }} />
            <span>Actual Executed Path</span>
          </span>
        </div>
        <span className="mono text-muted" style={{ fontSize: 10.5 }}>
          Start {formatUsdSigned(startingEquity)} · {n} trade(s)
        </span>
      </div>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        style={{ width: "100%", height: "auto", display: "block" }}
        role="img"
        aria-label="Shadow Account Actual vs Rule-Gated Shadow ICC Equity Curve"
      >
        {[maxY - pad, startingEquity, minY + pad].map((val, i) => {
          const y = yOf(val);
          const isStart = Math.abs(val - startingEquity) < 1e-6;
          return (
            <g key={i}>
              <line
                x1={padL}
                y1={y}
                x2={W - padR}
                y2={y}
                stroke={isStart ? "var(--border-strong)" : "var(--line0)"}
                strokeDasharray={isStart ? "4 3" : undefined}
              />
              <text x={padL - 7} y={y + 3.5} textAnchor="end" fill="var(--muted)" fontSize="9.5" className="mono">
                {formatUsdSigned(val)}
              </text>
            </g>
          );
        })}
        <polyline points={ptsActual} fill="none" stroke="var(--negative)" strokeWidth={1.7} strokeDasharray="4 3" />
        <polyline points={ptsShadow} fill="none" stroke="var(--positive)" strokeWidth={2.3} strokeLinejoin="round" />
      </svg>
    </div>
  );
};

export const ShadowAccountPanel: React.FC<{
  symbol: string;
  stream: "SIMULATED" | "PAPER_BROKER" | "ACTUAL_BROKER";
}> = ({ symbol, stream }) => {
  const [data, setData] = useState<ShadowAccountApiResponse | null>(
    () => api.peek<ShadowAccountApiResponse>(vibePaths.journalShadow(symbol, stream)) ?? null,
  );
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    const cached = api.peek<ShadowAccountApiResponse>(vibePaths.journalShadow(symbol, stream));
    if (cached) setData(cached);
    setError("");
    api
      .journalShadow(symbol, stream)
      .then((res) => {
        if (active) setData(res);
      })
      .catch((e: any) => {
        if (active) setError(e?.message || "Shadow replay unavailable");
      });
    return () => {
      active = false;
    };
  }, [symbol, stream]);

  const rep = data?.report;
  const streamBadge =
    stream === "ACTUAL_BROKER"
      ? "ACTUAL CSV STREAM"
      : stream === "PAPER_BROKER"
        ? "PAPER WAL STREAM"
        : "SIMULATED STREAM";

  const wrDeltaPp = rep ? (rep.shadow_win_rate - rep.actual_win_rate) * 100 : 0;

  return (
    <div className="panel stack" aria-label="Shadow Account Replay">
      <div className="panel-header">
        <div className="row">
          <h2 className="panel-title">
            Shadow Account — Actual Path vs. Rule-Gated Shadow ICC Replay ({symbol})
          </h2>
          <span className={`tag mono ${stream === "ACTUAL_BROKER" ? "ok" : "warn"}`}>
            {streamBadge}
          </span>
        </div>
        {rep && (
          <div className="row mono" style={{ fontSize: 11, gap: 6 }}>
            <span className="tag ok">Kept {rep.kept_trades}</span>
            <span className="tag warn">Filtered {rep.filtered_trades}</span>
            <span className="tag err">Capped {rep.risk_capped_trades}</span>
          </div>
        )}
      </div>

      {error && (
        <div className="mono text-neg" style={{ fontSize: 11.5 }}>
          {error}
        </div>
      )}

      {rep ? (
        <>
          <div className="ag-grid-5">
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Actual Net P&L</div>
              <div
                className={`kpi-value mono ${rep.actual_net_pnl >= 0 ? "text-pos" : "text-neg"}`}
                style={{ fontSize: 18 }}
              >
                {formatUsdSigned(rep.actual_net_pnl, true)}
              </div>
              <div className="kpi-meta mono">
                Max DD {fmtFinite(rep.actual_max_dd_pct, 2)}%
              </div>
            </div>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Shadow ICC Net P&L</div>
              <div
                className={`kpi-value mono ${rep.shadow_net_pnl >= 0 ? "text-pos" : "text-neg"}`}
                style={{ fontSize: 18 }}
              >
                {formatUsdSigned(rep.shadow_net_pnl, true)}
              </div>
              <div className="kpi-meta mono">
                Max DD {fmtFinite(rep.shadow_max_dd_pct, 2)}%
              </div>
            </div>
            <div
              className="panel"
              style={{
                padding: 10,
                background: rep.behavioral_alpha_usd >= 0 ? "var(--positive-tint)" : "var(--surface-subtle)",
                borderColor: rep.behavioral_alpha_usd >= 0 ? "rgba(124, 196, 154, 0.3)" : undefined,
              }}
            >
              <div className="kpi-label">Behavioral Alpha ($ / R)</div>
              <div
                className={`kpi-value mono ${rep.behavioral_alpha_usd >= 0 ? "text-pos" : "text-neg"}`}
                style={{ fontSize: 18 }}
              >
                {formatUsdSigned(rep.behavioral_alpha_usd, true)}
              </div>
              <div className="kpi-meta mono">
                {fmtSignedNum(rep.behavioral_alpha_r, 2)}R gained via ICC gates
              </div>
            </div>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Fees Saved</div>
              <div className="kpi-value mono text-pos" style={{ fontSize: 18 }}>
                {formatUsdSigned(rep.fees_saved_usd)}
              </div>
              <div className="kpi-meta mono">
                Actual {formatUsdSigned(rep.actual_fees)} → Shadow {formatUsdSigned(rep.shadow_fees)}
              </div>
            </div>
            <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
              <div className="kpi-label">Win Rate Delta</div>
              <div
                className={`kpi-value mono ${wrDeltaPp >= 0 ? "text-pos" : "text-neg"}`}
                style={{ fontSize: 18 }}
              >
                {fmtSignedNum(wrDeltaPp, 1)} pp
              </div>
              <div className="kpi-meta mono">
                {fmtPct(rep.actual_win_rate, 1)} → {fmtPct(rep.shadow_win_rate, 1)}
              </div>
            </div>
          </div>

          <ShadowEquitySvg
            startingEquity={rep.starting_equity}
            actualCurve={rep.actual_curve || []}
            shadowCurve={rep.shadow_curve || []}
          />

          {(rep.top_behavioral_leaks || []).length > 0 && (
            <div className="stack" style={{ gap: 6 }}>
              <div className="kpi-label">Top Behavioral Leaks Quantified</div>
              <div className="row" style={{ gap: 6 }}>
                {rep.top_behavioral_leaks.map((lk) => (
                  <span key={lk.tag} className="tag warn mono">
                    {lk.tag} ({lk.trade_count}×) · {formatUsdSigned(lk.total_pnl_impact_usd, true)} ·{" "}
                    {fmtSignedNum(lk.total_r_impact, 2)}R · Fees {formatUsdSigned(lk.fees_wasted_usd)}
                  </span>
                ))}
              </div>
            </div>
          )}

          {(rep.trade_diffs || []).length > 0 && (
            <div className="table-wrap" style={{ maxHeight: 240, overflowY: "auto" }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Trade ID</th>
                    <th>Symbol / Side</th>
                    <th>Session</th>
                    <th>Gate Action</th>
                    <th>Reason Codes</th>
                    <th>Actual P&L</th>
                    <th>Shadow P&L</th>
                    <th>Δ Alpha ($)</th>
                    <th>R (Act → Shd)</th>
                  </tr>
                </thead>
                <tbody>
                  {rep.trade_diffs.slice(0, 25).map((t) => {
                    const actCls =
                      t.action === "KEPT"
                        ? "ok"
                        : t.action === "FILTERED_OUT"
                          ? "warn"
                          : "err";
                    return (
                      <tr key={t.trade_id}>
                        <td className="mono">{t.trade_id}</td>
                        <td className="mono">
                          <strong>{t.symbol}</strong> {t.side}
                        </td>
                        <td className="mono">{t.session}</td>
                        <td>
                          <span className={`tag mono ${actCls}`}>{t.action}</span>
                        </td>
                        <td className="mono text-muted" style={{ fontSize: 10.5 }}>
                          {t.reason_codes.length > 0 ? t.reason_codes.join(", ") : "CLEAN_ICC"}
                        </td>
                        <td className={`mono ${t.actual_net_pnl_usd >= 0 ? "text-pos" : "text-neg"}`}>
                          {formatUsdSigned(t.actual_net_pnl_usd, true)}
                        </td>
                        <td className={`mono ${t.shadow_net_pnl_usd >= 0 ? "text-pos" : "text-neg"}`}>
                          {formatUsdSigned(t.shadow_net_pnl_usd, true)}
                        </td>
                        <td className={`mono ${t.pnl_delta_usd >= 0 ? "text-pos" : "text-neg"}`}>
                          <strong>{formatUsdSigned(t.pnl_delta_usd, true)}</strong>
                        </td>
                        <td className="mono">
                          {fmtSignedNum(t.actual_r, 2)}R → {fmtSignedNum(t.shadow_r, 2)}R
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </>
      ) : (
        <div className="text-muted mono" style={{ fontSize: 11.5 }}>
          Computing Shadow ICC replay for {symbol} ({stream})...
        </div>
      )}
    </div>
  );
};

/* ==================== 3. DESK PRESETS, SCHEDULE/OUTBOX & LOCAL MCP HUB (SWARM) ==================== */

function resolveClientSnippet(
  manifest: McpManifestResponse | null,
  tab: "claude" | "cursor" | "openclaw",
): string {
  const cfgs = manifest?.client_configs;
  if (cfgs && typeof cfgs === "object") {
    const entries = Object.entries(cfgs);
    const match = entries.find(([k]) => {
      const low = k.toLowerCase();
      if (tab === "claude") return low.includes("claude") || low.includes("stdio");
      if (tab === "cursor") return low.includes("cursor") || low.includes("windsurf") || low.includes("http");
      return low.includes("openclaw") || low.includes("claw");
    });
    if (match) {
      return typeof match[1] === "string" ? match[1] : JSON.stringify(match[1], null, 2);
    }
  }
  const serverName = manifest?.server_name || "traddy-mcp";
  if (tab === "claude") {
    return JSON.stringify(
      {
        mcpServers: {
          [serverName]: {
            command: "traddy",
            args: ["mcp", "--transport", "stdio"],
            env: { TRADDY_PAPER_ONLY: "true" },
          },
        },
      },
      null,
      2,
    );
  }
  if (tab === "cursor") {
    return JSON.stringify(
      {
        mcpServers: {
          [serverName]: {
            url: "http://127.0.0.1:9200/mcp",
            transport: "streamable-http",
          },
        },
      },
      null,
      2,
    );
  }
  return JSON.stringify(
    {
      name: serverName,
      transport: "http",
      endpoint: "http://127.0.0.1:9200/mcp",
      readOnlyMarketTools: true,
      liveOrdersBarred: true,
    },
    null,
    2,
  );
}

export const DeskScheduleMcpPanel: React.FC<{ symbol: string }> = ({ symbol }) => {
  // Multi-Agent Desk state
  const [presets, setPresets] = useState<DeskPreset[]>(
    () => api.peek<{ presets: DeskPreset[] }>("/api/desk/presets")?.presets || [],
  );
  const [runs, setRuns] = useState<DeskRunRecord[]>(
    () => api.peek<{ runs: DeskRunRecord[] }>("/api/desk/runs")?.runs || [],
  );
  const [selectedPresetId, setSelectedPresetId] = useState<string>("investment_committee");
  const [deskPrompt, setDeskPrompt] = useState<string>(
    "Audit confluence structure, VaR traffic light, and funded drawdown headroom for paper research.",
  );
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [runningDesk, setRunningDesk] = useState(false);
  const [deskNotice, setDeskNotice] = useState("");

  // Schedule & Outbox state
  const [schedule, setSchedule] = useState<ScheduleStateResponse | null>(
    () => api.peek<ScheduleStateResponse>("/api/schedule/state") ?? null,
  );
  const [schedBusyId, setSchedBusyId] = useState<string | null>(null);
  const [schedNotice, setSchedNotice] = useState("");
  const [expandedOutboxId, setExpandedOutboxId] = useState<string | null>(null);

  // MCP Hub state
  const [mcp, setMcp] = useState<McpManifestResponse | null>(
    () => api.peek<McpManifestResponse>("/api/mcp/manifest") ?? null,
  );
  const [mcpFilter, setMcpFilter] = useState("");
  const [mcpTab, setMcpTab] = useState<"claude" | "cursor" | "openclaw">("claude");
  const [copiedTab, setCopiedTab] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    const [pRes, rRes, sRes, mRes] = await Promise.allSettled([
      api.deskPresets(),
      api.deskRuns(),
      api.scheduleState(),
      api.mcpManifest(),
    ]);
    if (pRes.status === "fulfilled" && pRes.value?.presets) {
      setPresets(pRes.value.presets);
      if (pRes.value.presets.length > 0 && !pRes.value.presets.some((p) => p.id === selectedPresetId)) {
        setSelectedPresetId(pRes.value.presets[0]!.id);
      }
    }
    if (rRes.status === "fulfilled" && rRes.value?.runs) {
      setRuns(rRes.value.runs);
    }
    if (sRes.status === "fulfilled" && sRes.value) {
      setSchedule(sRes.value);
    }
    if (mRes.status === "fulfilled" && mRes.value) {
      setMcp(mRes.value);
    }
  }, [selectedPresetId]);

  useEffect(() => {
    loadAll();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const executeDeskCommittee = async () => {
    setRunningDesk(true);
    setDeskNotice("");
    try {
      const rec = await api.runDesk({
        preset_id: selectedPresetId,
        symbol,
        prompt: deskPrompt.trim() || undefined,
      });
      setRuns((prev) => [rec, ...prev.filter((r) => r.id !== rec.id)]);
      setActiveRunId(rec.id);
      setDeskNotice(
        `Committee ${rec.preset_title} completed: ${rec.decision} (${Math.round(rec.confidence * 100)}% conf · $0.00 · SHA ${rec.checkpoint_digest.slice(0, 12)})`,
      );
    } catch (e: any) {
      setDeskNotice(`Desk committee error: ${e?.message || "failed"}`);
    } finally {
      setRunningDesk(false);
    }
  };

  const triggerPlaybook = async (pb: ResearchPlaybook) => {
    setSchedBusyId(pb.id);
    setSchedNotice("");
    try {
      const delivery: OutboxDelivery = await api.runSchedulePlaybook({
        playbook_id: pb.id,
        symbol,
      });
      setSchedule((prev) =>
        prev
          ? { ...prev, outbox: [delivery, ...(prev.outbox || []).filter((o) => o.id !== delivery.id)] }
          : prev,
      );
      setExpandedOutboxId(delivery.id);
      setSchedNotice(
        `Playbook "${pb.title}" delivered to ${delivery.channel} (${delivery.status} · SHA ${delivery.sha256_digest.slice(0, 10)})`,
      );
    } catch (e: any) {
      setSchedNotice(`Playbook error: ${e?.message || "failed"}`);
    } finally {
      setSchedBusyId(null);
    }
  };

  const toggleAlertRule = async (rule: AlertRule, nextEnabled: boolean) => {
    setSchedBusyId(rule.id);
    try {
      const updated = await api.upsertScheduleAlert({
        id: rule.id,
        name: rule.name,
        trigger_kind: rule.trigger_kind,
        threshold: rule.threshold,
        channel: rule.channel,
        enabled: nextEnabled,
      });
      setSchedule((prev) =>
        prev
          ? {
              ...prev,
              alert_rules: prev.alert_rules.map((r) => (r.id === updated.id ? updated : r)),
            }
          : prev,
      );
    } catch (e: any) {
      setSchedNotice(`Alert update error: ${e?.message || "failed"}`);
    } finally {
      setSchedBusyId(null);
    }
  };

  const evaluateAlertsNow = async () => {
    setSchedBusyId("eval-alerts");
    setSchedNotice("");
    try {
      const res = await api.evaluateScheduleAlerts({ symbol });
      const freshState = await api.scheduleState().catch(() => null);
      if (freshState) setSchedule(freshState);
      setSchedNotice(
        `Evaluated alert rules on ${symbol}: ${res.triggered?.length ?? 0} triggered · Outbox total: ${res.outbox_count}`,
      );
    } catch (e: any) {
      setSchedNotice(`Alert evaluation error: ${e?.message || "failed"}`);
    } finally {
      setSchedBusyId(null);
    }
  };

  const activeRun: DeskRunRecord | null = useMemo(() => {
    if (activeRunId) {
      const found = runs.find((r) => r.id === activeRunId);
      if (found) return found;
    }
    return runs[0] || null;
  }, [runs, activeRunId]);

  const filteredTools = useMemo(() => {
    const tools = mcp?.tools || [];
    const q = mcpFilter.trim().toLowerCase();
    if (!q) return tools;
    return tools.filter(
      (t) =>
        t.name.toLowerCase().includes(q) ||
        (t.description || "").toLowerCase().includes(q) ||
        (t.category || "").toLowerCase().includes(q),
    );
  }, [mcp, mcpFilter]);

  const snippetText = useMemo(() => resolveClientSnippet(mcp, mcpTab), [mcp, mcpTab]);

  const copySnippet = async () => {
    try {
      await navigator.clipboard?.writeText(snippetText);
      setCopiedTab(mcpTab);
      window.setTimeout(() => setCopiedTab(null), 1800);
    } catch {
      // clipboard blocked in headless test
    }
  };

  const decisionBadgeCls = (dec: string) =>
    dec === "PROCEED_PAPER_RESEARCH" ? "ok" : dec === "VETO_RISK_LIMIT" ? "err" : "warn";

  return (
    <div className="stack">
      {/* A. MULTI-AGENT INSTITUTIONAL DESK PRESETS */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">
              <Users size={14} /> Multi-Agent Institutional Desk Presets ({presets.length || 6} Committees)
            </h2>
            <span className="tag ok mono">$0.00 DETERMINISTIC · SHA-256 CHECKPOINTED</span>
          </div>
          <span className="tag mono">Active Symbol: {symbol}</span>
        </div>

        <div className="ag-desk-grid">
          {presets.map((p) => {
            const active = p.id === selectedPresetId;
            return (
              <button
                key={p.id}
                type="button"
                className={`ag-desk-card ${active ? "active" : ""}`}
                onClick={() => setSelectedPresetId(p.id)}
              >
                <div className="row" style={{ justifyContent: "space-between", width: "100%" }}>
                  <strong style={{ fontSize: 12.5 }}>{p.title}</strong>
                  <span className="tag mono" style={{ fontSize: 10 }}>
                    {p.seats.length} seats
                  </span>
                </div>
                <div className="text-muted" style={{ fontSize: 11, lineHeight: 1.4 }}>
                  {p.description}
                </div>
                <div className="mono text-muted" style={{ fontSize: 10 }}>
                  {p.seats.map((s) => s.role_title).join(" → ")}
                </div>
              </button>
            );
          })}
        </div>

        <div className="row">
          <input
            aria-label="Desk Committee Research Prompt"
            className="input"
            style={{ flex: 1, minWidth: 220 }}
            value={deskPrompt}
            onChange={(e) => setDeskPrompt(e.target.value)}
            placeholder="Optional committee mandate or focus question (secrets auto-masked)..."
          />
          <button
            className="btn small primary"
            disabled={runningDesk}
            onClick={executeDeskCommittee}
          >
            <Play size={12} /> {runningDesk ? "Convening Committee..." : "Run Desk Committee"}
          </button>
        </div>

        {deskNotice && (
          <div className="panel mono" style={{ padding: 8, fontSize: 11, background: "var(--surface-subtle)" }}>
            {deskNotice}
          </div>
        )}

        {/* Active / Latest Desk Run Inspection */}
        {activeRun && (
          <div className="ag-feature-card">
            <div className="ag-feature-head">
              <div>
                <div className="ag-feature-title">
                  {activeRun.preset_title} · {activeRun.symbol}
                </div>
                <div className="ag-feature-sub">{activeRun.executive_summary}</div>
              </div>
              <div className="row" style={{ gap: 6 }}>
                <span className={`tag mono ${decisionBadgeCls(activeRun.decision)}`}>
                  {activeRun.decision}
                </span>
                <span className="tag mono">
                  Conf {Math.round(activeRun.confidence * 100)}% · {formatUsdSigned(activeRun.estimated_cost_usd)}
                </span>
              </div>
            </div>

            <div className="row mono text-muted" style={{ fontSize: 10.5, gap: 10 }}>
              <span>SHA-256: {activeRun.checkpoint_digest.slice(0, 16)}…</span>
              <span>
                Budget: {activeRun.attempts_used}/{activeRun.step_budget_cap} attempts
              </span>
              <span>VaR: {activeRun.context.var_status}</span>
              <span>DD Headroom: {fmtFinite(activeRun.context.funded_dd_headroom_pct, 1)}%</span>
              <span>DSR: {fmtFinite(activeRun.context.dsr, 2)} · PBO: {fmtFinite(activeRun.context.pbo, 2)}</span>
            </div>

            {/* Seat-by-Seat Findings */}
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Seat</th>
                    <th>Stage</th>
                    <th>Stance</th>
                    <th>Attempts</th>
                    <th>Finding & Evidence</th>
                  </tr>
                </thead>
                <tbody>
                  {(activeRun.seat_findings || []).map((sf) => {
                    const stCls =
                      sf.stance === "VETO" || sf.stance === "OBJECTION"
                        ? "err"
                        : sf.stance === "SUPPORT"
                          ? "ok"
                          : "warn";
                    return (
                      <tr key={sf.seat_id}>
                        <td className="mono">
                          <strong>{sf.role_title}</strong>
                        </td>
                        <td className="mono text-muted">{sf.stage}</td>
                        <td>
                          <span className={`tag mono ${stCls}`}>{sf.stance}</span>
                        </td>
                        <td className="mono">
                          {sf.attempt}/{sf.max_attempts}
                        </td>
                        <td>
                          <div>{sf.finding}</div>
                          {sf.evidence_metrics.length > 0 && (
                            <div className="mono text-muted" style={{ fontSize: 10 }}>
                              {sf.evidence_metrics.join(" · ")}
                            </div>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>

            <div className="grid-2" style={{ marginBottom: 0 }}>
              <div className="panel stack" style={{ padding: 10, background: "var(--surface)", gap: 4 }}>
                <div className="kpi-label text-pos">Bull Points ({activeRun.bull_points.length})</div>
                {activeRun.bull_points.length === 0 ? (
                  <div className="text-muted mono" style={{ fontSize: 11 }}>No constructive points logged.</div>
                ) : (
                  activeRun.bull_points.map((bp, i) => (
                    <div key={i} style={{ fontSize: 11.5 }}>
                      • {bp}
                    </div>
                  ))
                )}
              </div>
              <div className="panel stack" style={{ padding: 10, background: "var(--surface)", gap: 4 }}>
                <div className="kpi-label text-neg">Bear Objections ({activeRun.bear_objections.length})</div>
                {activeRun.bear_objections.length === 0 ? (
                  <div className="text-muted mono" style={{ fontSize: 11 }}>No risk objections raised.</div>
                ) : (
                  activeRun.bear_objections.map((bo, i) => (
                    <div key={i} style={{ fontSize: 11.5 }}>
                      • {bo}
                    </div>
                  ))
                )}
              </div>
            </div>

            {runs.length > 1 && (
              <div className="row" style={{ gap: 6 }}>
                <span className="mono text-muted" style={{ fontSize: 10.5 }}>
                  Recent Runs:
                </span>
                {runs.slice(0, 5).map((r) => (
                  <button
                    key={r.id}
                    className={`btn small ${r.id === activeRun.id ? "primary" : ""}`}
                    onClick={() => setActiveRunId(r.id)}
                  >
                    {r.preset_title} ({r.symbol})
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      {/* B. SCHEDULED RESEARCH BRIEFS & ALERT OUTBOX */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">Scheduled Research Briefs & Secret-Masked Alert Outbox</h2>
            <span className="tag ok mono">DRY_RUN_OUTBOX · $0.00</span>
          </div>
          <button
            className="btn small primary"
            disabled={schedBusyId === "eval-alerts"}
            onClick={evaluateAlertsNow}
          >
            {schedBusyId === "eval-alerts" ? "Evaluating..." : "Evaluate Alerts Now"}
          </button>
        </div>

        {schedNotice && (
          <div className="panel mono" style={{ padding: 8, fontSize: 11, background: "var(--surface-subtle)" }}>
            {schedNotice}
          </div>
        )}

        {/* 5 Research Playbook Buttons */}
        <div className="ag-grid-5">
          {(schedule?.playbooks || []).map((pb) => (
            <div
              key={pb.id}
              className="panel stack"
              style={{ padding: 10, background: "var(--surface-subtle)", gap: 6, justifyContent: "space-between" }}
            >
              <div className="stack" style={{ gap: 3 }}>
                <strong style={{ fontSize: 12 }}>{pb.title}</strong>
                <span className="mono text-muted" style={{ fontSize: 10 }}>
                  cron: {pb.suggested_cron}
                </span>
                <div className="text-muted" style={{ fontSize: 10.5, lineHeight: 1.35 }}>
                  {pb.description}
                </div>
              </div>
              <button
                className="btn small"
                disabled={schedBusyId === pb.id}
                onClick={() => triggerPlaybook(pb)}
              >
                <Play size={11} /> {schedBusyId === pb.id ? "Running..." : "Run Brief Now"}
              </button>
            </div>
          ))}
        </div>

        <div className="grid-2" style={{ marginBottom: 0 }}>
          {/* Alert Rules */}
          <div className="panel stack" style={{ padding: 12, background: "var(--surface-subtle)", gap: 8 }}>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="kpi-label">
                Deterministic Alert Rules ({(schedule?.alert_rules || []).length})
              </span>
              <span className="tag mono">Fail-Closed Local First</span>
            </div>
            <div className="ag-list">
              {(schedule?.alert_rules || []).map((rule) => (
                <div key={rule.id} className="ag-list-row">
                  <div className="ag-list-main">
                    <span className={`ag-dot ${rule.enabled ? "ok" : ""}`} />
                    <div style={{ minWidth: 0 }}>
                      <div className="ag-list-title">{rule.name}</div>
                      <div className="ag-list-sub mono">
                        {rule.trigger_kind} · threshold {fmtFinite(rule.threshold, 2)} · {rule.channel}
                      </div>
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={rule.enabled}
                    disabled={schedBusyId === rule.id}
                    title={`Toggle ${rule.name}`}
                    onChange={(next) => toggleAlertRule(rule, next)}
                  />
                </div>
              ))}
              {(schedule?.alert_rules || []).length === 0 && (
                <div className="text-muted mono" style={{ fontSize: 11 }}>
                  No alert rules configured yet.
                </div>
              )}
            </div>
          </div>

          {/* Live Outbox Delivery Feed */}
          <div className="panel stack" style={{ padding: 12, background: "var(--surface-subtle)", gap: 8 }}>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="kpi-label">
                Outbox Delivery Feed ({(schedule?.outbox || []).length})
              </span>
              <span className="tag ok mono">SECRETS REDACTED</span>
            </div>
            <div className="stack" style={{ gap: 6, maxHeight: 240, overflowY: "auto" }}>
              {(schedule?.outbox || []).slice(0, 12).map((item) => {
                const isOpen = expandedOutboxId === item.id;
                return (
                  <div
                    key={item.id}
                    className="panel stack"
                    style={{ padding: 8, background: "var(--surface)", gap: 4 }}
                  >
                    <div className="row" style={{ justifyContent: "space-between" }}>
                      <strong style={{ fontSize: 11.5 }}>{item.title}</strong>
                      <div className="row" style={{ gap: 5 }}>
                        <span className="tag ok mono" style={{ fontSize: 10 }}>
                          {item.channel}
                        </span>
                        <button
                          className="btn small"
                          onClick={() => setExpandedOutboxId(isOpen ? null : item.id)}
                        >
                          {isOpen ? "Hide" : "Preview"}
                        </button>
                      </div>
                    </div>
                    <div className="mono text-muted" style={{ fontSize: 10 }}>
                      {item.status} · SHA {item.sha256_digest.slice(0, 12)} · {item.created_at}
                    </div>
                    {isOpen && (
                      <pre className="code-block mono" style={{ maxHeight: 150, fontSize: 10.5 }}>
                        {item.payload_preview}
                      </pre>
                    )}
                  </div>
                );
              })}
              {(schedule?.outbox || []).length === 0 && (
                <div className="text-muted mono" style={{ fontSize: 11 }}>
                  Run any Research Playbook or click "Evaluate Alerts Now" to inspect dry-run outbox envelopes.
                </div>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* C. LOCAL MCP SERVER HUB (traddy-mcp) */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">
              <Terminal size={14} /> Local MCP Server Hub ({mcp?.server_name || "traddy-mcp"} v
              {mcp?.version || "0.8.0"})
            </h2>
            <span className="tag ok mono">
              {mcp?.tool_count ?? (mcp?.tools || []).length} Tools
            </span>
            <span className="tag err mono">
              <ShieldCheck size={11} />{" "}
              {mcp?.live_orders_barred_off_mcp !== false
                ? "LIVE ORDERS BARRED OFF MCP"
                : "GUARD CHECK"}
            </span>
            <span className="tag ok mono">API {formatUsdSigned(mcp?.api_cost_usd ?? 0)}</span>
          </div>
          <div className="row" style={{ gap: 6 }}>
            {(mcp?.transports || ["stdio", "streamable-http"]).map((tr) => (
              <span key={tr} className="tag mono">
                {tr}
              </span>
            ))}
          </div>
        </div>

        <div className="grid-2" style={{ marginBottom: 0 }}>
          {/* Filterable Native MCP Tool Directory */}
          <div className="stack" style={{ gap: 8 }}>
            <div className="row">
              <div className="row" style={{ flex: 1, position: "relative" }}>
                <Search
                  size={13}
                  style={{ position: "absolute", left: 9, color: "var(--muted)", pointerEvents: "none" }}
                />
                <input
                  aria-label="Filter MCP Tools"
                  className="input mono"
                  style={{ width: "100%", paddingLeft: 28 }}
                  value={mcpFilter}
                  onChange={(e) => setMcpFilter(e.target.value)}
                  placeholder={`Filter ${mcp?.tool_count ?? 26} MCP tools by name or description...`}
                />
              </div>
              <span className="mono text-muted" style={{ fontSize: 11 }}>
                {filteredTools.length}/{mcp?.tools?.length ?? 0}
              </span>
            </div>
            <div className="table-wrap" style={{ maxHeight: 260, overflowY: "auto" }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>MCP Tool</th>
                    <th>Scope</th>
                    <th>Description</th>
                  </tr>
                </thead>
                <tbody>
                  {filteredTools.map((tool) => (
                    <tr key={tool.name}>
                      <td className="mono">
                        <strong>{tool.name}</strong>
                      </td>
                      <td>
                        <span className="tag ok mono" style={{ fontSize: 9.5 }}>
                          {tool.read_only === false ? "PAPER" : "READ-ONLY"}
                        </span>
                      </td>
                      <td className="text-muted" style={{ fontSize: 11 }}>
                        {tool.description}
                      </td>
                    </tr>
                  ))}
                  {filteredTools.length === 0 && (
                    <tr>
                      <td colSpan={3} className="text-muted mono">
                        No MCP tools match "{mcpFilter}".
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>

          {/* Client Config Snippets */}
          <div className="stack" style={{ gap: 8 }}>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <SegmentedControl
                size="sm"
                ariaLabel="MCP Client Config Target"
                value={mcpTab}
                onChange={setMcpTab}
                options={[
                  { value: "claude", label: "Claude Desktop (stdio)" },
                  { value: "cursor", label: "Cursor / Windsurf (HTTP /mcp)" },
                  { value: "openclaw", label: "OpenClaw" },
                ]}
              />
              <button className="btn small" onClick={copySnippet}>
                {copiedTab === mcpTab ? <Check size={12} /> : <Copy size={12} />}
                {copiedTab === mcpTab ? "Copied" : "Copy Config"}
              </button>
            </div>
            <pre className="code-block mono" style={{ maxHeight: 260, fontSize: 11 }}>
              {snippetText}
            </pre>
          </div>
        </div>
      </div>
    </div>
  );
};
