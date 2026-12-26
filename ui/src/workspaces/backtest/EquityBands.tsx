import { useMemo } from "react";
import type { Experiment } from "@/api";
import { fmtCompact } from "@/charts";
import { Frame, frame, useActive } from "@/charts/Frame";
import { clamp, extent, lastAtOrBefore, linear, linePath, pad, ticks } from "@/charts/math";
import { timeTicks } from "@/charts/timeTicks";
import { formatDate, formatMoney } from "@/lib/format";
import { partOf, partWord } from "./words";

const HEIGHT = 340;
const TOP = 26;
const FOOT = 22;

interface Point {
  t: number;
  equity: number;
  /** Percent below the peak, zero or negative. */
  below: number;
}

/** Equity and drawdown with the parts of the period behind them. The kit's EquityChart cannot draw parts, and the
 *  sealed holdout has to be visible as a place nobody has looked at yet. */
export function EquityBands({ e, zone }: { e: Experiment; zone: string }) {
  const { points, parts, opened } = useMemo(() => {
    const r = e.report;
    const all: Point[] = (r?.equity ?? []).map((p) => {
      const peak = p.equity_micros + p.drawdown_micros;
      return { t: p.t, equity: p.equity_micros, below: peak > 0 ? (-p.drawdown_micros / peak) * 100 : 0 };
    });
    // The engine keeps the holdout out of the equity curve. Once opened, its closed trades continue the line.
    const late = e.holdout.result ? (r?.trades ?? []).filter((t) => partOf(t.id) === "holdout").sort((a, b) => a.exit_at - b.exit_at) : [];
    const whole = late.length > 0 && late.length === e.holdout.result?.n;
    if (whole) {
      let equity = all[all.length - 1]?.equity ?? e.config.starting_balance_micros;
      let peak = all.reduce((m, p) => Math.max(m, p.equity), equity);
      all.push({ t: e.holdout.from, equity, below: ((equity - peak) / peak) * 100 });
      for (const t of late) {
        equity += t.net_micros;
        peak = Math.max(peak, equity);
        all.push({ t: t.exit_at, equity, below: ((equity - peak) / peak) * 100 });
      }
    }
    const named = (r?.segments ?? []).filter((x) => x.name !== "holdout").map((x) => ({ id: x.name, from: x.from, to: x.to }));
    return { points: all, parts: [...named, { id: "holdout", from: e.holdout.from, to: e.holdout.to }], opened: whole };
  }, [e]);
  const { active, keys, point, spoken } = useActive(points.length);
  const money = (v: number) => formatMoney(v, { decimals: 0 });
  const pc = (v: number) => `${v < 0 ? "\u2212" : ""}${Math.abs(v).toFixed(1)}%`;
  const start = e.config.starting_balance_micros;
  const [lo, hi] = pad(extent([start, ...points.map((p) => p.equity)]));
  const worst = points.reduce((m, p, i) => (p.below < (points[m]?.below ?? 0) ? i : m), 0);
  const floor = Math.min(-1, points[worst]?.below ?? 0) * 1.15;
  const split = TOP + Math.round((HEIGHT - TOP - FOOT) * 0.7);
  const t0 = parts[0]?.from ?? e.holdout.from;
  const t1 = e.holdout.to;
  const geo = (w: number) => {
    const yt = ticks(lo, hi, 4);
    const left = 10 + Math.max(...yt.map((v) => fmtCompact(v / 1e6).length), 5) * 6.2;
    return { yt, left, X: linear(t0, t1, left, w - 1), Y: linear(lo, hi, split - 8, TOP + 8), D: linear(floor, 0, HEIGHT - FOOT - 2, split + 10) };
  };
  const partAt = (t: number) => partWord(parts.find((p) => t >= p.from && t <= p.to)?.id ?? "");
  const now = active === null ? undefined : points[active];
  return (
    <Frame
      label="Equity and drawdown after costs, with the parts of the period"
      height={HEIGHT}
      empty={points.length < 2 && "The strategy closed no trades, so there is no equity curve."}
      spoken={spoken && now ? `${formatDate(now.t, zone)}, ${partAt(now.t)}: equity ${money(now.equity)}, ${pc(now.below)} below the peak` : ""}
      legend={
        <>
          <span>
            <i style={{ width: 18, borderTop: "2px solid var(--ink)" }} />
            Equity
          </span>
          <span>
            <i style={{ width: 18, height: 10, borderBottom: "1.5px solid var(--danger)", background: "color-mix(in srgb, var(--danger) 18%, transparent)" }} />
            Drawdown
          </span>
          {opened && <span>Holdout drawn from its closed trades</span>}
        </>
      }
      table={() => ({ columns: ["Date", "Part", "Equity", "Below peak"], rows: points.map((p) => [formatDate(p.t, zone), partAt(p.t), money(p.equity), pc(p.below)]) })}
      tip={
        now
          ? (w) => ({
              x: geo(w).X(now.t),
              y: TOP + 4,
              title: `${formatDate(now.t, zone)}, ${partAt(now.t)}`,
              rows: [
                { value: money(now.equity), name: "equity" },
                { value: pc(now.below), name: "below peak", danger: now.below < 0 },
              ],
            })
          : null
      }
    >
      {(w) => {
        const { yt, left, X, Y, D } = geo(w);
        const xs = points.map((p) => X(p.t));
        const first = xs[0] ?? left;
        const last = xs[xs.length - 1] ?? left;
        const low = points[worst];
        const lowX = xs[worst] ?? left;
        const lowEnd = lowX > w * 0.7;
        return (
          <svg
            width={w}
            height={HEIGHT}
            role="application"
            aria-label="Equity and drawdown. Left and right arrows read the values."
            {...keys}
            onPointerMove={(ev) => {
              const v = X.invert(ev.clientX - ev.currentTarget.getBoundingClientRect().left);
              point(
                clamp(
                  lastAtOrBefore(
                    points.map((p) => p.t),
                    v,
                  ),
                  0,
                  points.length - 1,
                ),
              );
            }}
            onPointerLeave={() => point(null)}
          >
            <defs>
              <pattern id="sealed" width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                <line x1="0" x2="0" y1="0" y2="7" stroke="var(--line-strong)" strokeWidth="1" />
              </pattern>
            </defs>
            {parts.map((p) => {
              const x = X(p.from);
              const wide = X(p.to) - x;
              const sealed = p.id === "holdout" && e.holdout.sealed;
              const text = sealed ? "Holdout, sealed" : partWord(p.id);
              return (
                <g key={p.id}>
                  <rect x={x} y={0} width={Math.max(0, wide)} height={HEIGHT - FOOT} fill={sealed ? "url(#sealed)" : "var(--ink)"} opacity={sealed ? 1 : p.id === "train" ? 0.045 : p.id === "validation" ? 0.085 : 0.02} />
                  <line x1={x} x2={x} y1={0} y2={HEIGHT - FOOT} stroke="var(--line-strong)" />
                  {wide > text.length * 6 + 12 && (
                    <text className={frame.strong} x={x + 8} y={15} stroke="var(--surface)" strokeWidth={sealed ? 5 : 0} paintOrder="stroke">
                      {text}
                    </text>
                  )}
                </g>
              );
            })}
            {yt.map((v) => (
              <g key={v}>
                <line className={frame.grid} x1={left} x2={w} y1={Y(v)} y2={Y(v)} />
                <text x={left - 6} y={Y(v)} dy="0.35em" textAnchor="end">
                  {fmtCompact(v / 1e6)}
                </text>
              </g>
            ))}
            <line x1={left} x2={w} y1={Y(start)} y2={Y(start)} stroke="var(--ink-3)" strokeDasharray="3 3" />
            <path d={linePath(xs, points.map((p) => Y(p.equity)))} fill="none" stroke="var(--ink)" strokeWidth="1.75" strokeLinejoin="round" />
            <line className={frame.axis} x1={left} x2={w} y1={D(0)} y2={D(0)} />
            <text x={left - 6} y={D(0)} dy="0.35em" textAnchor="end">
              0%
            </text>
            <path d={`${linePath(xs, points.map((p) => D(p.below)))}L${last} ${D(0)}L${first} ${D(0)}Z`} fill="var(--danger)" opacity="0.18" />
            <path d={linePath(xs, points.map((p) => D(p.below)))} fill="none" stroke="var(--danger)" strokeWidth="1.25" />
            {low && low.below < 0 && (
              <text className={frame.danger} x={lowX + (lowEnd ? -8 : 8)} y={D(low.below)} dy="0.2em" textAnchor={lowEnd ? "end" : "start"} stroke="var(--surface)" strokeWidth="3" paintOrder="stroke">
                {`${pc(low.below)} worst`}
              </text>
            )}
            {timeTicks(t0, t1, Math.floor(w / 100), zone).map((k) => (
              <text key={k.v} x={clamp(X(k.v), left + 12, w - 18)} y={HEIGHT - 5} textAnchor="middle">
                {k.text}
              </text>
            ))}
            {now && (
              <g>
                <line className={frame.cross} x1={X(now.t)} x2={X(now.t)} y1={TOP} y2={HEIGHT - FOOT} />
                <circle cx={X(now.t)} cy={Y(now.equity)} r="4" fill="var(--ink)" stroke="var(--surface)" strokeWidth="2" />
              </g>
            )}
          </svg>
        );
      }}
    </Frame>
  );
}
