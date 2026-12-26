import type { ReactNode } from "react";
import { fmtDate, fmtNum } from "./format.ts";
import { type ChartProps, Frame, frame, useActive } from "./Frame.tsx";
import { clamp, extent, linear, linePath, pad, tickDigits, ticks } from "./math.ts";
import { timeTicks } from "./timeTicks.ts";

export interface LineSeriesData {
  name: string;
  /** One value per entry of `x`. null leaves a gap. */
  values: (number | null)[];
}

/** Fixed looks in fixed order: series are told apart by weight and dash, not hue. */
export const LINE_STYLES = [
  { width: 2, dash: undefined, stroke: "var(--ink)" },
  { width: 1.5, dash: "6 4", stroke: "var(--ink)" },
  { width: 1.5, dash: "1.5 3.5", stroke: "var(--ink)" },
  { width: 1.25, dash: undefined, stroke: "var(--ink-3)" },
] as const;

/** Short sample of a line look, for legends and tooltips. */
export function LineKey({ index }: { index: number }): ReactNode {
  const s = LINE_STYLES[index % 4]!;
  return (
    <svg width="22" height="8" aria-hidden="true">
      <line x1="1" x2="21" y1="4" y2="4" stroke={s.stroke} strokeWidth={s.width} strokeDasharray={s.dash} strokeLinecap="round" />
    </svg>
  );
}

export interface LineChartProps extends ChartProps {
  /** Epoch ms when `xKind` is "time", otherwise plain numbers. Ascending. */
  x: number[];
  /** One to four series. */
  series: LineSeriesData[];
  xKind?: "time" | "number";
  timezone?: string;
  /** Formats values in labels, tooltip and table. */
  format?: (v: number) => string;
  formatX?: (v: number) => string;
  /** A dashed reference line, such as a limit. */
  reference?: { value: number; label: string };
}

