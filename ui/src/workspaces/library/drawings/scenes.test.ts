import { describe, expect, it } from "vitest";
import { scenesFor, wholeWave } from "./scenes";

/* A person approves a rule partly on what its drawing shows, so the drawing has to obey the card at every setting. */

const cases = (id: string, numbers: Record<string, number>) => Object.fromEntries(scenesFor(id, numbers).map((x) => [x.key, x]));
const IDS = ["icc.swing", "icc.indication", "icc.correction", "icc.continuation", "icc.invalidation", "icc.expiry", "icc.bearish", "icc.news_blackout"];

describe("rule drawings", () => {
  it("are whole candles at the limits of every setting", () => {
    const ends: Record<string, number>[] = [
      {},
      { swing_left: 1, swing_right: 1, min_retrace_frac: 0.05, max_retrace_frac: 0.61, correction_expiry_bars: 2, continuation_expiry_bars: 2, news_blackout_min: 0 },
      { swing_left: 10, swing_right: 10, min_retrace_frac: 0.6, max_retrace_frac: 1, correction_expiry_bars: 96, continuation_expiry_bars: 96, news_blackout_min: 240 },
    ];
    for (const n of ends)
      for (const bars of [...IDS.flatMap((id) => scenesFor(id, n).map((x) => x.bars)), wholeWave(n).bars])
        for (const b of bars) {
          expect(Number.isFinite(b.o + b.h + b.l + b.c)).toBe(true);
          expect(b.h).toBeGreaterThanOrEqual(Math.max(b.o, b.c));
          expect(b.l).toBeLessThanOrEqual(Math.min(b.o, b.c));
        }
  });

  it("show a swing high that its neighbours confirm, and one that they do not", () => {
    for (const left of [1, 2, 5, 10])
      for (const right of [1, 2, 5, 10]) {
        const c = cases("icc.swing", { swing_left: left, swing_right: right });
        const at = (key: string) => {
          const item = c[key]?.items.find((i) => i.t === "note");
          return item?.t === "note" ? item.i : -1;
        };
        const good = c.holds!.bars;
        const k = at("holds");
        for (let i = k - left; i < k; i++) expect(good[i]!.h).toBeLessThan(good[k]!.h);
        for (let i = k + 1; i <= k + right; i++) expect(good[i]!.h).toBeLessThanOrEqual(good[k]!.h);
        const bad = c.fails!.bars;
        expect(Math.max(...bad.slice(k + 1, k + right + 1).map((b) => b.h))).toBeGreaterThan(bad[k]!.h);
      }
  });

  it("give back the share of the leg that they claim", () => {
    for (const [min, max] of [
      [0.05, 0.61],
      [0.25, 0.9],
      [0.6, 1],
    ] as const) {
      const c = cases("icc.correction", { min_retrace_frac: min, max_retrace_frac: max });
      const share = (key: string) => {
        const bars = c[key]!.bars;
        const top = Math.max(...bars.slice(0, 34).map((b) => b.h));
        const origin = Math.min(...bars.slice(0, 23).map((b) => b.l));
        return (top - Math.min(...bars.slice(24).map((b) => b.l))) / (top - origin);
      };
      expect(share("holds")).toBeGreaterThan(min);
      expect(share("holds")).toBeLessThan(max);
      expect(share("shallow")).toBeLessThan(min);
      expect(share("deep")).toBeGreaterThan(max);
    }
  });

  it("tell a body close from a wick", () => {
    for (const [id, bar, level, up] of [
      ["icc.indication", 31, 64, true],
      ["icc.continuation", 33, 63, true],
      ["icc.invalidation", 29, 32, false],
    ] as const) {
      const c = cases(id, {});
      const beyond = (price: number) => (up ? price > level : price < level);
      const good = c.holds!.bars[bar]!;
      const wick = (c.wick ?? c.fails)!.bars[bar]!;
      expect(beyond(good.c)).toBe(true);
      expect(beyond(wick.c)).toBe(false);
      expect(beyond(up ? wick.h : wick.l)).toBe(true);
    }
  });
});
