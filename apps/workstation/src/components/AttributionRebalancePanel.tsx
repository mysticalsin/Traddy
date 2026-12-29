import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Download, RefreshCw, Scale, ShieldCheck, Layers } from "lucide-react";
import { api, vibePaths } from "../api";
import { SegmentedControl } from "./AgentlyPrimitives";
import { downloadSafeCsv } from "../utils/export";
import { formatUsdSigned } from "../utils/format";
import type {
  BrinsonAttributionBundle,
  RebalanceProposalReport,
} from "../types";

function fmtPctSafe(v: number | null | undefined, decimals = 2): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "—";
  const pct = v * 100;
  const clean = Math.abs(pct) < 1e-12 ? 0 : pct;
  return `${clean.toFixed(decimals)}%`;
}

function fmtSignedPctSafe(v: number | null | undefined, decimals = 2): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "—";
  const pct = v * 100;
  const clean = Math.abs(pct) < 1e-12 ? 0 : pct;
  const sign = clean > 0 ? "+" : "";
  return `${sign}${clean.toFixed(decimals)}%`;
}

function fmtBpsSafe(v: number | null | undefined, decimals = 1): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "—";
  const clean = Math.abs(v) < 1e-12 ? 0 : v;
  const sign = clean > 0 ? "+" : "";
  return `${sign}${clean.toFixed(decimals)} bps`;
}

function buildTargetPreset(
  preset: "equal_weight" | "gold_tilt" | "balanced_hedge",
  symbols: string[],
): Record<string, number> {
  const list = symbols.length > 0 ? symbols : ["XAUUSD", "XAGUSD", "EURUSD", "US30", "USDJPY"];
  const target: Record<string, number> = {};
  if (preset === "equal_weight") {
    const w = Number((0.9 / list.length).toFixed(4));
    for (const s of list) target[s] = w;
    return target;
  }
  if (preset === "gold_tilt") {
    for (const s of list) {
      const up = s.toUpperCase();
      if (up === "XAUUSD") target[s] = 0.4;
      else if (up === "XAGUSD") target[s] = 0.15;
      else if (up === "US30") target[s] = 0.15;
      else if (up === "EURUSD") target[s] = 0.1;
      else if (up === "USDJPY") target[s] = -0.1;
      else target[s] = 0.05;
    }
    return target;
  }
  // balanced_hedge: moderate long risk + defensive FX cash buffer
  for (const s of list) {
    const up = s.toUpperCase();
    if (up === "XAUUSD") target[s] = 0.25;
    else if (up === "US30") target[s] = 0.2;
    else if (up === "EURUSD") target[s] = 0.15;
    else if (up === "XAGUSD") target[s] = 0.1;
    else if (up === "USDJPY") target[s] = -0.1;
    else target[s] = 0.05;
  }
  return target;
}

export interface AttributionRebalancePanelProps {
  symbol: string;
  symbols: string[];
  activeWeights: Record<string, number>;
  onToast?: (msg: string, tone?: "ok" | "warn" | "danger") => void;
}

