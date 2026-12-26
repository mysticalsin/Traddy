import { fmtSigned } from "./format.ts";
import { type ChartProps, Frame, frame, useActive } from "./Frame.tsx";
import { extent, linear, pad, ticks } from "./math.ts";

export interface IntervalRow {
  label: string;
  estimate: number;
  low: number;
  high: number;
  /** Sample size, always shown beside the row. */
  n: number;
}

export interface IntervalPlotProps extends ChartProps {
  rows: IntervalRow[];
  /** Such as "95% interval". Default that. */
  intervalLabel?: string;
  /** Such as "R per trade". */
  unit?: string;
  format?: (v: number) => string;
}

/** An estimate and its confidence interval per row, against a zero line. A hollow dot means the interval includes zero. */
export function IntervalPlot(p: IntervalPlotProps) {
  const { label, rows, intervalLabel = "95% interval", unit = "" } = p;
  const fmt = p.format ?? ((v: number) => fmtSigned(v));
  const height = rows.length * 30 + 46;
  const { active, keys, point, spoken } = useActive(rows.length);
  const [lo, hi] = pad(extent([0, ...rows.flatMap((r) => [r.low, r.high])]), 0.04);
  const verdict = (r: IntervalRow) => (r.low > 0 ? "above zero" : r.high < 0 ? "below zero" : "includes zero");
  const geo = (w: number) => {
    const left = Math.min(w * 0.34, 14 + Math.max(...rows.map((r) => r.label.length)) * 6);
    return { left, X: linear(lo, hi, left + 6, w - 112) };
  };
  return (
    <Frame
      {...p}
      height={height}
      empty={rows.length === 0 && "No estimates yet."}
      spoken={spoken && active != null ? `${rows[active]!.label}: ${fmt(rows[active]!.estimate)}, ${intervalLabel} ${fmt(rows[active]!.low)} to ${fmt(rows[active]!.high)}, n ${rows[active]!.n}, ${verdict(rows[active]!)}` : ""}
      legend={<><span>{`Dot: estimate${unit && `, ${unit}`}. Line: ${intervalLabel}.`}</span><span>Hollow: includes zero</span></>}
      table={() => ({ columns: ["Name", "Estimate", "Low", "High", "Sample size", "Reading"], rows: rows.map((r) => [r.label, fmt(r.estimate), fmt(r.low), fmt(r.high), r.n, verdict(r)]) })}
      tip={active == null ? null : (w) => ({ x: geo(w).X(rows[active]!.high), y: active * 30 + 34, title: rows[active]!.label, rows: [{ value: fmt(rows[active]!.estimate), name: unit, danger: rows[active]!.estimate < 0 }, { value: `${fmt(rows[active]!.low)} to ${fmt(rows[active]!.high)}`, name: intervalLabel }, { value: `n = ${rows[active]!.n}`, name: verdict(rows[active]!) }] })}
    >
      {(w) => {
        const { left, X } = geo(w);
        const bottom = height - 24;
        return (
          <svg width={w} height={height} role="application" aria-label={`${label}. Arrow keys move between rows.`} {...keys}>
            <text x={w - 46} y={11} textAnchor="end">Estimate</text>
            <text x={w} y={11} textAnchor="end">n</text>
            {ticks(lo, hi, Math.max(3, Math.floor((w - left - 112) / 70))).map((v) => (
              <g key={v}>
                {v !== 0 && <line className={frame.grid} x1={X(v)} x2={X(v)} y1={18} y2={bottom} />}
                <text x={X(v)} y={height - 7} textAnchor="middle">{v === 0 ? "0" : fmt(v)}</text>
              </g>
            ))}
            <line x1={X(0)} x2={X(0)} y1={14} y2={bottom} stroke="var(--ink-2)" strokeWidth="1.5" />
            {rows.map((r, i) => {
              const y = 20 + i * 30 + 15;
              const color = r.high < 0 ? "var(--danger)" : "var(--ink)";
              const open = r.low <= 0 && r.high >= 0;
              return (
                <g key={i} onPointerEnter={() => point(i)} onPointerLeave={() => point(null)}>
                  <rect x={0} y={y - 15} width={w} height={30} fill="var(--ink)" opacity={active === i ? 0.05 : 0} />
                  <text className={frame.strong} x={0} y={y} dy="0.35em" style={{ fontWeight: 500 }}>{r.label}</text>
                  <path d={`M${X(r.low)} ${y - 5}v10M${X(r.low)} ${y}H${X(r.high)}M${X(r.high)} ${y - 5}v10`} stroke={color} strokeWidth="1.5" fill="none" />
                  <circle cx={X(r.estimate)} cy={y} r="4.5" fill={open ? "var(--surface)" : color} stroke={color} strokeWidth="1.5" />
                  <text className={r.estimate < 0 ? frame.danger : frame.strong} x={w - 46} y={y} dy="0.35em" textAnchor="end">{fmt(r.estimate)}</text>
                  <text x={w} y={y} dy="0.35em" textAnchor="end">{r.n.toLocaleString("en-US")}</text>
                </g>
              );
            })}
          </svg>
        );
      }}
    </Frame>
  );
}
