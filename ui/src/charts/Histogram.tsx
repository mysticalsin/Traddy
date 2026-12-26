import { fmtNum } from "./format.ts";
import { type ChartProps, Frame, frame, LossHatch, useActive, useSvgId } from "./Frame.tsx";
import { extent, linear, tickDigits, ticks } from "./math.ts";

export interface HistogramProps extends ChartProps {
  values: number[];
  /** Wished number of bins. Edges are rounded to clean numbers. Default 24. */
  bins?: number;
  format?: (v: number) => string;
  /** Vertical marks, such as the mean or a percentile. */
  marks?: { value: number; label: string; /** Said instead of the label and the value. */ text?: string }[];
  /** Hatch bins that lie below zero, for results. Default true. */
  lossBelowZero?: boolean;
}

export interface Bin {
  from: number;
  to: number;
  count: number;
}

/** Bins with clean edges. Zero is always an edge, so no bin mixes gains and losses. */
export function binValues(values: number[], want: number): Bin[] {
  const v = values.filter(Number.isFinite);
  if (v.length === 0) return [];
  const [lo, hi] = extent(v);
  if (lo === hi) return [{ from: lo, to: hi, count: v.length }];
  const t = ticks(lo, hi, want);
  const step = t.length > 1 ? t[1]! - t[0]! : hi - lo;
  const first = Math.floor(lo / step + 1e-9);
  const n = Math.floor(hi / step + 1e-9) - first + 1;
  const out = Array.from({ length: n }, (_, i) => ({ from: Number(((first + i) * step).toPrecision(12)), to: Number(((first + i + 1) * step).toPrecision(12)), count: 0 }));
  for (const x of v) out[Math.min(n - 1, Math.max(0, Math.floor(x / step + 1e-9) - first))]!.count++;
  return out;
}

/** How often each size of result occurred. */
export function Histogram(p: HistogramProps) {
  const { label, values, bins = 24, marks = [], lossBelowZero = true, height = 220 } = p;
  const id = useSvgId();
  const b = binValues(values, bins);
  const { active, keys, point, spoken } = useActive(b.length);
  const max = Math.max(1, ...b.map((x) => x.count));
  const total = values.filter(Number.isFinite).length;
  const digits = tickDigits(b.map((x) => x.from));
  const fmt = p.format ?? ((v: number) => fmtNum(v, digits));
  const range = (x: Bin) => `${fmt(x.from)} to ${fmt(x.to)}`;
  const share = (x: Bin) => `${((x.count / total) * 100).toFixed(1)}%`;
  const top = marks.length ? 26 : 8;
  const geo = (w: number) => {
    const yt = ticks(0, max, 3).filter(Number.isInteger);
    const left = 12 + String(yt[yt.length - 1]).length * 6.5;
    return { yt, left, X: linear(b[0]?.from ?? 0, b[b.length - 1]?.to ?? 1, left, w - 8), Y: linear(0, max, height - 22, top) };
  };
  return (
    <Frame
      {...p}
      height={height}
      empty={b.length === 0 && "No results to count yet."}
      spoken={spoken && active != null ? `${range(b[active]!)}: ${b[active]!.count} of ${total}` : ""}
      legend={<span>n = {total.toLocaleString("en-US")}</span>}
      table={() => ({ columns: ["From", "To", "Count", "Share"], rows: b.map((x) => [fmt(x.from), fmt(x.to), x.count, share(x)]) })}
      tip={active == null ? null : (w) => ({ x: geo(w).X((b[active]!.from + b[active]!.to) / 2), y: 4, title: range(b[active]!), rows: [{ value: String(b[active]!.count), name: `of ${total}, ${share(b[active]!)}` }] })}
    >
      {(w) => {
        const { yt, left, X, Y } = geo(w);
        const zero = Y(0);
        const xt = ticks(X.domain[0], X.domain[1], Math.floor(w / 80));
        return (
          <svg width={w} height={height} role="application" aria-label={`${label}. Arrow keys move between bins.`} {...keys}>
            <defs><LossHatch id={id} /></defs>
            {yt.map((v) => (
              <g key={v}>
                <line className={v === 0 ? frame.axis : frame.grid} x1={left} x2={w - 8} y1={Y(v)} y2={Y(v)} />
                <text x={left - 6} y={Y(v)} dy="0.35em" textAnchor="end">{v}</text>
              </g>
            ))}
            {b.map((x, i) => {
              const x0 = X(x.from) + 1;
              const bw = Math.max(1, X(x.to) - X(x.from) - 2);
              const neg = lossBelowZero && x.to <= 0;
              return (
                <g key={i} onPointerEnter={() => point(i)} onPointerLeave={() => point(null)}>
                  <rect x={x0 - 1} y={top} width={bw + 2} height={zero - top} fill="transparent" />
                  <rect x={x0} y={Y(x.count)} width={bw} height={zero - Y(x.count)} fill={neg ? `url(#${id})` : "var(--ink)"} opacity={active == null || active === i ? 1 : 0.55} />
                </g>
              );
            })}
            {xt.map((v) => <text key={v} x={X(v)} y={height - 5} textAnchor="middle">{fmt(v)}</text>)}
            {marks.map((m, i) => {
              const x = X(m.value);
              const text = m.text ?? `${m.label} ${p.format ? fmt(m.value) : fmtNum(m.value, digits + 1)}`;
              const end = x + text.length * 6 > w;
              return (
                <g key={i}>
                  <line x1={x} x2={x} y1={14 + (i % 2) * 11} y2={zero} stroke="var(--ink-2)" strokeWidth="1.5" strokeDasharray="6 4" />
                  <text x={x + (end ? -5 : 5)} y={11 + (i % 2) * 13} textAnchor={end ? "end" : "start"} stroke="var(--surface)" strokeWidth="3" paintOrder="stroke">{text}</text>
                </g>
              );
            })}
          </svg>
        );
      }}
    </Frame>
  );
}
