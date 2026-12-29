import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Download, Plus, RefreshCw, ShieldAlert, Trash2, Zap } from "lucide-react";
import { api, vibePaths } from "../api";
import { EditorialHeader, SegmentedControl } from "../components/AgentlyPrimitives";
import { AttributionRebalancePanel } from "../components/AttributionRebalancePanel";
import { WorkspaceStatusState } from "../components/WorkspaceStatusState";
import { downloadSafeCsv, downloadSafeJson } from "../utils/export";
import { formatPrice, formatUsdSigned, humanizeEnum } from "../utils/format";
import type {
  AssetRiskContribution,
  CorrelationPair,
  IvObservation,
  IvSurfaceDiagnostics,
  OptionKind,
  OptionLeg,
  OptionsLabApiResponse,
  OptionsPayoffReport,
  OptionsStrategySpec,
  RiskXrayApiResponse,
} from "../types";

/* ==================== ZERO-NAN FORMATTING & COLOR HELPERS (EXPORTED FOR TESTS) ==================== */

export function fmtFinite(value: unknown, decimals = 2, fallback = "—"): string {
  if (value === null || value === undefined || value === "") return fallback;
  const n = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(n)) return fallback;
  const clean = Math.abs(n) < 1e-12 ? 0 : n;
  return clean.toFixed(decimals);
}

export function fmtPct(value: unknown, decimals = 2, isDecimalFraction = true, fallback = "—"): string {
  if (value === null || value === undefined || value === "") return fallback;
  const n = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(n)) return fallback;
  const pct = isDecimalFraction ? n * 100 : n;
  const clean = Math.abs(pct) < 1e-12 ? 0 : pct;
  return `${clean.toFixed(decimals)}%`;
}

export function fmtSignedPct(
  value: unknown,
  decimals = 2,
  isDecimalFraction = false,
  fallback = "—",
): string {
  if (value === null || value === undefined || value === "") return fallback;
  const n = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(n)) return fallback;
  const pct = isDecimalFraction ? n * 100 : n;
  const clean = Math.abs(pct) < 1e-12 ? 0 : pct;
  const sign = clean > 0 ? "+" : "";
  return `${sign}${clean.toFixed(decimals)}%`;
}

export function fmtSignedNum(value: unknown, decimals = 2, fallback = "—"): string {
  if (value === null || value === undefined || value === "") return fallback;
  const n = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(n)) return fallback;
  const clean = Math.abs(n) < 1e-12 ? 0 : n;
  const sign = clean > 0 ? "+" : "";
  return `${sign}${clean.toFixed(decimals)}`;
}

/**
 * Returns theme-safe background & ink style for a correlation or shift-delta heatmap cell.
 * Positive co-movement / stress shift tints warm coral; negative / natural hedge tints emerald sage.
 */
export function corrCellStyle(
  value: number | null | undefined,
  mode: "recent" | "baseline" | "delta",
): React.CSSProperties {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return { background: "var(--fill)", color: "var(--muted-dim)" };
  }
  const scale = mode === "delta" ? 0.6 : 1.0;
  const intensity = Math.min(1, Math.abs(value) / scale);
  const alpha = (0.06 + intensity * 0.28).toFixed(3);
  if (value > 0.04) {
    return {
      background: `rgba(238, 120, 103, ${alpha})`,
      color: intensity > 0.55 ? "var(--ink)" : "var(--ink-secondary)",
    };
  }
  if (value < -0.04) {
    return {
      background: `rgba(124, 196, 154, ${alpha})`,
      color: intensity > 0.55 ? "var(--ink)" : "var(--ink-secondary)",
    };
  }
  return { background: "var(--fill)", color: "var(--muted)" };
}

/**
 * Returns theme-safe background & ink style for a Spot × IV P&L heat-grid cell.
 */
export function heatCellStyle(value: number, maxAbs: number): React.CSSProperties {
  if (!Number.isFinite(value)) {
    return { background: "var(--fill)", color: "var(--muted-dim)" };
  }
  const denom = Number.isFinite(maxAbs) && maxAbs > 1e-9 ? maxAbs : 1;
  const intensity = Math.min(1, Math.abs(value) / denom);
  const alpha = (0.05 + intensity * 0.28).toFixed(3);
  if (value > 1e-6) {
    return {
      background: `rgba(124, 196, 154, ${alpha})`,
      color: "var(--ink)",
    };
  }
  if (value < -1e-6) {
    return {
      background: `rgba(238, 120, 103, ${alpha})`,
      color: "var(--ink)",
    };
  }
  return { background: "var(--fill)", color: "var(--muted)" };
}

const PRESET_LABELS: Record<string, string> = {
  iron_condor: "Iron Condor",
  bull_call_spread: "Bull Call Spread",
  long_straddle: "Long Straddle",
  protective_collar: "Protective Collar",
  covered_call: "Covered Call",
};

const PRESET_ORDER = [
  "iron_condor",
  "bull_call_spread",
  "long_straddle",
  "protective_collar",
  "covered_call",
];

function buildWeightPreset(
  preset: "balanced" | "gold_hedge" | "risk_parity",
  symbols: string[],
): Record<string, number> {
  const list = symbols.length > 0 ? symbols : ["XAUUSD", "XAGUSD", "MNQ", "US30", "USDJPY"];
  const weights: Record<string, number> = {};
  if (preset === "balanced") {
    const w = Number((1 / list.length).toFixed(3));
    for (const s of list) weights[s] = w;
    return weights;
  }
  if (preset === "gold_hedge") {
    for (const s of list) {
      const up = s.toUpperCase();
      if (up === "XAUUSD") weights[s] = 0.55;
      else if (up === "XAGUSD") weights[s] = 0.15;
      else if (up === "MNQ") weights[s] = 0.2;
      else if (up === "USDJPY") weights[s] = -0.25;
      else if (up === "US30") weights[s] = 0.15;
      else weights[s] = 0.05;
    }
    return weights;
  }
  // Risk parity heuristic: lower weights on high-vol metals/indices, higher on FX/rates
  const raw: Record<string, number> = {};
  let sum = 0;
  for (const s of list) {
    const up = s.toUpperCase();
    const invVol =
      up.includes("JPY") || up.includes("EUR") || up.includes("GBP")
        ? 1.6
        : up.includes("US30") || up.includes("SPY") || up.includes("TLT")
          ? 1.15
          : up.includes("XAU")
            ? 0.95
            : 0.65;
    raw[s] = invVol;
    sum += invVol;
  }
  for (const s of list) {
    weights[s] = Number(((raw[s] ?? 1) / (sum || 1)).toFixed(3));
  }
  return weights;
}

/* ==================== INLINE SVG OPTIONS PAYOFF CURVE ==================== */

