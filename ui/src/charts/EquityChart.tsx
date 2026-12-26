import { fmtCompact, fmtDate, fmtNum } from "./format.ts";
import { type ChartProps, Frame, frame, useActive } from "./Frame.tsx";
import { clamp, extent, lastAtOrBefore, linear, linePath, pad, ticks } from "./math.ts";
import { timeTicks } from "./timeTicks.ts";

export interface EquityBand {
  /** Such as "Monte Carlo, 5 to 95 percent". */
  label: string;
  lower: number[];
  upper: number[];
}

export interface EquityChartProps extends ChartProps {
  /** Epoch ms, ascending. */
  t: number[];
  equity: number[];
  /** Optional range per point, drawn behind the line. Same length as `t`. */
  band?: EquityBand;
  timezone?: string;
  /** Formats money in labels, tooltip and table. */
  format?: (v: number) => string;
  /** A dashed line such as a funded account's loss limit. */
  floor?: { value: number; label: string };
}

/** Percent below the highest equity so far, zero or negative. */
export function drawdown(equity: number[]): number[] {
  let peak = -Infinity;
  return equity.map((v) => {
    peak = Math.max(peak, v);
    return peak > 0 ? ((v - peak) / peak) * 100 : 0;
  });
}

/** Equity above, drawdown below, on one time axis. */
export function EquityChart(p: EquityChartProps) {
  const { label, t, equity, band, floor, timezone = "UTC", height = 320 } = p;
  const fmt = p.format ?? ((v: number) => fmtNum(v, 0));
  const { active, keys, point, spoken } = useActive(t.length);
  const dd = drawdown(equity);
  const worst = dd.reduce((m, v, i) => (v < dd[m]! ? i : m), 0);
  const [lo, hi] = pad(extent([...equity, ...(band?.lower ?? []), ...(band?.upper ?? []), floor?.value]));
  const ddLo = Math.min(-1, dd[worst] ?? 0) * 1.15;
  const split = Math.round((height - 22) * 0.7);
  const geo = (w: number) => {
    const yt = ticks(lo, hi, 4);
    const left = 10 + Math.max(...yt.map((v) => fmtCompact(v).length), 5) * 6.2;
    const X = linear(t[0]!, t[t.length - 1]!, left, w - 12);
    return { yt, left, X, xs: t.map(X), Y: linear(lo, hi, split - 8, 8), D: linear(ddLo, 0, height - 24, split + 10) };
  };
  const pct = (v: number) => `${fmtNum(v, 1)}%`;
  return (
    <Frame
      {...p}
      height={height}
      empty={t.length < 2 && "Equity appears here after the first two closed trades."}
      spoken={spoken && active != null ? `${fmtDate(t[active]!, timezone)}: equity ${fmt(equity[active]!)}, drawdown ${pct(dd[active]!)}` : ""}
      legend={
        <>
          <span><i style={{ width: 18, borderTop: "2px solid var(--ink)" }} />Equity</span>
          {band && <span><i style={{ width: 18, height: 10, background: "color-mix(in srgb, var(--ink) 14%, transparent)" }} />{band.label}</span>}
          <span><i style={{ width: 18, height: 10, borderBottom: "1.5px solid var(--danger)", background: "color-mix(in srgb, var(--danger) 18%, transparent)" }} />Drawdown</span>
        </>
      }
      table={() => ({
        columns: ["Date", "Equity", "Drawdown", ...(band ? [`${band.label}, low`, `${band.label}, high`] : [])],
        rows: t.map((v, i) => [fmtDate(v, timezone), fmt(equity[i]!), pct(dd[i]!), ...(band ? [fmt(band.lower[i]!), fmt(band.upper[i]!)] : [])]),
      })}
      tip={active == null ? null : (w) => ({
        x: geo(w).xs[active]!, y: 8, title: fmtDate(t[active]!, timezone),
        rows: [
          { value: fmt(equity[active]!), name: "equity" },
          { value: pct(dd[active]!), name: "below peak", danger: dd[active]! < 0 },
          ...(band ? [{ value: `${fmt(band.lower[active]!)} to ${fmt(band.upper[active]!)}`, name: band.label }] : []),
        ],
      })}
    >
      {(w) => {
        const { yt, left, X, xs, Y, D } = geo(w);
        const right = w - 12;
        const area = `${linePath(xs, dd.map(D))}L${right} ${D(0)}L${left} ${D(0)}Z`;
        const wx = xs[worst]!;
        const end = wx > w - 90;
        return (
          <svg
            width={w} height={height} role="application" aria-label={`${label}. Left and right arrows read the values.`} {...keys}
            onPointerMove={(e) => {
              const v = X.invert(e.clientX - e.currentTarget.getBoundingClientRect().left);
              const i = clamp(lastAtOrBefore(t, v), 0, t.length - 1);
              point(i + 1 < t.length && t[i + 1]! - v < v - t[i]! ? i + 1 : i);
            }}
            onPointerLeave={() => point(null)}
          >
            {yt.map((v) => (
              <g key={v}>
                <line className={frame.grid} x1={left} x2={right} y1={Y(v)} y2={Y(v)} />
                <text x={left - 6} y={Y(v)} dy="0.35em" textAnchor="end">{fmtCompact(v)}</text>
              </g>
            ))}
            {band && <path d={`${linePath(xs, band.upper.map(Y))}${linePath([...xs].reverse(), [...band.lower].reverse().map(Y)).replace("M", "L")}Z`} fill="var(--ink)" opacity="0.12" />}
            {floor && (
              <g>
                <line x1={left} x2={right} y1={Y(floor.value)} y2={Y(floor.value)} stroke="var(--danger)" strokeWidth="1.5" strokeDasharray="6 4" />
                <text className={frame.danger} x={right} y={Y(floor.value) - 6} textAnchor="end">{`${floor.label} ${fmt(floor.value)}`}</text>
              </g>
            )}
            <path d={linePath(xs, equity.map(Y))} fill="none" stroke="var(--ink)" strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
            <line className={frame.axis} x1={left} x2={right} y1={D(0)} y2={D(0)} />
            <text x={left - 6} y={D(0)} dy="0.35em" textAnchor="end">0%</text>
            <path d={area} fill="var(--danger)" opacity="0.18" />
            <path d={linePath(xs, dd.map(D))} fill="none" stroke="var(--danger)" strokeWidth="1.25" strokeLinejoin="round" />
            {dd[worst]! < 0 && (
              <g>
                <circle cx={wx} cy={D(dd[worst]!)} r="3.5" fill="var(--danger)" stroke="var(--surface)" strokeWidth="2" />
                <text className={frame.danger} x={wx + (end ? -10 : 10)} y={D(dd[worst]!)} dy="0.35em" textAnchor={end ? "end" : "start"} stroke="var(--surface)" strokeWidth="3" paintOrder="stroke">{`${pct(dd[worst]!)} worst`}</text>
              </g>
            )}
            {timeTicks(t[0]!, t[t.length - 1]!, Math.floor(w / 90), timezone).map((k) => <text key={k.v} x={clamp(X(k.v), left + 12, w - 16)} y={height - 5} textAnchor="middle">{k.text}</text>)}
            {active != null && (
              <g>
                <line className={frame.cross} x1={xs[active]} x2={xs[active]} y1={8} y2={height - 24} />
                <circle cx={xs[active]} cy={Y(equity[active]!)} r="4" fill="var(--ink)" stroke="var(--surface)" strokeWidth="2" />
              </g>
            )}
          </svg>
        );
      }}
    </Frame>
  );
}
