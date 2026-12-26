import type { BarColumns } from "@/charts";
import { seeded } from "@/charts";

const STEP = 5 * 60_000;
/** A Monday at midnight. The pattern belongs to no market, so the date only has to be a plain one. */
const START = Date.UTC(2026, 0, 5);

export type Pattern = { [K in keyof BarColumns]: number[] };

/** A made-up line of candles to look at colours and to time drawing. It is not market data and says so on screen. */
export function testPattern(count: number): Pattern {
  const p: Pattern = { t: [], o: [], h: [], l: [], c: [], v: [] };
  const next = grower(p);
  for (let i = 0; i < count; i++) next();
  return p;
}

/** Adds one candle to the end of a pattern per call. */
export function grower(p: Pattern, seed = 7): () => void {
  const random = seeded(seed);
  return () => {
    const i = p.t.length;
    const o = p.c[i - 1] ?? 100;
    const c = o + (random() - 0.5) * 1.6 + Math.sin(i / 14) * 0.28;
    p.t.push(START + i * STEP);
    p.o.push(o);
    p.c.push(c);
    p.h.push(Math.max(o, c) + random() * 0.6);
    p.l.push(Math.min(o, c) - random() * 0.6);
    p.v.push(Math.round(200 + random() * 800));
  };
}