const OptionsPayoffSvg: React.FC<{ report: OptionsPayoffReport; symbol: string }> = ({
  report,
  symbol,
}) => {
  const spots = report.spot_grid || [];
  const expiry = report.expiry_payoff_curve || [];
  const pre = report.pre_expiry_payoff_curve || [];
  const altExpiry = report.alternative_expiry_payoff_curve || [];
  const altPre = report.alternative_pre_expiry_payoff_curve || [];

  if (spots.length < 2 || expiry.length < 2) {
    return (
      <div className="ag-svg-wrap text-muted mono" style={{ fontSize: 11.5, padding: 24, textAlign: "center" }}>
        No payoff points available for current strategy specification.
      </div>
    );
  }

  const W = 720;
  const H = 240;
  const padL = 62;
  const padR = 18;
  const padT = 16;
  const padB = 30;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const allY = [...expiry, ...pre, ...altExpiry, ...altPre, 0].filter((v) => Number.isFinite(v));
  let minY = Math.min(...allY);
  let maxY = Math.max(...allY);
  if (Math.abs(maxY - minY) < 1e-6) {
    minY -= 1;
    maxY += 1;
  }
  const yPad = (maxY - minY) * 0.08;
  minY -= yPad;
  maxY += yPad;

  const minX = spots[0]!;
  const maxX = spots[spots.length - 1]!;
  const xSpan = Math.max(1e-6, maxX - minX);
  const ySpan = Math.max(1e-6, maxY - minY);

  const xOf = (s: number) => padL + ((s - minX) / xSpan) * plotW;
  const yOf = (v: number) => padT + (1 - (v - minY) / ySpan) * plotH;

  const toPolyline = (ys: number[]) =>
    ys
      .map((v, idx) => {
        const s = spots[idx];
        if (s === undefined || !Number.isFinite(v) || !Number.isFinite(s)) return null;
        return `${xOf(s).toFixed(1)},${yOf(v).toFixed(1)}`;
      })
      .filter(Boolean)
      .join(" ");

  const zeroY = yOf(0);
  const spotX = xOf(report.spot);
  const expiryPts = toPolyline(expiry);
  const prePts = toPolyline(pre);
  const altExpPts = altExpiry.length === spots.length ? toPolyline(altExpiry) : "";
  const altPrePts = altPre.length === spots.length ? toPolyline(altPre) : "";

  const yTicks = [maxY - yPad, 0, minY + yPad];
  const xTickIdxs = [0, Math.floor(spots.length * 0.25), Math.floor(spots.length * 0.5), Math.floor(spots.length * 0.75), spots.length - 1];

  return (
    <div className="ag-svg-wrap">
      <div className="row" style={{ justifyContent: "space-between", marginBottom: 6 }}>
        <div className="row mono" style={{ gap: 12, fontSize: 10.5 }}>
          <span className="row" style={{ gap: 5 }}>
            <span style={{ width: 14, height: 2, background: "var(--positive)", display: "inline-block" }} />
            <span>{PRESET_LABELS[report.primary_name] || report.primary_name} (Expiry)</span>
          </span>
          <span className="row" style={{ gap: 5 }}>
            <span style={{ width: 14, height: 0, borderTop: "1.5px dashed var(--ink)", display: "inline-block" }} />
            <span>Pre-Expiry (T₀)</span>
          </span>
          {report.alternative_name && (
            <span className="row" style={{ gap: 5 }}>
              <span style={{ width: 14, height: 2, background: "var(--warning)", display: "inline-block" }} />
              <span>Alt: {PRESET_LABELS[report.alternative_name] || report.alternative_name}</span>
            </span>
          )}
        </div>
        <span className="mono text-muted" style={{ fontSize: 10.5 }}>
          Spot {formatPrice(report.spot, symbol)} · Breakevens:{" "}
          {report.breakevens.length > 0
            ? report.breakevens.map((b) => formatPrice(b, symbol)).join(", ")
            : "None"}
        </span>
      </div>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        style={{ width: "100%", height: "auto", display: "block" }}
        role="img"
        aria-label={`Options payoff diagram for ${report.primary_name}`}
      >
        {/* Horizontal grid & zero P&L line */}
        {yTicks.map((val, i) => {
          const y = yOf(val);
          const isZero = Math.abs(val) < 1e-6;
          return (
            <g key={i}>
              <line
                x1={padL}
                y1={y}
                x2={W - padR}
                y2={y}
                stroke={isZero ? "var(--border-strong)" : "var(--line0)"}
                strokeWidth={isZero ? 1.2 : 1}
                strokeDasharray={isZero ? "4 3" : undefined}
              />
              <text
                x={padL - 8}
                y={y + 3.5}
                textAnchor="end"
                fill="var(--muted)"
                fontSize="10"
                className="mono"
              >
                {fmtSignedNum(val, 1)}
              </text>
            </g>
          );
        })}

        {/* Vertical Spot reference line */}
        {spotX >= padL && spotX <= W - padR && (
          <g>
            <line
              x1={spotX}
              y1={padT}
              x2={spotX}
              y2={H - padB}
              stroke="var(--muted-dim)"
              strokeWidth={1}
              strokeDasharray="3 3"
            />
            <text
              x={spotX}
              y={padT - 4}
              textAnchor="middle"
              fill="var(--ink-secondary)"
              fontSize="9.5"
              className="mono"
            >
              SPOT {formatPrice(report.spot, symbol)}
            </text>
          </g>
        )}

        {/* Alternative overlay curves */}
        {altPrePts && (
          <polyline
            points={altPrePts}
            fill="none"
            stroke="var(--warning)"
            strokeWidth={1.2}
            strokeDasharray="3 3"
            opacity={0.6}
          />
        )}
        {altExpPts && (
          <polyline
            points={altExpPts}
            fill="none"
            stroke="var(--warning)"
            strokeWidth={1.8}
            opacity={0.9}
          />
        )}

        {/* Primary Pre-Expiry & Expiry curves */}
        <polyline
          points={prePts}
          fill="none"
          stroke="var(--ink)"
          strokeWidth={1.5}
          strokeDasharray="4 3"
          opacity={0.78}
        />
        <polyline
          points={expiryPts}
          fill="none"
          stroke="var(--positive)"
          strokeWidth={2.2}
          strokeLinejoin="round"
        />

        {/* Breakeven markers */}
        {report.breakevens
          .filter((b) => Number.isFinite(b) && b >= minX && b <= maxX)
          .map((be, idx) => {
            const bx = xOf(be);
            return (
              <g key={idx}>
                <polygon
                  points={`${bx},${zeroY - 5} ${bx + 5},${zeroY} ${bx},${zeroY + 5} ${bx - 5},${zeroY}`}
                  fill="var(--invert-bg)"
                  stroke="var(--positive)"
                  strokeWidth={1.3}
                />
                <text
                  x={bx}
                  y={zeroY - 9}
                  textAnchor="middle"
                  fill="var(--ink)"
                  fontSize="9.5"
                  className="mono"
                >
                  BE {formatPrice(be, symbol)}
                </text>
              </g>
            );
          })}

        {/* X-axis labels */}
        {xTickIdxs.map((idx) => {
          const s = spots[idx];
          if (s === undefined) return null;
          return (
            <text
              key={idx}
              x={xOf(s)}
              y={H - 8}
              textAnchor="middle"
              fill="var(--muted)"
              fontSize="10"
              className="mono"
            >
              {formatPrice(s, symbol)}
            </text>
          );
        })}
      </svg>
    </div>
  );
};

/* ==================== MAIN WORKSPACE: RISK & OPTIONS ==================== */

export interface RiskOptionsWorkspaceProps {
  symbol: string;
  onToast?: (msg: string, tone?: "ok" | "warn" | "danger") => void;
}

