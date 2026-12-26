import { fmtSigned } from "./format.ts";
import { type ChartProps, Frame, frame, LossHatch, useActive, useSvgId } from "./Frame.tsx";
import { extent, linear, ticks } from "./math.ts";

export interface BarDatum {
  label: string;
  value: number;
  /** Sample size, shown in the tooltip and table. */
  n?: number;
}

export interface BarChartProps extends ChartProps {
  data: BarDatum[];
  /** "horizontal" suits long names. Its height follows the number of rows. Default "vertical". */
  orientation?: "vertical" | "horizontal";
  /** Default shows a sign, because negative bars must say so in words as well. */
  format?: (v: number) => string;
  onSelect?: (index: number) => void;
}

/** A bar with rounded corners at the data end only. */
function barPath(x: number, y: number, w: number, h: number, end: "top" | "bottom" | "left" | "right"): string {
  const r = Math.min(3, w / 2, h / 2);
  const [tl, tr, br, bl] = [end === "top" || end === "left", end === "top" || end === "right", end === "bottom" || end === "right", end === "bottom" || end === "left"].map((v) => (v ? r : 0)) as [number, number, number, number];
  return `M${x + tl} ${y}H${x + w - tr}q${tr} 0 ${tr} ${tr}V${y + h - br}q0 ${br} ${-br} ${br}H${x + bl}q${-bl} 0 ${-bl} ${-bl}V${y + tl}q0 ${-tl} ${tl} ${-tl}Z`;
}

/** Bars from a zero line. Gains are ink; losses are hatched in the danger token and carry a minus sign. */
export function BarChart(p: BarChartProps) {
  const { label, data, orientation = "vertical", onSelect } = p;
  const flat = orientation === "horizontal";
  const height = flat ? data.length * 28 + 8 : (p.height ?? 240);
  const fmt = p.format ?? ((v: number) => fmtSigned(v));
  const id = useSvgId();
  const { active, keys, point, spoken } = useActive(data.length);
  const [lo0, hi0] = extent(data.map((d) => d.value));
  const lo = Math.min(0, lo0);
  const hi = Math.max(0, hi0);
  const wide = Math.max(...data.map((d) => fmt(d.value).length), 1) * 6.4 + 10;

  const geo = (w: number) => {
    if (flat) {
      const left = Math.min(w * 0.4, 12 + Math.max(...data.map((d) => d.label.length)) * 6);
      const V = linear(lo, hi, left + (lo < 0 ? wide : 0), w - (hi > 0 ? wide : 4));
      return { left, V, size: 14, mid: (i: number) => 4 + i * 28 + 14 };
    }
    const span = hi - lo || 1;
    const V = linear(lo - (lo < 0 ? span * 0.12 : 0), hi + (hi > 0 ? span * 0.1 : 0), height - 24, 6);
    const yt = ticks(V.domain[0], V.domain[1], Math.max(2, Math.floor(height / 44)));
    const left = 10 + Math.max(...yt.map((v) => fmt(v).length)) * 6.2;
    const slot = (w - left - 4) / data.length;
    return { left, V, yt, slot, size: Math.min(24, Math.max(1, slot - 2)), mid: (i: number) => left + slot * (i + 0.5) };
  };
  const nameOf = (s: string, px: number) => (s.length * 6 > px ? `${s.slice(0, Math.max(1, Math.floor(px / 6) - 1))}\u2026` : s);

  return (
    <Frame
      {...p}
      height={height}
      empty={data.length === 0 && "Nothing to compare yet."}
      spoken={spoken && active != null ? `${data[active]!.label}: ${fmt(data[active]!.value)}` : ""}
      table={() => ({ columns: ["Name", "Value", ...(data.some((d) => d.n != null) ? ["Sample size"] : [])], rows: data.map((d) => [d.label, fmt(d.value), ...(data.some((x) => x.n != null) ? [d.n ?? ""] : [])]) })}
      tip={active == null ? null : (w) => {
        const g = geo(w);
        const d = data[active]!;
        return {
          x: flat ? g.V(Math.max(0, d.value)) : g.mid(active), y: flat ? g.mid(active) + 10 : 4, title: d.label,
          rows: [{ value: fmt(d.value), danger: d.value < 0 }, ...(d.n != null ? [{ value: `n = ${d.n}` }] : [])],
        };
      }}
    >
      {(w) => {
        const g = geo(w);
        const zero = g.V(0);
        const labelAll = flat || (g.slot ?? 0) > wide - 4;
        const every = flat ? 1 : Math.ceil(44 / (g.slot ?? 44));
        return (
          <svg
            width={w} height={height} role="application" aria-label={`${label}. Arrow keys move between bars.`} {...keys}
            onKeyDown={(e) => {
              if (e.key === "Enter" && active != null) onSelect?.(active);
              else keys.onKeyDown(e);
            }}
          >
            <defs><LossHatch id={id} /></defs>
            {g.yt?.map((v) => (
              <g key={v}>
                <line className={frame.grid} x1={g.left} x2={w - 4} y1={g.V(v)} y2={g.V(v)} />
                <text x={g.left - 6} y={g.V(v)} dy="0.35em" textAnchor="end">{v === 0 ? "0" : fmt(v)}</text>
              </g>
            ))}
            {data.map((d, i) => {
              const m = g.mid(i);
              const v = g.V(d.value);
              const neg = d.value < 0;
              const len = Math.max(1, Math.abs(v - zero));
              const s = g.size;
              const path = flat ? barPath(Math.min(v, zero), m - s / 2, len, s, neg ? "left" : "right") : barPath(m - s / 2, Math.min(v, zero), s, len, neg ? "bottom" : "top");
              return (
                <g key={i} onPointerEnter={() => point(i)} onPointerLeave={() => point(null)} onClick={onSelect && (() => onSelect(i))} style={{ cursor: onSelect && "pointer" }}>
                  {flat ? <rect x={0} y={m - 14} width={w} height={28} fill="transparent" /> : <rect x={m - g.slot! / 2} y={0} width={g.slot} height={height} fill="transparent" />}
                  <path d={path} fill={neg ? `url(#${id})` : "var(--ink)"} opacity={active == null || active === i ? 1 : 0.55} />
                  {labelAll && (flat ? (
                    <text className={neg ? frame.danger : frame.strong} x={v + (neg ? -6 : 6)} y={m} dy="0.35em" textAnchor={neg ? "end" : "start"}>{fmt(d.value)}</text>
                  ) : (
                    <text className={neg ? frame.danger : frame.strong} x={m} y={v + (neg ? 13 : -6)} textAnchor="middle" stroke="var(--surface)" strokeWidth="3" paintOrder="stroke">{fmt(d.value)}</text>
                  ))}
                  {flat ? <text x={g.left - 8} y={m} dy="0.35em" textAnchor="end">{nameOf(d.label, g.left - 8)}</text>
                    : i % every === 0 && <text x={m} y={height - 5} textAnchor="middle">{nameOf(d.label, g.slot! * every - 4)}</text>}
                </g>
              );
            })}
            {flat ? <line className={frame.axis} x1={zero} x2={zero} y1={0} y2={height} /> : <line className={frame.axis} x1={g.left} x2={w - 4} y1={zero} y2={zero} />}
          </svg>
        );
      }}
    </Frame>
  );
}