/** One to four lines on one axis, named at their ends, with a crosshair that reads every series. */
export function LineChart(p: LineChartProps) {
  const { label, x, xKind = "number", timezone = "UTC", height = 240, reference } = p;
  const series = p.series.slice(0, 4);
  const fmt = p.format ?? ((v: number) => fmtNum(v));
  const fmtX = p.formatX ?? (xKind === "time" ? (v: number) => fmtDate(v, timezone) : (v: number) => fmtNum(v, Number.isInteger(v) ? 0 : 2));
  const { active, keys, point, spoken } = useActive(x.length);
  const [lo, hi] = pad(extent([...series.flatMap((s) => s.values), reference?.value]));
  const say = active == null ? "" : `${fmtX(x[active]!)}: ${series.map((s) => `${s.name} ${s.values[active] == null ? "no value" : fmt(s.values[active]!)}`).join(", ")}`;

  const geo = (w: number) => {
    const yt = ticks(lo, hi, Math.max(2, Math.floor(height / 48)));
    const yd = tickDigits(yt);
    const yLabel = p.format ?? ((v: number) => fmtNum(v, yd));
    const left = 8 + Math.max(...yt.map((v) => yLabel(v).length)) * 6.2;
    const ends = series.map((s, i) => {
      let k = s.values.length - 1;
      while (k >= 0 && s.values[k] == null) k--;
      return { i, k, v: s.values[k] ?? null, name: s.name };
    });
    const room = Math.min(w * 0.24, 10 + Math.max(...series.map((s) => s.name.length)) * 6.2);
    const Y = linear(lo, hi, height - 22, 6);
    const spread = ends.filter((e) => e.v != null).map((e) => Y(e.v!)).sort((a, b) => a - b);
    // End labels only when they sit apart. Otherwise the legend names the lines.
    const direct = series.length > 1 && w > 420 && spread.every((v, i) => i === 0 || v - spread[i - 1]! >= 13);
    const X = linear(x[0]!, x[x.length - 1]!, left, w - (direct ? room : 10));
    const xs = x.map(X);
    return { yt, yLabel, left, ends, Y, X, xs, direct };
  };

  return (
    <Frame
      {...p}
      height={height}
      empty={(x.length === 0 || series.length === 0) && "Nothing to draw yet."}
      spoken={spoken ? say : ""}
      legend={series.length > 1 && series.map((s, i) => <span key={s.name}><LineKey index={i} />{s.name}</span>)}
      table={() => ({ columns: [xKind === "time" ? "Date" : "X", ...series.map((s) => s.name)], rows: x.map((v, i) => [fmtX(v), ...series.map((s) => (s.values[i] == null ? "" : fmt(s.values[i]!)))]) })}
      tip={active == null ? null : (w) => ({
        x: geo(w).xs[active]!, y: 8, title: fmtX(x[active]!),
        rows: series.map((s, i) => ({ value: s.values[active] == null ? "No value" : fmt(s.values[active]!), name: s.name, key: <LineKey index={i} /> })),
      })}
    >
      {(w) => {
        const { yt, yLabel, left, ends, Y, X, xs, direct } = geo(w);
        const nearest = (px: number) => {
          const t = X.invert(px);
          let a = 0;
          let b = x.length - 1;
          while (b - a > 1) {
            const m = (a + b) >> 1;
            if (x[m]! <= t) a = m;
            else b = m;
          }
          return t - x[a]! < x[b]! - t ? a : b;
        };
        const xt = xKind === "time" ? timeTicks(x[0]!, x[x.length - 1]!, Math.floor(w / 90), timezone) : ticks(x[0]!, x[x.length - 1]!, Math.floor(w / 90)).map((v) => ({ v, text: fmtX(v) }));
        return (
          <svg
            width={w} height={height} role="application" aria-label={`${label}. Left and right arrows read the values.`} {...keys}
            onPointerMove={(e) => point(nearest(e.clientX - e.currentTarget.getBoundingClientRect().left))}
            onPointerLeave={() => point(null)}
          >
            {yt.map((v) => (
              <g key={v}>
                <line className={v === 0 ? frame.axis : frame.grid} x1={left} x2={X(x[x.length - 1]!)} y1={Y(v)} y2={Y(v)} />
                <text x={left - 6} y={Y(v)} dy="0.35em" textAnchor="end">{yLabel(v)}</text>
              </g>
            ))}
            {xt.map((t) => <text key={t.v} x={clamp(X(t.v), left + 12, w - 16)} y={height - 5} textAnchor="middle">{t.text}</text>)}
            {reference && (
              <g>
                <line x1={left} x2={X(x[x.length - 1]!)} y1={Y(reference.value)} y2={Y(reference.value)} stroke="var(--ink-2)" strokeWidth="1.5" strokeDasharray="6 4" />
                <text x={left + 6} y={Y(reference.value) - 6}>{`${reference.label} ${fmt(reference.value)}`}</text>
              </g>
            )}
            {series.map((s, i) => {
              const st = LINE_STYLES[i]!;
              return <path key={s.name} d={linePath(xs, s.values.map((v) => (v == null ? null : Y(v))))} fill="none" stroke={st.stroke} strokeWidth={st.width} strokeDasharray={st.dash} strokeLinejoin="round" strokeLinecap="round" />;
            })}
            {direct && ends.map((e) => e.v != null && <text key={e.i} className={e.i === 0 ? frame.strong : undefined} x={xs[e.k]! + 7} y={Y(e.v)} dy="0.35em">{e.name}</text>)}
            {active != null && (
              <g>
                <line className={frame.cross} x1={xs[active]} x2={xs[active]} y1={6} y2={height - 22} />
                {series.map((s, i) => s.values[active] != null && <circle key={i} cx={xs[active]} cy={Y(s.values[active]!)} r="4" fill="var(--ink)" stroke="var(--surface)" strokeWidth="2" />)}
              </g>
            )}
          </svg>
        );
      }}
    </Frame>
  );
}