export const RiskOptionsWorkspace: React.FC<RiskOptionsWorkspaceProps> = ({
  symbol,
  onToast,
}) => {
  const [subView, setSubView] = useState<"all" | "xray" | "attribution" | "options">("all");
  const [confidence, setConfidence] = useState<number>(0.95);
  const [corrView, setCorrView] = useState<"recent" | "baseline" | "delta">("recent");

  // Risk X-Ray state (SWR-hydrated for zero loading flash)
  const [riskData, setRiskData] = useState<RiskXrayApiResponse | null>(
    () => api.peek<RiskXrayApiResponse>(vibePaths.riskXray(symbol, 0.95)) ?? null,
  );
  const [riskLoading, setRiskLoading] = useState<boolean>(
    () => !api.peek<RiskXrayApiResponse>(vibePaths.riskXray(symbol, 0.95)),
  );
  const [riskError, setRiskError] = useState<string>("");
  const [weightsDraft, setWeightsDraft] = useState<Record<string, number>>(
    () => api.peek<RiskXrayApiResponse>(vibePaths.riskXray(symbol, 0.95))?.active_weights || {},
  );
  const [recalcBusy, setRecalcBusy] = useState(false);

  // Options Lab state (SWR-hydrated)
  const [selectedPreset, setSelectedPreset] = useState<string>("iron_condor");
  const [altPreset, setAltPreset] = useState<string>("");
  const [optionsData, setOptionsData] = useState<OptionsLabApiResponse | null>(
    () => api.peek<OptionsLabApiResponse>(vibePaths.optionsLab(symbol, "iron_condor", "")) ?? null,
  );
  const [optionsLoading, setOptionsLoading] = useState<boolean>(
    () => !api.peek<OptionsLabApiResponse>(vibePaths.optionsLab(symbol, "iron_condor", "")),
  );
  const [optionsError, setOptionsError] = useState<string>("");
  const [activeSpec, setActiveSpec] = useState<OptionsStrategySpec | null>(null);
  const [payoffReport, setPayoffReport] = useState<OptionsPayoffReport | null>(
    () =>
      api.peek<OptionsLabApiResponse>(vibePaths.optionsLab(symbol, "iron_condor", ""))?.payoff ??
      null,
  );
  const [heatMode, setHeatMode] = useState<"primary" | "relative">("primary");
  const [evalBusy, setEvalBusy] = useState(false);

  // IV Surface Diagnostics state
  const [ivDiag, setIvDiag] = useState<IvSurfaceDiagnostics | null>(
    () =>
      api.peek<OptionsLabApiResponse>(vibePaths.optionsLab(symbol, "iron_condor", ""))
        ?.iv_diagnostics ?? null,
  );
  const [ivInjected, setIvInjected] = useState(false);
  const [ivBusy, setIvBusy] = useState(false);

  const loadRisk = useCallback(
    async (conf = confidence) => {
      const cached = api.peek<RiskXrayApiResponse>(vibePaths.riskXray(symbol, conf));
      if (cached) {
        setRiskData(cached);
        setWeightsDraft(cached.active_weights || {});
        setRiskLoading(false);
      }
      setRiskError("");
      try {
        const res = await api.riskXray(symbol, conf);
        setRiskData(res);
        setWeightsDraft(res.active_weights || {});
      } catch (e: any) {
        setRiskError(e?.message || "Failed to load Portfolio Risk X-Ray");
      } finally {
        setRiskLoading(false);
      }
    },
    [symbol, confidence],
  );

  const loadOptions = useCallback(
    async (preset = selectedPreset, alt = altPreset) => {
      const cached = api.peek<OptionsLabApiResponse>(vibePaths.optionsLab(symbol, preset, alt));
      if (cached) {
        setOptionsData(cached);
        setPayoffReport(cached.payoff);
        setIvDiag(cached.iv_diagnostics);
        const match = cached.presets.find((p) => p.name === preset) || cached.presets[0] || null;
        if (match) setActiveSpec(match);
        setOptionsLoading(false);
      }
      setOptionsError("");
      try {
        const res = await api.optionsLab(symbol, preset, alt);
        setOptionsData(res);
        setPayoffReport(res.payoff);
        setIvDiag(res.iv_diagnostics);
        setIvInjected(false);
        const match = res.presets.find((p) => p.name === preset) || res.presets[0] || null;
        if (match) setActiveSpec(match);
      } catch (e: any) {
        setOptionsError(e?.message || "Failed to load Options Payoff Lab");
      } finally {
        setOptionsLoading(false);
      }
    },
    [symbol, selectedPreset, altPreset],
  );

  useEffect(() => {
    loadRisk(confidence);
  }, [loadRisk, confidence]);

  useEffect(() => {
    loadOptions(selectedPreset, altPreset);
  }, [loadOptions, selectedPreset, altPreset]);

  const submitCustomWeights = async (nextWeights: Record<string, number>, conf = confidence) => {
    setRecalcBusy(true);
    setRiskError("");
    try {
      const res = await api.runRiskXray({ weights: nextWeights, confidence: conf });
      setRiskData(res);
      setWeightsDraft(res.active_weights || nextWeights);
      onToast?.("Portfolio Risk X-Ray recalculated via Euler decomposition", "ok");
    } catch (e: any) {
      setRiskError(e?.message || "Weight recalculation failed");
      onToast?.(`Risk X-Ray failed: ${e?.message || "error"}`, "danger");
    } finally {
      setRecalcBusy(false);
    }
  };

  const applyWeightPreset = (preset: "balanced" | "gold_hedge" | "risk_parity") => {
    const syms = riskData?.symbols || Object.keys(weightsDraft);
    const next = buildWeightPreset(preset, syms);
    setWeightsDraft(next);
    submitCustomWeights(next, confidence);
  };

  const evaluateCustomPayoff = async (specOverride?: OptionsStrategySpec, altNameOverride?: string) => {
    const primary = specOverride || activeSpec;
    if (!primary) return;
    const altKey = altNameOverride !== undefined ? altNameOverride : altPreset;
    const altSpec = altKey
      ? optionsData?.presets.find((p) => p.name === altKey) || null
      : null;
    setEvalBusy(true);
    setOptionsError("");
    try {
      const res = await api.analyzeOptionsPayoff({
        primary,
        alternative: altSpec,
        spot_steps: 41,
        iv_shifts: [-0.1, -0.05, 0.0, 0.05, 0.1],
      });
      const nextPayoff: OptionsPayoffReport =
        "payoff" in res && res.payoff ? res.payoff : (res as OptionsPayoffReport);
      setPayoffReport(nextPayoff);
      if (!nextPayoff.relative_pnl_grid) {
        setHeatMode("primary");
      }
    } catch (e: any) {
      setOptionsError(e?.message || "Options payoff evaluation failed");
      onToast?.(`Options payoff error: ${e?.message || "error"}`, "danger");
    } finally {
      setEvalBusy(false);
    }
  };

  const updateLeg = (idx: number, patch: Partial<OptionLeg>) => {
    if (!activeSpec) return;
    const legs = activeSpec.legs.map((leg, i) => (i === idx ? { ...leg, ...patch } : leg));
    setActiveSpec({ ...activeSpec, legs });
  };

  const addLeg = () => {
    if (!activeSpec) return;
    const spot = activeSpec.spot || optionsData?.spot || 100;
    const nextLeg: OptionLeg = {
      kind: "CALL",
      strike: Number((spot * 1.04).toFixed(2)),
      expiry_years: 30 / 365,
      iv: 0.24,
      quantity: 1,
      entry_price: null,
    };
    setActiveSpec({ ...activeSpec, legs: [...activeSpec.legs, nextLeg] });
  };

  const removeLeg = (idx: number) => {
    if (!activeSpec || activeSpec.legs.length <= 1) return;
    setActiveSpec({ ...activeSpec, legs: activeSpec.legs.filter((_, i) => i !== idx) });
  };

  const runArbitrageInjectionTest = async (injectViolation: boolean) => {
    const baseObs: IvObservation[] = optionsData?.default_iv_observations || [];
    const spot = optionsData?.spot || activeSpec?.spot || 100;
    const r = activeSpec?.risk_free_rate ?? 0.045;
    const q = activeSpec?.dividend_yield ?? 0.0;
    if (baseObs.length === 0) return;

    // Clone observations; when injecting arbitrage, spike a middle-strike IV sharply to break butterfly convexity
    const obs: IvObservation[] = baseObs.map((o) => ({ ...o }));
    if (injectViolation) {
      const byExpiry = new Map<number, number[]>();
      obs.forEach((o, i) => {
        const arr = byExpiry.get(o.time_to_expiry) || [];
        arr.push(i);
        byExpiry.set(o.time_to_expiry, arr);
      });
      for (const idxs of byExpiry.values()) {
        if (idxs.length >= 3) {
          idxs.sort((a, b) => obs[a]!.strike - obs[b]!.strike);
          const midIdx = idxs[Math.floor(idxs.length / 2)]!;
          obs[midIdx] = {
            ...obs[midIdx]!,
            implied_volatility: Math.min(2.5, obs[midIdx]!.implied_volatility + 0.55),
          };
          break;
        }
      }
    }

    setIvBusy(true);
    try {
      const diag = await api.diagnoseIvSurface({
        spot,
        risk_free_rate: r,
        dividend_yield: q,
        observations: obs,
      });
      setIvDiag(diag);
      setIvInjected(injectViolation);
      onToast?.(
        injectViolation
          ? `Arbitrage injection caught: ${diag.violation_count} BSM convexity/spread violation(s)`
          : "Restored clean no-arbitrage IV surface",
        injectViolation && diag.violation_count > 0 ? "warn" : "ok",
      );
    } catch (e: any) {
      onToast?.(`IV diagnostic error: ${e?.message || "error"}`, "danger");
    } finally {
      setIvBusy(false);
    }
  };

  // Derived metrics for Risk X-Ray
  const xray = riskData?.xray;
  const varBt = riskData?.var_backtest;
  const corr = riskData?.correlations;
  const baselZone = varBt?.traffic_light?.zone || "GREEN";
  const baselTone = baselZone === "RED" ? "danger" : baselZone === "YELLOW" ? "warn" : "ok";

  const contribList: AssetRiskContribution[] = xray?.risk_contributions || [];
  const eulerSumPct = useMemo(
    () =>
      contribList.reduce(
        (acc, c) => acc + (c.contribution_pct !== null && Number.isFinite(c.contribution_pct) ? c.contribution_pct : 0),
        0,
      ),
    [contribList],
  );
  const maxAbsContribPct = useMemo(
    () =>
      Math.max(
        25,
        ...contribList.map((c) =>
          c.contribution_pct !== null && Number.isFinite(c.contribution_pct)
            ? Math.abs(c.contribution_pct)
            : 0,
        ),
      ),
    [contribList],
  );

  // Subsample Spot×IV heat grid columns to 9 evenly spaced spots including closest ATM spot
  const heatCols = useMemo(() => {
    if (!payoffReport || !payoffReport.spot_grid.length) return [];
    const n = payoffReport.spot_grid.length;
    if (n <= 9) return payoffReport.spot_grid.map((s, idx) => ({ idx, spot: s }));
    const idxs = new Set<number>();
    for (let k = 0; k < 9; k++) {
      idxs.add(Math.round((k * (n - 1)) / 8));
    }
    return Array.from(idxs)
      .sort((a, b) => a - b)
      .map((idx) => ({ idx, spot: payoffReport.spot_grid[idx]! }));
  }, [payoffReport]);

  const activeHeatGrid = useMemo(() => {
    if (!payoffReport) return [];
    if (heatMode === "relative" && payoffReport.relative_pnl_grid) {
      return payoffReport.relative_pnl_grid;
    }
    return payoffReport.pnl_grid || [];
  }, [payoffReport, heatMode]);

  const heatMaxAbs = useMemo(() => {
    let maxA = 0.01;
    for (const row of activeHeatGrid) {
      for (const col of heatCols) {
        const v = row[col.idx];
        if (v !== undefined && Number.isFinite(v)) {
          maxA = Math.max(maxA, Math.abs(v));
        }
      }
    }
    return maxA;
  }, [activeHeatGrid, heatCols]);

  const atmColIdx = useMemo(() => {
    if (!payoffReport || heatCols.length === 0) return -1;
    let best = heatCols[0]!.idx;
    let bestDiff = Math.abs(heatCols[0]!.spot - payoffReport.spot);
    for (const c of heatCols) {
      const diff = Math.abs(c.spot - payoffReport.spot);
      if (diff < bestDiff) {
        best = c.idx;
        bestDiff = diff;
      }
    }
    return best;
  }, [payoffReport, heatCols]);

  const corrRegimeTone =
    corr?.regime_label === "CRISIS_CONVERGENCE"
      ? "danger"
      : corr?.regime_label === "ELEVATED_CO_MOVEMENT"
        ? "warn"
        : "ok";

  const showXray = subView === "all" || subView === "xray";
  const showAttribution = subView === "all" || subView === "attribution";
  const showOptions = subView === "all" || subView === "options";

  const exportRiskJson = () => {
    if (!riskData) return;
    downloadSafeJson(`vesper_risk_xray_${symbol}_${Math.round(confidence * 100)}.json`, riskData);
    onToast?.("Exported Portfolio Risk X-Ray & VaR Backtest JSON", "ok");
  };

  const exportOptionsPayoffCsv = () => {
    if (!payoffReport) return;
    const headers = [
      "spot",
      "expiry_pnl",
      "pre_expiry_pnl",
      "alt_expiry_pnl",
      "primary_strategy",
      "alternative_strategy",
    ];
    const rows = (payoffReport.spot_grid || []).map((spotPx, idx) => [
      Number(spotPx.toFixed(4)),
      Number((payoffReport.expiry_payoff_curve?.[idx] ?? 0).toFixed(4)),
      Number((payoffReport.pre_expiry_payoff_curve?.[idx] ?? 0).toFixed(4)),
      payoffReport.alternative_expiry_payoff_curve
        ? Number((payoffReport.alternative_expiry_payoff_curve[idx] ?? 0).toFixed(4))
        : "",
      payoffReport.primary_name,
      payoffReport.alternative_name ?? "",
    ]);
    downloadSafeCsv(`vesper_options_payoff_${symbol}_${payoffReport.primary_name}.csv`, headers, rows);
    onToast?.("Exported formula-safe Options Payoff Curve CSV", "ok");
  };

  return (
    <div className="stack">
      <EditorialHeader
        title="Risk & Options"
        mutedSubtitle={`Euler X-Ray · Brinson Attribution · Rebalance · BSM Lab (${symbol})`}
        subtitle="Multi-asset Euler marginal risk decomposition, Brinson–Fachler & Carino performance attribution, deterministic value-only rebalance planning, Basel VaR backtesting, and European Black-Scholes-Merton multi-leg options & IV surface diagnostics."
        stats={[
          {
            label: "Basel Zone",
            value: varBt?.traffic_light ? baselZone : "—",
            tone: varBt?.traffic_light ? baselTone : "",
          },
          {
            label: "Corr Regime",
            value: corr ? humanizeEnum(corr.regime_label) : "—",
            tone: corr ? corrRegimeTone : "",
          },
          {
            label: "IV Surface",
            value: ivDiag ? (ivDiag.clean ? "NO-ARB CLEAN" : `${ivDiag.violation_count} VIOLATIONS`) : "—",
            tone: ivDiag ? (ivDiag.clean ? "ok" : "danger") : "",
          },
        ]}
        actions={
          <>
            <SegmentedControl
              size="sm"
              ariaLabel="Risk and Options Sub-View"
              value={subView}
              onChange={setSubView}
              options={[
                { value: "all", label: "All Views" },
                { value: "xray", label: "Risk X-Ray" },
                { value: "attribution", label: "Attribution & Rebalance" },
                { value: "options", label: "Options & IV" },
              ]}
            />
            <button
              className="btn small"
              disabled={!riskData}
              onClick={exportRiskJson}
              title="Download Portfolio Risk X-Ray & VaR Backtest JSON"
            >
              <Download size={12} /> Risk JSON
            </button>
            <button
              className="btn small"
              onClick={() => {
                loadRisk(confidence);
                loadOptions(selectedPreset, altPreset);
              }}
            >
              <RefreshCw size={12} /> Refresh
            </button>
          </>
        }
      />

      {/* ==================== SECTION 1: PORTFOLIO RISK X-RAY & CORRELATIONS ==================== */}
      {showXray && (
        <div className="stack" aria-label="Portfolio Risk X-Ray Section">
          {riskError && (
            <div className="panel mono text-neg" role="alert" style={{ borderColor: "var(--negative)", padding: 10 }}>
              Risk X-Ray Notice: {riskError}
            </div>
          )}

          {riskLoading && !riskData ? (
            <WorkspaceStatusState
              kind="loading"
              title="Computing Portfolio Risk X-Ray & Correlation Matrix"
              detail="Running Euler marginal volatility decomposition, Kupiec/Christoffersen VaR backtests, and cross-asset regimes..."
              onRetry={() => loadRisk(confidence)}
            />
          ) : riskData && xray ? (
            <>
              <div className="row" style={{ justifyContent: "space-between" }}>
                <div className="row">
                  <span className="tag mono">
                    {xray.provenance_note || riskData.provenance || "Historical weighted-basket volatility diagnosis"}
                  </span>
                  <span className="tag mono">
                    n={xray.sample_observations} aligned bars · Gross {fmtPct(xray.gross_exposure, 0)} · Net{" "}
                    {fmtPct(xray.net_exposure, 0)}
                  </span>
                </div>
                <SegmentedControl
                  size="sm"
                  ariaLabel="VaR Confidence Level"
                  value={String(confidence)}
                  onChange={(v) => {
                    const nextC = Number(v);
                    setConfidence(nextC);
                    if (Object.keys(weightsDraft).length > 0) {
                      submitCustomWeights(weightsDraft, nextC);
                    }
                  }}
                  options={[
                    { value: "0.95", label: "95% VaR" },
                    { value: "0.99", label: "99% VaR" },
                  ]}
                />
              </div>

              {/* 4 Bento KPI Tiles */}
              <div className="grid-4" style={{ marginBottom: 0 }}>
                <div className="panel">
                  <div className="kpi-label">Annualized Volatility</div>
                  <div className="kpi-value mono">{fmtPct(xray.annualized_volatility, 2)}</div>
                  <div className="kpi-meta mono">
                    Sharpe {fmtFinite(xray.sharpe_ratio, 2)} · Eff-N {fmtFinite(xray.effective_n, 2)} · Div Ratio{" "}
                    {fmtFinite(xray.diversification_ratio, 2)}×
                  </div>
                </div>
                <div className="panel">
                  <div className="kpi-label">
                    Historical VaR / CVaR ({Math.round(xray.confidence * 100)}%)
                  </div>
                  <div className="kpi-value mono text-neg">
                    {fmtPct(xray.historical_var, 2)} / {fmtPct(xray.historical_cvar, 2)}
                  </div>
                  <div className="kpi-meta mono">
                    Parametric Gaussian VaR: {fmtPct(xray.parametric_var, 2)} · Ann Ret{" "}
                    {fmtSignedPct(xray.annualized_return, 2, true)}
                  </div>
                </div>
                <div className="panel">
                  <div className="kpi-label">Ulcer & Pain Index</div>
                  <div className="kpi-value mono">
                    {fmtPct(xray.ulcer_index, 2)} / {fmtPct(xray.pain_index, 2)}
                  </div>
                  <div className="kpi-meta mono">
                    Max DD {fmtPct(xray.max_drawdown?.max_drawdown_pct, 2, false)} · Underwater{" "}
                    {xray.max_drawdown?.underwater_duration ?? 0}b (
                    {xray.max_drawdown?.recovered ? "Recovered" : "Ongoing"})
                  </div>
                </div>
                <div className="panel">
                  <div className="row" style={{ justifyContent: "space-between", alignItems: "center" }}>
                    <span className="kpi-label">Basel VaR Traffic Light</span>
                    <span
                      className={`tag mono ${baselZone === "RED" ? "err" : baselZone === "YELLOW" ? "warn" : "ok"}`}
                    >
                      {baselZone}
                    </span>
                  </div>
                  <div className="kpi-value mono" style={{ fontSize: 22 }}>
                    {varBt?.violations ?? 0} / {varBt?.observations ?? 0} breaches
                  </div>
                  <div className="kpi-meta mono">
                    Kupiec p={fmtFinite(varBt?.kupiec?.p_value, 3)} · Ind p=
                    {fmtFinite(varBt?.independence?.p_value, 3)} · CC p=
                    {fmtFinite(varBt?.conditional_coverage?.p_value, 3)}
                  </div>
                </div>
              </div>

              {/* Weight Controls + Signed Marginal Risk Contribution Diverging Chart */}
              <div className="grid-2" style={{ marginBottom: 0 }}>
                <div className="panel stack">
                  <div className="panel-header">
                    <h2 className="panel-title">Multi-Asset Portfolio Weights (Signed Long / Short)</h2>
                    <div className="row" style={{ gap: 5 }}>
                      <button
                        className="btn small"
                        disabled={recalcBusy}
                        onClick={() => applyWeightPreset("balanced")}
                      >
                        Balanced Desk
                      </button>
                      <button
                        className="btn small"
                        disabled={recalcBusy}
                        onClick={() => applyWeightPreset("gold_hedge")}
                      >
                        Gold Heavy + USDJPY Hedge
                      </button>
                      <button
                        className="btn small"
                        disabled={recalcBusy}
                        onClick={() => applyWeightPreset("risk_parity")}
                      >
                        Risk Parity
                      </button>
                    </div>
                  </div>
                  <div className="stack" style={{ gap: 8 }}>
                    {(riskData.symbols || Object.keys(weightsDraft)).map((sym) => {
                      const val = weightsDraft[sym] ?? 0;
                      return (
                        <div key={sym} className="row" style={{ justifyContent: "space-between", gap: 10 }}>
                          <span className="mono" style={{ width: 68, fontWeight: 560 }}>
                            {sym}
                          </span>
                          <input
                            aria-label={`${sym} portfolio weight`}
                            type="range"
                            className="ag-range"
                            style={{ flex: 1 }}
                            min={-1}
                            max={1}
                            step={0.05}
                            value={val}
                            onChange={(e) => {
                              const next = { ...weightsDraft, [sym]: Number(e.target.value) };
                              setWeightsDraft(next);
                            }}
                          />
                          <input
                            aria-label={`${sym} weight numeric`}
                            type="number"
                            step={0.05}
                            min={-2}
                            max={2}
                            className="input mono"
                            style={{ width: 70, padding: "3px 6px", textAlign: "right" }}
                            value={val}
                            onChange={(e) => {
                              const parsed = Number(e.target.value);
                              setWeightsDraft({
                                ...weightsDraft,
                                [sym]: Number.isFinite(parsed) ? parsed : 0,
                              });
                            }}
                          />
                          <span
                            className={`mono ${val < 0 ? "text-neg" : val > 0 ? "text-pos" : "text-muted"}`}
                            style={{ width: 52, textAlign: "right", fontSize: 11 }}
                          >
                            {fmtSignedPct(val, 0, true)}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                  <div className="row" style={{ justifyContent: "space-between", marginTop: 4 }}>
                    <span className="mono text-muted" style={{ fontSize: 11 }}>
                      Zero-weight symbols are excluded prior to return alignment (Vibe-Trading invariant).
                    </span>
                    <button
                      className="btn small primary"
                      disabled={recalcBusy}
                      onClick={() => submitCustomWeights(weightsDraft, confidence)}
                    >
                      {recalcBusy ? "Computing..." : "Recalculate X-Ray"}
                    </button>
                  </div>
                </div>

                <div className="panel stack">
                  <div className="panel-header">
                    <h2 className="panel-title">Signed Marginal Risk Contributions (Euler Decomposition)</h2>
                    <span
                      className={`tag mono ${xray.contribution_status === "OK" ? "ok" : "warn"}`}
                    >
                      {xray.contribution_status === "OK"
                        ? `Euler Sum ${fmtFinite(eulerSumPct, 1)}%`
                        : xray.contribution_status}
                    </span>
                  </div>
                  <div className="stack" style={{ gap: 2 }}>
                    {contribList.map((c) => {
                      const pct = c.contribution_pct ?? 0;
                      const isHedge = c.is_hedge || pct < 0;
                      const halfSpan = Math.min(50, (Math.abs(pct) / maxAbsContribPct) * 50);
                      return (
                        <div key={c.symbol} className="ag-diverging-row">
                          <div style={{ minWidth: 115, flex: "0 0 135px" }}>
                            <div className="row" style={{ gap: 5 }}>
                              <span className="ag-list-title mono">{c.symbol}</span>
                              {isHedge && (
                                <span className="tag ok mono" style={{ padding: "0px 6px", fontSize: 9.5 }}>
                                  HEDGE
                                </span>
                              )}
                            </div>
                            <div className="ag-list-sub mono">
                              w {fmtSignedPct(c.weight, 0, true)} · vol {fmtPct(c.asset_annualized_volatility, 1)}
                            </div>
                          </div>
                          <div className="ag-diverging-track" aria-hidden="true">
                            <div className="ag-diverging-zero" />
                            <div
                              className={`ag-diverging-fill ${isHedge ? "pos" : "neg"}`}
                              style={
                                isHedge
                                  ? {
                                      left: `${(50 - halfSpan).toFixed(2)}%`,
                                      width: `${halfSpan.toFixed(2)}%`,
                                    }
                                  : {
                                      left: "50%",
                                      width: `${halfSpan.toFixed(2)}%`,
                                    }
                              }
                            />
                          </div>
                          <div
                            className={`mono tnum ${isHedge ? "text-pos" : "text-neg"}`}
                            style={{ minWidth: 68, textAlign: "right", fontSize: 11.5, fontWeight: 540 }}
                          >
                            {fmtSignedPct(c.contribution_pct, 1, false)}
                          </div>
                        </div>
                      );
                    })}
                    {contribList.length === 0 && (
                      <div className="text-muted mono" style={{ fontSize: 11.5, padding: 12 }}>
                        No active nonzero weights to decompose.
                      </div>
                    )}
                  </div>
                  <div className="row mono text-muted" style={{ justifyContent: "space-between", fontSize: 10.5 }}>
                    <span>← Negative share = Volatility Hedge (Emerald)</span>
                    <span>Positive share = Risk Contributor (Coral) →</span>
                  </div>
                </div>
              </div>

              {/* 8×8 Cross-Asset Correlation Regime Heatmap */}
              {corr && (
                <div className="panel stack">
                  <div className="panel-header">
                    <div className="row">
                      <h2 className="panel-title">
                        Cross-Asset Correlation Regime Matrix ({corr.symbols.length}×{corr.symbols.length})
                      </h2>
                      <span
                        className={`tag mono ${
                          corrRegimeTone === "danger" ? "err" : corrRegimeTone === "warn" ? "warn" : "ok"
                        }`}
                      >
                        {humanizeEnum(corr.regime_label)} · Stress {fmtFinite(corr.recent_stress_index, 2)} (Δ{" "}
                        {fmtSignedNum(corr.stress_delta, 2)})
                      </span>
                    </div>
                    <SegmentedControl
                      size="sm"
                      ariaLabel="Correlation Matrix Mode"
                      value={corrView}
                      onChange={setCorrView}
                      options={[
                        { value: "recent", label: `Recent (${corr.recent_window}b)` },
                        { value: "baseline", label: "Baseline" },
                        { value: "delta", label: "Shift Delta" },
                      ]}
                    />
                  </div>

                  <div className="table-wrap">
                    <table className="ag-matrix-table">
                      <thead>
                        <tr>
                          <th className="ag-matrix-rowhead">Asset</th>
                          {corr.symbols.map((sym) => (
                            <th key={sym} className="mono" title={sym}>
                              {sym}
                            </th>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {corr.symbols.map((rowSym, rIdx) => (
                          <tr key={rowSym}>
                            <th className="ag-matrix-rowhead mono">{rowSym}</th>
                            {corr.symbols.map((colSym, cIdx) => {
                              const isDiag = rIdx === cIdx;
                              const baseVal = corr.baseline_matrix?.[rIdx]?.[cIdx] ?? null;
                              const recVal = corr.recent_matrix?.[rIdx]?.[cIdx] ?? null;
                              const val =
                                corrView === "baseline"
                                  ? baseVal
                                  : corrView === "recent"
                                    ? recVal
                                    : baseVal !== null && recVal !== null
                                      ? recVal - baseVal
                                      : null;
                              if (isDiag) {
                                return (
                                  <td key={colSym} className="ag-matrix-cell diag mono">
                                    {corrView === "delta" ? "0.00" : "1.00"}
                                  </td>
                                );
                              }
                              return (
                                <td
                                  key={colSym}
                                  className="ag-matrix-cell mono"
                                  style={corrCellStyle(val, corrView)}
                                  title={`${rowSym} vs ${colSym} · Recent ${fmtFinite(recVal, 2)} · Base ${fmtFinite(baseVal, 2)}`}
                                >
                                  {corrView === "delta" ? fmtSignedNum(val, 2) : fmtFinite(val, 2)}
                                </td>
                              );
                            })}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>

                  <div className="grid-3" style={{ marginBottom: 0 }}>
                    <CorrelationPairCard
                      title="Top Positive Co-Movement Pairs"
                      pairs={corr.top_positive_pairs || []}
                      tone="danger"
                    />
                    <CorrelationPairCard
                      title="Natural Hedges (Negative Corr)"
                      pairs={corr.top_negative_pairs || []}
                      tone="ok"
                    />
                    <CorrelationPairCard
                      title="Biggest Regime Shifts (Δ Recent−Base)"
                      pairs={corr.biggest_regime_shifts || []}
                      tone="warn"
                      showDelta
                    />
                  </div>
                </div>
              )}
            </>
          ) : null}
        </div>
      )}

      {/* ==================== SECTION 1B: BRINSON ATTRIBUTION & VALUE-ONLY REBALANCE ==================== */}
      {showAttribution && (
        <div className="stack" aria-label="Brinson Attribution and Rebalance Section">
          <AttributionRebalancePanel
            symbol={symbol}
            symbols={riskData?.symbols || []}
            activeWeights={riskData?.active_weights || {}}
            onToast={onToast}
          />
        </div>
      )}

      {/* ==================== SECTION 2: OPTIONS PAYOFF & IV SURFACE LAB ==================== */}
      {showOptions && (
        <div className="stack" aria-label="Options Payoff and IV Surface Section">
          {optionsError && (
            <div className="panel mono text-neg" role="alert" style={{ borderColor: "var(--negative)", padding: 10 }}>
              Options Lab Notice: {optionsError}
            </div>
          )}

          {optionsLoading && !optionsData ? (
            <WorkspaceStatusState
              kind="loading"
              title="Initializing Black-Scholes-Merton Options Lab"
              detail={`Generating multi-leg payoff curves, Spot×IV heat grid, and European call no-arbitrage IV diagnostics for ${symbol}...`}
              onRetry={() => loadOptions(selectedPreset, altPreset)}
            />
          ) : optionsData && payoffReport ? (
            <>
              {/* Strategy Presets + Overlay Compare + Leg Editor */}
              <div className="panel stack">
                <div className="panel-header">
                  <div className="row">
                    <h2 className="panel-title">
                      Options Payoff & Multi-Leg Strategy Builder — {optionsData.symbol} (Spot{" "}
                      {formatPrice(optionsData.spot, optionsData.symbol)})
                    </h2>
                    <span className="tag mono">EUROPEAN BSM · ZERO-LOOKAHEAD</span>
                  </div>
                  <div className="row" style={{ gap: 6 }}>
                    <button
                      className="btn small"
                      onClick={exportOptionsPayoffCsv}
                      title="Download formula-injection-safe Options Payoff Curve CSV"
                    >
                      <Download size={12} /> Payoff CSV
                    </button>
                    <label className="mono text-muted" style={{ fontSize: 11 }} htmlFor="alt-strategy-select">
                      Compare Overlay:
                    </label>
                    <select
                      id="alt-strategy-select"
                      aria-label="Compare Alternative Options Strategy"
                      className="select mono"
                      value={altPreset}
                      onChange={(e) => {
                        const nextAlt = e.target.value;
                        setAltPreset(nextAlt);
                        if (activeSpec) {
                          evaluateCustomPayoff(activeSpec, nextAlt);
                        }
                      }}
                    >
                      <option value="">None (Primary Only)</option>
                      {PRESET_ORDER.map((id) => (
                        <option key={id} value={id}>
                          vs {PRESET_LABELS[id] || id}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                {/* 5 Built-in Preset Buttons */}
                <div className="row" style={{ gap: 6 }}>
                  {PRESET_ORDER.map((id) => {
                    const active = selectedPreset === id;
                    return (
                      <button
                        key={id}
                        className={`btn small ${active ? "primary" : ""}`}
                        onClick={() => {
                          setSelectedPreset(id);
                          const match = optionsData.presets.find((p) => p.name === id);
                          if (match) {
                            setActiveSpec(match);
                            evaluateCustomPayoff(match, altPreset);
                          }
                        }}
                      >
                        {PRESET_LABELS[id] || id}
                      </button>
                    );
                  })}
                </div>

                {/* Live Net Greeks Bento Strip */}
                <div className="ag-grid-6">
                  <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                    <div className="kpi-label">Net Delta</div>
                    <div className="kpi-value mono" style={{ fontSize: 18 }}>
                      {fmtSignedNum(payoffReport.net_greeks.delta, 3)}
                    </div>
                    {payoffReport.alternative_net_greeks && (
                      <div className="kpi-meta mono">
                        Alt {fmtSignedNum(payoffReport.alternative_net_greeks.delta, 3)}
                      </div>
                    )}
                  </div>
                  <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                    <div className="kpi-label">Net Gamma</div>
                    <div className="kpi-value mono" style={{ fontSize: 18 }}>
                      {fmtFinite(payoffReport.net_greeks.gamma, 4)}
                    </div>
                    {payoffReport.alternative_net_greeks && (
                      <div className="kpi-meta mono">
                        Alt {fmtFinite(payoffReport.alternative_net_greeks.gamma, 4)}
                      </div>
                    )}
                  </div>
                  <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                    <div className="kpi-label">Vega (/1% IV)</div>
                    <div className="kpi-value mono" style={{ fontSize: 18 }}>
                      {fmtSignedNum(payoffReport.net_greeks.vega, 2)}
                    </div>
                    {payoffReport.alternative_net_greeks && (
                      <div className="kpi-meta mono">
                        Alt {fmtSignedNum(payoffReport.alternative_net_greeks.vega, 2)}
                      </div>
                    )}
                  </div>
                  <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                    <div className="kpi-label">Theta (/day)</div>
                    <div
                      className={`kpi-value mono ${
                        payoffReport.net_greeks.theta >= 0 ? "text-pos" : "text-neg"
                      }`}
                      style={{ fontSize: 18 }}
                    >
                      {fmtSignedNum(payoffReport.net_greeks.theta, 2)}
                    </div>
                    {payoffReport.alternative_net_greeks && (
                      <div className="kpi-meta mono">
                        Alt {fmtSignedNum(payoffReport.alternative_net_greeks.theta, 2)}
                      </div>
                    )}
                  </div>
                  <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                    <div className="kpi-label">Rho (/1% r)</div>
                    <div className="kpi-value mono" style={{ fontSize: 18 }}>
                      {fmtSignedNum(payoffReport.net_greeks.rho, 2)}
                    </div>
                    <div className="kpi-meta mono">
                      Entry {formatUsdSigned(payoffReport.entry_cost)}
                    </div>
                  </div>
                  <div className="panel" style={{ padding: 10, background: "var(--surface-subtle)" }}>
                    <div className="kpi-label">Max Profit / Loss</div>
                    <div className="kpi-value mono" style={{ fontSize: 15 }}>
                      <span className="text-pos">
                        {payoffReport.profit_unbounded ? "∞" : fmtSignedNum(payoffReport.max_profit, 2)}
                      </span>
                      {" / "}
                      <span className="text-neg">
                        {payoffReport.loss_unbounded ? "-∞" : fmtSignedNum(payoffReport.max_loss, 2)}
                      </span>
                    </div>
                    <div className="kpi-meta mono">
                      {payoffReport.breakevens.length} breakeven(s)
                    </div>
                  </div>
                </div>

                {/* SVG Payoff Diagram */}
                <OptionsPayoffSvg report={payoffReport} symbol={optionsData.symbol} />

                {/* Editable Legs Table */}
                {activeSpec && (
                  <div className="stack" style={{ gap: 8 }}>
                    <div className="row" style={{ justifyContent: "space-between" }}>
                      <span className="kpi-label">
                        Active Strategy Legs ({activeSpec.legs.length}) — Edit & Re-evaluate Live via BSM
                      </span>
                      <div className="row" style={{ gap: 6 }}>
                        <button className="btn small" onClick={addLeg}>
                          <Plus size={12} /> Add Leg
                        </button>
                        <button
                          className="btn small primary"
                          disabled={evalBusy}
                          onClick={() => evaluateCustomPayoff()}
                        >
                          {evalBusy ? "Pricing..." : "Evaluate Payoff"}
                        </button>
                      </div>
                    </div>
                    <div className="table-wrap">
                      <table className="compact-table">
                        <thead>
                          <tr>
                            <th>Leg Type</th>
                            <th>Strike</th>
                            <th>Expiry (Days)</th>
                            <th>IV (%)</th>
                            <th>Qty (+Long / -Short)</th>
                            <th>Action</th>
                          </tr>
                        </thead>
                        <tbody>
                          {activeSpec.legs.map((leg, idx) => (
                            <tr key={idx}>
                              <td>
                                <select
                                  aria-label={`Leg ${idx + 1} type`}
                                  className="select mono"
                                  value={leg.kind}
                                  onChange={(e) =>
                                    updateLeg(idx, { kind: e.target.value as OptionKind })
                                  }
                                >
                                  <option value="CALL">CALL</option>
                                  <option value="PUT">PUT</option>
                                  <option value="UNDERLYING">UNDERLYING</option>
                                </select>
                              </td>
                              <td>
                                <input
                                  aria-label={`Leg ${idx + 1} strike`}
                                  type="number"
                                  step="0.5"
                                  className="input mono"
                                  style={{ width: 98 }}
                                  value={leg.strike}
                                  onChange={(e) =>
                                    updateLeg(idx, { strike: Math.max(0.01, Number(e.target.value) || 0.01) })
                                  }
                                />
                              </td>
                              <td>
                                <input
                                  aria-label={`Leg ${idx + 1} expiry days`}
                                  type="number"
                                  step="1"
                                  min={1}
                                  max={730}
                                  className="input mono"
                                  style={{ width: 78 }}
                                  value={Math.max(1, Math.round(leg.expiry_years * 365))}
                                  onChange={(e) =>
                                    updateLeg(idx, {
                                      expiry_years: Math.max(1, Number(e.target.value) || 30) / 365,
                                    })
                                  }
                                />
                              </td>
                              <td>
                                <input
                                  aria-label={`Leg ${idx + 1} implied volatility pct`}
                                  type="number"
                                  step="1"
                                  min={1}
                                  max={300}
                                  className="input mono"
                                  style={{ width: 74 }}
                                  disabled={leg.kind === "UNDERLYING"}
                                  value={Number((leg.iv * 100).toFixed(1))}
                                  onChange={(e) =>
                                    updateLeg(idx, {
                                      iv: Math.max(0.01, (Number(e.target.value) || 20) / 100),
                                    })
                                  }
                                />
                              </td>
                              <td>
                                <input
                                  aria-label={`Leg ${idx + 1} quantity`}
                                  type="number"
                                  step="1"
                                  className="input mono"
                                  style={{ width: 74 }}
                                  value={leg.quantity}
                                  onChange={(e) =>
                                    updateLeg(idx, { quantity: Number(e.target.value) || 0 })
                                  }
                                />
                              </td>
                              <td>
                                <button
                                  className="btn small"
                                  disabled={activeSpec.legs.length <= 1}
                                  onClick={() => removeLeg(idx)}
                                  title="Remove leg"
                                >
                                  <Trash2 size={11} />
                                </button>
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>
                )}
              </div>

              {/* Spot × IV Scenario Heat Grid + IV Surface No-Arbitrage Diagnostics */}
              <div className="stack" style={{ marginBottom: 0 }}>
                <div className="panel stack">
                  <div className="panel-header">
                    <h2 className="panel-title">Spot × IV Scenario P&L Heat Grid</h2>
                    <SegmentedControl
                      size="sm"
                      ariaLabel="Heat Grid Mode"
                      value={heatMode}
                      onChange={setHeatMode}
                      options={[
                        { value: "primary", label: "Primary P&L" },
                        {
                          value: "relative",
                          label: "Relative vs Alt",
                          disabled: !payoffReport.relative_pnl_grid,
                        },
                      ]}
                    />
                  </div>
                  <div className="table-wrap">
                    <table className="ag-heat-table">
                      <thead>
                        <tr>
                          <th style={{ textAlign: "left" }}>IV Δ \ Spot</th>
                          {heatCols.map((c) => (
                            <th key={c.idx} className="mono">
                              {formatPrice(c.spot, optionsData.symbol)}
                              {c.idx === atmColIdx ? " ·" : ""}
                            </th>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {(payoffReport.iv_shifts || []).map((shift, rIdx) => {
                          const row = activeHeatGrid[rIdx] || [];
                          return (
                            <tr key={shift}>
                              <th className="mono" style={{ textAlign: "left", color: "var(--ink-secondary)" }}>
                                {fmtSignedPct(shift, 0, true)}
                              </th>
                              {heatCols.map((c) => {
                                const val = row[c.idx] ?? 0;
                                return (
                                  <td
                                    key={c.idx}
                                    className={`ag-heat-cell mono ${c.idx === atmColIdx ? "spot-atm" : ""}`}
                                    style={heatCellStyle(val, heatMaxAbs)}
                                    title={`Spot ${formatPrice(c.spot, optionsData.symbol)}, IV shift ${fmtSignedPct(shift, 0, true)}: ${fmtSignedNum(val, 2)}`}
                                  >
                                    {fmtSignedNum(val, 1)}
                                  </td>
                                );
                              })}
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                  {(payoffReport.limitations || []).length > 0 && (
                    <div className="mono text-muted" style={{ fontSize: 10.5 }}>
                      {payoffReport.limitations[0]}
                    </div>
                  )}
                </div>

                {/* European Call No-Arbitrage IV Surface Diagnostics */}
                <div className="panel stack">
                  <div className="panel-header">
                    <div className="row">
                      <h2 className="panel-title">European Call No-Arbitrage IV Surface</h2>
                      {ivDiag && (
                        <span className={`tag mono ${ivDiag.clean ? "ok" : "err"}`}>
                          {ivDiag.clean ? "NO-ARB CLEAN" : `${ivDiag.violation_count} VIOLATION(S)`}
                        </span>
                      )}
                    </div>
                    <div className="row" style={{ gap: 6 }}>
                      <button
                        className="btn small danger"
                        disabled={ivBusy}
                        onClick={() => runArbitrageInjectionTest(true)}
                      >
                        <Zap size={12} /> {ivBusy ? "Checking..." : "Test Arbitrage Injection"}
                      </button>
                      {ivInjected && (
                        <button
                          className="btn small"
                          disabled={ivBusy}
                          onClick={() => runArbitrageInjectionTest(false)}
                        >
                          Restore Clean
                        </button>
                      )}
                    </div>
                  </div>

                  {ivDiag && (
                    <>
                      <div className="grid-3" style={{ marginBottom: 0 }}>
                        <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                          <div className="kpi-label">Vertical Spreads Checked</div>
                          <div className="kpi-value mono" style={{ fontSize: 18 }}>
                            {ivDiag.vertical_spreads}
                          </div>
                        </div>
                        <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                          <div className="kpi-label">Butterfly Convexity Checks</div>
                          <div className="kpi-value mono" style={{ fontSize: 18 }}>
                            {ivDiag.butterflies}
                          </div>
                        </div>
                        <div className="panel" style={{ padding: 9, background: "var(--surface-subtle)" }}>
                          <div className="kpi-label">Violations Caught</div>
                          <div
                            className={`kpi-value mono ${ivDiag.violation_count > 0 ? "text-neg" : "text-pos"}`}
                            style={{ fontSize: 18 }}
                          >
                            {ivDiag.violation_count}
                          </div>
                        </div>
                      </div>

                      <div className="table-wrap">
                        <table className="compact-table">
                          <thead>
                            <tr>
                              <th>Expiry (Days)</th>
                              <th>Strikes</th>
                              <th>Status</th>
                              <th>Verticals</th>
                              <th>Butterflies</th>
                            </tr>
                          </thead>
                          <tbody>
                            {(ivDiag.slices || []).map((sl, i) => (
                              <tr key={i}>
                                <td className="mono">{Math.round(sl.time_to_expiry * 365)}d</td>
                                <td className="mono">{sl.observations}</td>
                                <td>
                                  <span className={`tag mono ${sl.status === "checked" ? "ok" : "warn"}`}>
                                    {sl.status.toUpperCase()}
                                  </span>
                                </td>
                                <td className="mono">{sl.vertical_spreads}</td>
                                <td className="mono">{sl.butterflies}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>

                      {(ivDiag.findings || []).length > 0 && (
                        <div
                          className="panel stack"
                          style={{
                            padding: 10,
                            borderColor: "var(--negative)",
                            background: "var(--negative-tint)",
                            gap: 6,
                          }}
                        >
                          <div className="row mono text-neg" style={{ fontSize: 11.5, fontWeight: 600 }}>
                            <ShieldAlert size={13} />
                            <span>Caught No-Arbitrage Violation(s) ({ivDiag.findings.length})</span>
                          </div>
                          {ivDiag.findings.slice(0, 5).map((f, idx) => (
                            <div key={idx} className="mono" style={{ fontSize: 11 }}>
                              <strong>{humanizeEnum(f.kind)}</strong> ({Math.round(f.time_to_expiry * 365)}d) ·
                              Strikes [{f.strikes.map((k) => formatPrice(k, optionsData.symbol)).join(", ")}] ·
                              val <strong>{fmtFinite(f.value, 4)}</strong> (bounds [{fmtFinite(f.lower_bound, 2)},{" "}
                              {f.upper_bound !== null ? fmtFinite(f.upper_bound, 4) : "∞"}])
                            </div>
                          ))}
                        </div>
                      )}

                      <div className="mono text-muted" style={{ fontSize: 10.5 }}>
                        {ivDiag.model_price_note}
                      </div>
                    </>
                  )}
                </div>
              </div>
            </>
          ) : null}
        </div>
      )}
    </div>
  );
};

const CorrelationPairCard: React.FC<{
  title: string;
  pairs: CorrelationPair[];
  tone: "ok" | "warn" | "danger";
  showDelta?: boolean;
}> = ({ title, pairs, tone, showDelta = false }) => (
  <div className="panel stack" style={{ padding: 12, background: "var(--surface-subtle)", gap: 6 }}>
    <div className="kpi-label">{title}</div>
    {pairs.length === 0 ? (
      <div className="mono text-muted" style={{ fontSize: 11 }}>
        No pairs in this bucket.
      </div>
    ) : (
      pairs.slice(0, 4).map((p, idx) => {
        const metric = showDelta ? p.delta : p.recent_corr ?? p.baseline_corr;
        return (
          <div key={idx} className="row mono" style={{ justifyContent: "space-between", fontSize: 11.5 }}>
            <span>
              <strong>{p.symbol_a}</strong> / {p.symbol_b}
            </span>
            <span
              className={
                tone === "ok" ? "text-pos" : tone === "danger" ? "text-neg" : "text-warn"
              }
            >
              {showDelta ? fmtSignedNum(metric, 2) : fmtFinite(metric, 2)}
            </span>
          </div>
        );
      })
    )}
  </div>
);