export const AttributionRebalancePanel: React.FC<AttributionRebalancePanelProps> = ({
  symbol,
  symbols,
  activeWeights,
  onToast,
}) => {
  const [periods, setPeriods] = useState<string>("4");
  const [attrData, setAttrData] = useState<BrinsonAttributionBundle | null>(
    () => api.peek<BrinsonAttributionBundle>(vibePaths.riskAttribution(4)) ?? null,
  );
  const [attrLoading, setAttrLoading] = useState<boolean>(
    () => !api.peek<BrinsonAttributionBundle>(vibePaths.riskAttribution(4)),
  );
  const [attrError, setAttrError] = useState<string>("");

  // Value-Only Rebalance Planner state
  const [equityInput, setEquityInput] = useState<string>("100000");
  const [slippageInput, setSlippageInput] = useState<string>("5");
  const [rebalancePreset, setRebalancePreset] = useState<
    "equal_weight" | "gold_tilt" | "balanced_hedge"
  >("equal_weight");
  const [rebalanceReport, setRebalanceReport] = useState<RebalanceProposalReport | null>(null);
  const [rebalanceBusy, setRebalanceBusy] = useState<boolean>(false);
  const [rebalanceError, setRebalanceError] = useState<string>("");

  const loadAttribution = useCallback(async (numPeriods: number) => {
    const cached = api.peek<BrinsonAttributionBundle>(vibePaths.riskAttribution(numPeriods));
    if (cached) {
      setAttrData(cached);
      setAttrLoading(false);
    }
    setAttrError("");
    try {
      const res = await api.riskAttribution(numPeriods);
      setAttrData(res);
    } catch (e: any) {
      setAttrError(e?.message || "Failed to compute Brinson–Fachler attribution");
    } finally {
      setAttrLoading(false);
    }
  }, []);

  useEffect(() => {
    loadAttribution(Number(periods) || 4);
  }, [loadAttribution, periods]);

  const runRebalanceProposal = useCallback(
    async (
      presetOverride?: "equal_weight" | "gold_tilt" | "balanced_hedge",
      silent = false,
    ) => {
      const chosenPreset = presetOverride ?? rebalancePreset;
      const eq = Number(equityInput);
      const slip = Number(slippageInput);
      if (!Number.isFinite(eq) || eq <= 0) {
        setRebalanceError("Total equity must be a positive USD amount.");
        return;
      }
      if (!Number.isFinite(slip) || slip < 0 || slip > 500) {
        setRebalanceError("Slippage must be between 0 and 500 bps.");
        return;
      }
      const universe =
        symbols.length > 0
          ? symbols
          : attrData?.symbols && attrData.symbols.length > 0
            ? attrData.symbols
            : Object.keys(activeWeights);
      const targetWeights = buildTargetPreset(chosenPreset, universe);
      setRebalanceBusy(true);
      setRebalanceError("");
      try {
        const res = await api.proposeRebalance({
          total_equity_usd: eq,
          current_weights: Object.keys(activeWeights).length > 0 ? activeWeights : undefined,
          target_weights: targetWeights,
          slippage_bps: slip,
        });
        setRebalanceReport(res);
        if (!silent) {
          onToast?.(
            `Value-only rebalance proposal computed (zero orders · turnover ${res.one_way_turnover_pct.toFixed(1)}%)`,
            "ok",
          );
        }
      } catch (e: any) {
        const msg = e?.message || "Rebalance calculation failed";
        setRebalanceError(msg);
        if (!silent) onToast?.(`Rebalance error: ${msg}`, "danger");
      } finally {
        setRebalanceBusy(false);
      }
    },
    [rebalancePreset, equityInput, slippageInput, symbols, attrData?.symbols, activeWeights, onToast],
  );

  // Auto-populate initial value-only rebalance proposal once universe symbols are ready
  useEffect(() => {
    if (!rebalanceReport && (symbols.length > 0 || (attrData?.symbols?.length ?? 0) > 0)) {
      runRebalanceProposal("equal_weight", true);
    }
  }, [rebalanceReport, symbols.length, attrData?.symbols?.length, runRebalanceProposal]);

  const linked = attrData?.linked;
  const maxAbsSectorEffect = useMemo(() => {
    if (!linked || !linked.sectors.length) return 0.01;
    return Math.max(
      0.0005,
      ...linked.sectors.map((s) =>
        Number.isFinite(s.total_effect) ? Math.abs(s.total_effect) : 0,
      ),
    );
  }, [linked]);

  const exportAttributionCsv = () => {
    if (!attrData) return;
    const headers = [
      "sector",
      "allocation_pct",
      "selection_pct",
      "interaction_pct",
      "total_effect_pct",
      "periods_linked",
      "provenance",
    ];
    const rows = attrData.linked.sectors.map((s) => [
      s.sector,
      Number((s.allocation * 100).toFixed(4)),
      Number((s.selection * 100).toFixed(4)),
      Number((s.interaction * 100).toFixed(4)),
      Number((s.total_effect * 100).toFixed(4)),
      attrData.linked.periods_linked,
      attrData.provenance,
    ]);
    downloadSafeCsv(`vesper_brinson_attribution_${symbol}_${periods}p.csv`, headers, rows);
    onToast?.("Exported formula-safe Brinson–Fachler & Carino Attribution CSV", "ok");
  };

  const exportRebalanceCsv = () => {
    if (!rebalanceReport) return;
    const headers = [
      "symbol",
      "current_weight",
      "target_weight",
      "drift_bps",
      "current_value_usd",
      "target_value_usd",
      "delta_value_usd",
      "action",
      "estimated_cost_usd",
      "value_only_proposal",
      "executes_orders",
    ];
    const rows = rebalanceReport.rows.map((r) => [
      r.symbol,
      Number(r.current_weight.toFixed(6)),
      Number(r.target_weight.toFixed(6)),
      Number(r.drift_bps.toFixed(2)),
      Number(r.current_value_usd.toFixed(2)),
      Number(r.target_value_usd.toFixed(2)),
      Number(r.delta_value_usd.toFixed(2)),
      r.action,
      Number(r.estimated_cost_usd.toFixed(2)),
      rebalanceReport.value_only_proposal,
      rebalanceReport.executes_orders,
    ]);
    downloadSafeCsv(`vesper_value_only_rebalance_${rebalancePreset}.csv`, headers, rows);
    onToast?.("Exported formula-safe Value-Only Rebalance CSV (zero orders)", "ok");
  };

  return (
    <div className="grid-2" style={{ marginBottom: 0 }}>
      {/* A. BRINSON–FACHLER & CARINO MULTI-PERIOD ATTRIBUTION */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">
              <Layers size={14} /> Brinson–Fachler & Carino Multi-Period Attribution
            </h2>
            {linked && (
              <span
                className={`tag mono ${Math.abs(linked.identity_residual) < 1e-8 ? "ok" : "warn"}`}
                title="Exact logarithmic Carino linking identity residual |Active - (Alloc + Select + Inter)|"
              >
                Residual {fmtPctSafe(linked.identity_residual, 4)}
              </span>
            )}
            <span className="tag warn mono">SYNTHETIC · PAPER ONLY</span>
          </div>
          <div className="row" style={{ gap: 6 }}>
            <SegmentedControl
              size="sm"
              ariaLabel="Attribution Period Slices"
              value={periods}
              onChange={(v) => setPeriods(v)}
              options={[
                { value: "2", label: "2P" },
                { value: "4", label: "4P" },
                { value: "6", label: "6P" },
              ]}
            />
            <button
              className="btn small"
              disabled={!attrData}
              onClick={exportAttributionCsv}
              title="Download formula-injection-safe RFC-4180 CSV"
            >
              <Download size={12} /> CSV
            </button>
          </div>
        </div>

        {attrError && (
          <div className="panel mono text-neg" style={{ padding: 8, fontSize: 11.5 }}>
            {attrError}
          </div>
        )}

        {attrLoading && !linked ? (
          <div className="mono text-muted" style={{ fontSize: 11.5, padding: 12 }}>
            Computing chronological Brinson–Fachler slices and Carino logarithmic linking...
          </div>
        ) : linked ? (
          <>
            <div className="grid-4" style={{ marginBottom: 0 }}>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Active Return</div>
                <div
                  className={`kpi-value mono ${linked.active_return >= 0 ? "text-pos" : "text-neg"}`}
                  style={{ fontSize: 17 }}
                >
                  {fmtSignedPctSafe(linked.active_return, 2)}
                </div>
                <div className="kpi-meta mono">
                  Port {fmtSignedPctSafe(linked.portfolio_return, 2)} · Bmk{" "}
                  {fmtSignedPctSafe(linked.benchmark_return, 2)}
                </div>
              </div>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Allocation</div>
                <div
                  className={`kpi-value mono ${linked.allocation >= 0 ? "text-pos" : "text-neg"}`}
                  style={{ fontSize: 17 }}
                >
                  {fmtSignedPctSafe(linked.allocation, 2)}
                </div>
                <div className="kpi-meta mono">Active weight tilt</div>
              </div>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Selection</div>
                <div
                  className={`kpi-value mono ${linked.selection >= 0 ? "text-pos" : "text-neg"}`}
                  style={{ fontSize: 17 }}
                >
                  {fmtSignedPctSafe(linked.selection, 2)}
                </div>
                <div className="kpi-meta mono">Causal 5-bar timing</div>
              </div>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Interaction</div>
                <div
                  className={`kpi-value mono ${linked.interaction >= 0 ? "text-pos" : "text-neg"}`}
                  style={{ fontSize: 17 }}
                >
                  {fmtSignedPctSafe(linked.interaction, 2)}
                </div>
                <div className="kpi-meta mono">{linked.periods_linked} linked slices</div>
              </div>
            </div>

            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Asset</th>
                    <th>Alloc</th>
                    <th>Select</th>
                    <th>Inter</th>
                    <th>Total Effect</th>
                    <th style={{ width: 96 }}>Contribution</th>
                  </tr>
                </thead>
                <tbody>
                  {linked.sectors.map((s) => {
                    const widthPct = Math.min(
                      100,
                      (Math.abs(s.total_effect) / maxAbsSectorEffect) * 100,
                    );
                    const isPos = s.total_effect >= 0;
                    return (
                      <tr key={s.sector}>
                        <td className="mono">
                          <strong>{s.sector}</strong>
                        </td>
                        <td className={`mono ${s.allocation >= 0 ? "text-pos" : "text-neg"}`}>
                          {fmtSignedPctSafe(s.allocation, 2)}
                        </td>
                        <td className={`mono ${s.selection >= 0 ? "text-pos" : "text-neg"}`}>
                          {fmtSignedPctSafe(s.selection, 2)}
                        </td>
                        <td className={`mono ${s.interaction >= 0 ? "text-pos" : "text-neg"}`}>
                          {fmtSignedPctSafe(s.interaction, 2)}
                        </td>
                        <td className={`mono ${isPos ? "text-pos" : "text-neg"}`}>
                          <strong>{fmtSignedPctSafe(s.total_effect, 2)}</strong>
                        </td>
                        <td>
                          <div
                            style={{
                              height: 8,
                              background: "var(--fill)",
                              borderRadius: 4,
                              overflow: "hidden",
                            }}
                          >
                            <div
                              style={{
                                width: `${widthPct.toFixed(1)}%`,
                                height: "100%",
                                background: isPos ? "var(--positive)" : "var(--negative)",
                                borderRadius: 4,
                              }}
                            />
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>

            <div className="row mono text-muted" style={{ fontSize: 10.5, flexWrap: "wrap", gap: 8 }}>
              {(attrData?.periods || []).map((p, idx) => (
                <span key={p.period_label} className="tag mono">
                  P{idx + 1}: {fmtSignedPctSafe(p.active_return, 2)} (k=
                  {(linked.scaling_factors[idx] ?? 1).toFixed(3)})
                </span>
              ))}
            </div>
          </>
        ) : null}
      </div>

      {/* B. DETERMINISTIC VALUE-ONLY PORTFOLIO REBALANCE PLANNER (ZERO ORDERS) */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row">
            <h2 className="panel-title">
              <Scale size={14} /> Value-Only Portfolio Rebalance Planner
            </h2>
            <span className="tag ok mono">
              <ShieldCheck size={11} /> VALUE-ONLY PROPOSAL · ZERO ORDERS
            </span>
          </div>
          <div className="row" style={{ gap: 6 }}>
            <button
              className="btn small"
              disabled={!rebalanceReport}
              onClick={exportRebalanceCsv}
              title="Download formula-injection-safe RFC-4180 CSV"
            >
              <Download size={12} /> CSV
            </button>
          </div>
        </div>

        <div className="row" style={{ gap: 8, flexWrap: "wrap", alignItems: "flex-end" }}>
          <label className="stack" style={{ gap: 3 }}>
            <span className="kpi-label">Equity (USD)</span>
            <input
              aria-label="Rebalance Equity USD"
              className="input mono"
              style={{ width: 112 }}
              value={equityInput}
              onChange={(e) => setEquityInput(e.target.value)}
            />
          </label>
          <label className="stack" style={{ gap: 3 }}>
            <span className="kpi-label">Slippage (bps)</span>
            <input
              aria-label="Rebalance Slippage Bps"
              className="input mono"
              style={{ width: 76 }}
              value={slippageInput}
              onChange={(e) => setSlippageInput(e.target.value)}
            />
          </label>
          <div className="row" style={{ gap: 4, flexWrap: "wrap" }}>
            {(
              [
                ["equal_weight", "Equal Weight"],
                ["gold_tilt", "Gold Tilt"],
                ["balanced_hedge", "Balanced Hedge"],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                className={`btn small ${rebalancePreset === key ? "primary" : ""}`}
                disabled={rebalanceBusy}
                onClick={() => {
                  setRebalancePreset(key);
                  runRebalanceProposal(key);
                }}
              >
                {label}
              </button>
            ))}
            <button
              className="btn small"
              disabled={rebalanceBusy}
              onClick={() => runRebalanceProposal()}
            >
              <RefreshCw size={11} /> {rebalanceBusy ? "Computing..." : "Recompute"}
            </button>
          </div>
        </div>

        {rebalanceError && (
          <div className="panel mono text-neg" style={{ padding: 8, fontSize: 11.5 }}>
            {rebalanceError}
          </div>
        )}

        {rebalanceReport && (
          <>
            <div className="grid-3" style={{ marginBottom: 0 }}>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">One-Way Turnover</div>
                <div className="kpi-value mono" style={{ fontSize: 17 }}>
                  {rebalanceReport.one_way_turnover_pct.toFixed(2)}%
                </div>
                <div className="kpi-meta mono">
                  Gross {(rebalanceReport.current_gross_weight * 100).toFixed(0)}% →{" "}
                  {(rebalanceReport.target_gross_weight * 100).toFixed(0)}%
                </div>
              </div>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Est. Slippage Cost</div>
                <div className="kpi-value mono" style={{ fontSize: 17 }}>
                  ${rebalanceReport.total_estimated_cost_usd.toFixed(2)}
                </div>
                <div className="kpi-meta mono">
                  {rebalanceReport.estimated_cost_bps.toFixed(2)} bps @ {rebalanceReport.slippage_bps} bps
                </div>
              </div>
              <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                <div className="kpi-label">Dollar Conservation</div>
                <div className="kpi-value mono text-pos" style={{ fontSize: 17 }}>
                  {formatUsdSigned(rebalanceReport.net_delta_check_usd)}
                </div>
                <div className="kpi-meta mono">
                  executes_orders={String(rebalanceReport.executes_orders)}
                </div>
              </div>
            </div>

            <div className="table-wrap" style={{ maxHeight: 240, overflowY: "auto" }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Asset</th>
                    <th>Cur Wt</th>
                    <th>Tgt Wt</th>
                    <th>Drift</th>
                    <th>Delta ($)</th>
                    <th>Action</th>
                    <th>Est. Cost</th>
                  </tr>
                </thead>
                <tbody>
                  {rebalanceReport.rows.map((r) => (
                    <tr key={r.symbol}>
                      <td className="mono">
                        <strong>{r.symbol}</strong>
                      </td>
                      <td className="mono">{fmtPctSafe(r.current_weight, 1)}</td>
                      <td className="mono">{fmtPctSafe(r.target_weight, 1)}</td>
                      <td className="mono">{fmtBpsSafe(r.drift_bps, 0)}</td>
                      <td
                        className={`mono ${
                          r.delta_value_usd > 1e-3
                            ? "text-pos"
                            : r.delta_value_usd < -1e-3
                              ? "text-neg"
                              : "text-muted"
                        }`}
                      >
                        {formatUsdSigned(r.delta_value_usd)}
                      </td>
                      <td>
                        <span
                          className={`tag mono ${
                            r.action === "INCREASE_ALLOCATION"
                              ? "ok"
                              : r.action === "REDUCE_ALLOCATION"
                                ? "warn"
                                : ""
                          }`}
                          style={{ fontSize: 9.5 }}
                        >
                          {r.action === "INCREASE_ALLOCATION"
                            ? "INCREASE"
                            : r.action === "REDUCE_ALLOCATION"
                              ? "REDUCE"
                              : "HOLD"}
                        </span>
                      </td>
                      <td className="mono">${r.estimated_cost_usd.toFixed(2)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            <div className="mono text-muted" style={{ fontSize: 10.5 }}>
              {rebalanceReport.provenance_note}
            </div>
          </>
        )}
      </div>
    </div>
  );
};
