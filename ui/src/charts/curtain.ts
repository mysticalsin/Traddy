import { lastAtOrBefore } from "./math.ts";
import type { BarColumns, HiddenFuture, Overlays } from "./types.ts";

/** Usual spacing of the bars: the smallest gap among the first 64 and last 64, so weekends do not count. */
export function barInterval(t: ArrayLike<number>): number {
  let best = Infinity;
  const n = t.length;
  const scan = (from: number, to: number) => {
    for (let i = Math.max(1, from); i < to; i++) {
      const d = t[i]! - t[i - 1]!;
      if (d > 0 && d < best) best = d;
    }
  };
  scan(1, Math.min(n, 64));
  scan(n - 64, n);
  return best === Infinity ? 0 : best;
}

/** How many leading bars may be shown. A bar counts once it has closed, unless a forming bar is allowed. */
export function visibleBarCount(bars: BarColumns, curtain?: HiddenFuture): number {
  if (!curtain) return bars.t.length;
  if (curtain.allowForming) return lastAtOrBefore(bars.t, curtain.time - 1) + 1;
  return lastAtOrBefore(bars.t, curtain.time - barInterval(bars.t)) + 1;
}

/**
 * Removes everything that was not known at the curtain time. The chart draws only what this returns,
 * so nothing later can reach the canvas, a tooltip or the table.
 */
export function clipToCurtain(o: Overlays, curtain?: HiddenFuture): Overlays {
  if (!curtain) return o;
  const T = curtain.time;
  const upTo = <X>(list: X[] | undefined, time: (x: X) => number) => list?.filter((x) => time(x) <= T);
  return {
    levels: upTo(o.levels, (l) => l.from),
    swings: upTo(o.swings, (s) => Math.max(s.time, s.confirmedAt)),
    waves: upTo(o.waves, (w) => Math.max(w.indication.to.time, w.indication.confirmedAt))?.map((w) => {
      const c = w.correction;
      const known = c && Math.max(c.from, c.confirmedAt) <= T;
      return {
        ...w,
        // An end later than the curtain would say how long the correction lasts, so it is dropped.
        correction: known ? { ...c, to: c.to != null && c.to <= T ? c.to : undefined } : undefined,
        continuation: w.continuation && w.continuation.from <= T ? w.continuation : undefined,
        invalidation: w.invalidation && w.invalidation.from <= T ? w.invalidation : undefined,
      };
    }),
    sessions: upTo(o.sessions, (s) => s.start)?.map((s) => ({ ...s, end: Math.min(s.end, T) })),
    news: upTo(o.news, (n) => n.time),
    trades: upTo(o.trades, (t) => t.time),
    orders: o.orders,
    indicators: o.indicators?.map((i) => {
      const n = lastAtOrBefore(i.t, T) + 1;
      return { ...i, t: Array.prototype.slice.call(i.t, 0, n), v: Array.prototype.slice.call(i.v, 0, n) };
    }),
  };
}
