import { fmtNum } from "./format.ts";
import { type ChartProps, Frame, frame, useActive } from "./Frame.tsx";
import { extent, linear, pad, tickDigits, ticks } from "./math.ts";

export interface ScatterPoint {
  x: number;
  y: number;
  label?: string;
}

export interface ScatterPlotProps extends ChartProps {
  points: ScatterPoint[];
  xLabel: string;
  yLabel: string;
  formatX?: (v: number) => string;
  formatY?: (v: number) => string;
  /** Points below zero on the y axis are losses: triangles pointing down, in the danger token. Default true. */
  lossBelowZero?: boolean;
  onSelect?: (index: number) => void;
}

/** Two measures against each other. The pointer picks the nearest point. */
export function ScatterPlot(p: ScatterPlotProps) {
  const { label, points, xLabel, yLabel, height = 280, lossBelowZero = true, onSelect } = p;
  const [x0, x1] = pad(extent(points.map((q) => q.x)));
  const [y0, y1] = pad(extent(points.map((q) => q.y)));
  const { active, keys, point, spoken } = useActive(points.length);
  // Keyboard order runs left to right.
  const order = points.map((_, i) => i).sort((a, b) => points[a]!.x - points[b]!.x || a - b);
  const cur = active == null ? null : order[active]!;
  const geo = (w: number) => {
    const xt = ticks(x0, x1, Math.floor(w / 90));
    const yt = ticks(y0, y1, Math.max(2, Math.floor(height / 56)));
    const fx = p.formatX ?? ((v: number) => fmtNum(v, tickDigits(xt)));
    const fy = p.formatY ?? ((v: number) => fmtNum(v, tickDigits(yt)));
    const left = 10 + Math.max(...yt.map((v) => fy(v).length)) * 6.2;
    return { xt, yt, fx, fy, left, X: linear(x0, x1, left, w - 8), Y: linear(y0, y1, height - 40, 22) };
  };
  const vx = p.formatX ?? ((v: number) => fmtNum(v));
  const vy = p.formatY ?? ((v: number) => fmtNum(v));
  return (
    <Frame
      {...p}
      height={height}
      empty={points.length === 0 && "No points to draw yet."}
      spoken={spoken && cur != null ? `${points[cur]!.label ?? "Point"}: ${xLabel} ${vx(points[cur]!.x)}, ${yLabel} ${vy(points[cur]!.y)}` : ""}
      legend={<span>n = {points.length.toLocaleString("en-US")}</span>}
      table={() => ({ columns: ["Point", xLabel, yLabel], rows: points.map((q, i) => [q.label ?? i + 1, vx(q.x), vy(q.y)]) })}
      tip={cur == null ? null : (w) => {
        const g = geo(w);
        const q = points[cur]!;
        return { x: g.X(q.x), y: g.Y(q.y) + 10, title: q.label, rows: [{ value: vy(q.y), name: yLabel, danger: lossBelowZero && q.y < 0 }, { value: vx(q.x), name: xLabel }] };
      }}
    >
      {(w) => {
        const { xt, yt, fx, fy, left, X, Y } = geo(w);
        const bottom = height - 40;
        const r = points.length > 400 ? 2.5 : 4;
        // One path per kind keeps thousands of points cheap: zero-length strokes with round caps are dots.
        const dots = (f: (q: ScatterPoint) => boolean) => points.filter(f).map((q) => `M${X(q.x).toFixed(1)} ${Y(q.y).toFixed(1)}h0`).join("");
        const marks = points.filter((q) => lossBelowZero && q.y < 0).map((q) => `M${(X(q.x) - r).toFixed(1)} ${(Y(q.y) - r * 0.8).toFixed(1)}h${r * 2}l${-r} ${r * 1.8}Z`).join("");
        const loss = (q: ScatterPoint) => lossBelowZero && q.y < 0;
        return (
          <svg
            width={w} height={height} role="application" aria-label={`${label}. Arrow keys move between points from left to right.`} {...keys}
            style={{ cursor: onSelect && "pointer" }}
            onPointerMove={(e) => {
              const b = e.currentTarget.getBoundingClientRect();
              const [mx, my] = [e.clientX - b.left, e.clientY - b.top];
              let best = -1;
              let d = 40 ** 2;
              order.forEach((k, i) => {
                const q = points[k]!;
                const dd = (X(q.x) - mx) ** 2 + (Y(q.y) - my) ** 2;
                if (dd < d) [d, best] = [dd, i];
              });
              point(best < 0 ? null : best);
            }}
            onPointerLeave={() => point(null)}
            onClick={() => cur != null && onSelect?.(cur)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && cur != null) onSelect?.(cur);
              else keys.onKeyDown(e);
            }}
          >
            <text x={left} y={11}>{yLabel}</text>
            <text x={w - 8} y={height - 4} textAnchor="end">{xLabel}</text>
            {yt.map((v) => (
              <g key={v}>
                <line className={v === 0 ? frame.axis : frame.grid} x1={left} x2={w - 8} y1={Y(v)} y2={Y(v)} />
                <text x={left - 6} y={Y(v)} dy="0.35em" textAnchor="end">{fy(v)}</text>
              </g>
            ))}
            {xt.map((v) => <g key={v}><line className={frame.axis} x1={X(v)} x2={X(v)} y1={bottom} y2={bottom + 4} /><text x={X(v)} y={bottom + 16} textAnchor="middle">{fx(v)}</text></g>)}
            <path d={dots((q) => !loss(q))} stroke="var(--ink)" strokeWidth={r * 2} strokeLinecap="round" opacity="0.75" />
            <path d={marks} fill="var(--danger)" opacity="0.85" />
            {cur != null && <circle cx={X(points[cur]!.x)} cy={Y(points[cur]!.y)} r={r + 4} fill="none" stroke="var(--ink)" strokeWidth="1.5" />}
          </svg>
        );
      }}
    </Frame>
  );
}
