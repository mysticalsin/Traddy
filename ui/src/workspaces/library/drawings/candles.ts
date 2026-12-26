import { seeded } from "@/charts";

export interface Bar {
  o: number;
  h: number;
  l: number;
  c: number;
}
type Limits = (i: number) => readonly [low: number, high: number] | undefined;

/** Candles whose closes follow straight lines between `[bar, price]` points, with repeatable noise around them.
 *  `limits` keeps a bar, wicks included, inside a price range, so a drawing can promise what a rule promises. */
export function walk(points: ReadonlyArray<readonly [number, number]>, seed: number, limits: Limits = () => undefined, noise = 7): Bar[] {
  const rand = seeded(seed);
  const last = points.at(-1)?.[0] ?? 0;
  const bars: Bar[] = [];
  let before = points[0]?.[1] ?? 0;
  for (let i = 0; i <= last; i++) {
    const next = points.findIndex(([at]) => at >= i);
    const [x1, y1] = points[next] ?? [0, 0];
    const [x0, y0] = points[next - 1] ?? [x1, y1];
    const line = x1 === x0 ? y1 : y0 + ((y1 - y0) * (i - x0)) / (x1 - x0);
    const [low, high] = limits(i) ?? [-Infinity, Infinity];
    const inside = (v: number) => Math.min(high, Math.max(low, v));
    const jitter = (rand() - 0.5) * noise;
    // A point of the path is a promise, so only the bars between points are moved.
    const c = inside(i === x1 ? line : line + jitter);
    const o = inside(before);
    const h = inside(Math.max(o, c) + rand() * noise * 0.45);
    const l = inside(Math.min(o, c) - rand() * noise * 0.45);
    bars.push({ o, h, l, c });
    before = c;
  }
  return bars;
}

/** Replaces one bar and lets the next one open where it closed. */
export function place(bars: Bar[], i: number, bar: Partial<Bar>): void {
  const old = bars[i];
  if (!old) return;
  const b = { ...old, ...bar };
  bars[i] = { o: b.o, c: b.c, h: bar.h ?? Math.max(b.o, b.c, old.h), l: bar.l ?? Math.min(b.o, b.c, old.l) };
  const after = bars[i + 1];
  if (after) bars[i + 1] = { ...after, o: b.c, h: Math.max(after.h, b.c), l: Math.min(after.l, b.c) };
}
