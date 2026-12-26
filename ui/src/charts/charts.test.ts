import { describe, expect, it } from "vitest";
import { barInterval, clipToCurtain, visibleBarCount } from "./curtain.ts";
import { drawdown } from "./EquityChart.tsx";
import { fmtDate, fmtDateTime, fmtDay, fmtMonth, fmtPrice, minuteOfDay, wallClock, zoneName } from "./format.ts";
import { binValues } from "./Histogram.tsx";
import { placeWords, type Word } from "./labels.ts";
import { forceLayout } from "./layout.ts";
import { ticks } from "./math.ts";
import { timeTicks } from "./timeTicks.ts";
import type { Overlays } from "./types.ts";

const M = 60_000;
const bars = (n: number) => {
  const t = Array.from({ length: n }, (_, i) => i * 5 * M);
  return { t, o: t, h: t, l: t, c: t, v: t };
};

describe("hidden future", () => {
  it("shows a bar only once it has closed", () => {
    expect(visibleBarCount(bars(10), { time: 25 * M })).toBe(5);
    expect(visibleBarCount(bars(10), { time: 25 * M - 1 })).toBe(4);
    expect(visibleBarCount(bars(10), { time: 26 * M, allowForming: true })).toBe(6);
    expect(visibleBarCount(bars(10), { time: 25 * M, allowForming: true })).toBe(5);
    expect(visibleBarCount(bars(10))).toBe(10);
    expect(visibleBarCount(bars(0), { time: 0 })).toBe(0);
  });

  it("finds the bar spacing across a weekend gap", () => {
    expect(barInterval([0, 5, 1000, 1005])).toBe(5);
  });

  it("drops everything that was not known yet", () => {
    const T = 100;
    const o: Overlays = {
      levels: [{ price: 1, kind: "", label: "a", strength: 1, from: 100, touched: 0 }, { price: 1, kind: "", label: "b", strength: 1, from: 101, touched: 0 }],
      // The swing itself lies in the past but was confirmed later.
      swings: [{ time: 90, price: 1, type: "high", confirmedAt: 101 }, { time: 80, price: 1, type: "low", confirmedAt: 100 }],
      waves: [
        {
          id: "seen", direction: "long", indication: { from: { time: 1, price: 1 }, to: { time: 50, price: 2 }, confirmedAt: 60 },
          correction: { from: 55, to: 140, top: 2, bottom: 1, confirmedAt: 70 }, continuation: { price: 2, from: 150 }, invalidation: { price: 1, from: 60 },
        },
        { id: "late", direction: "long", indication: { from: { time: 1, price: 1 }, to: { time: 95, price: 2 }, confirmedAt: 110 } },
      ],
      sessions: [{ name: "x", start: 50, end: 300 }, { name: "y", start: 200, end: 300 }],
      news: [{ time: 101, impact: "high", title: "" }],
      trades: [{ id: "1", time: 90, price: 1, type: "entry", side: "long" }, { id: "1", time: 120, price: 2, type: "exit", side: "long", result: "+1 R" }],
      indicators: [{ id: "e", label: "e", t: [90, 100, 110], v: [1, 2, 3] }],
    };
    const c = clipToCurtain(o, { time: T });
    expect(c.levels!.map((l) => l.label)).toEqual(["a"]);
    expect(c.swings!.map((s) => s.time)).toEqual([80]);
    expect(c.waves!.map((w) => w.id)).toEqual(["seen"]);
    expect(c.waves![0]!.correction!.to).toBeUndefined();
    expect(c.waves![0]!.continuation).toBeUndefined();
    expect(c.waves![0]!.invalidation).toBeDefined();
    expect(c.sessions).toEqual([{ name: "x", start: 50, end: 100 }]);
    expect(c.news).toEqual([]);
    expect(c.trades!.map((t) => t.type)).toEqual(["entry"]);
    expect(c.indicators![0]!.v).toEqual([1, 2]);
    expect(clipToCurtain(o)).toBe(o);
  });
});

describe("helpers", () => {
  it("lays a graph out the same way for the same seed", () => {
    const g = { nodes: "abcdef".split("").map((id) => ({ id })), links: [{ source: "a", target: "b" }, { source: "a", target: "zz" }] };
    expect(forceLayout(g, 4)).toEqual(forceLayout(g, 4));
    expect(forceLayout(g, 4)).not.toEqual(forceLayout(g, 5));
    expect(forceLayout(g, 4).every((p) => Number.isFinite(p.x) && Number.isFinite(p.y))).toBe(true);
  });

  it("never mixes gains and losses in one bin and loses no value", () => {
    const v = [-1, -0.31, -0.01, 0, 0.02, 0.7, 2.4];
    const b = binValues(v, 9);
    expect(b.reduce((n, x) => n + x.count, 0)).toBe(v.length);
    expect(b.every((x) => x.to <= 0 || x.from >= 0)).toBe(true);
    expect(binValues([], 5)).toEqual([]);
    expect(binValues([2, 2], 5)).toEqual([{ from: 2, to: 2, count: 2 }]);
  });

  it("measures drawdown from the highest point so far", () => {
    expect(drawdown([100, 200, 150, 300])).toEqual([0, 0, -25, 0]);
  });

  it("writes months and prices the way every other screen does", () => {
    const at = Date.UTC(2026, 8, 16, 18, 40);
    // A browser's own British English says "Sept" for this one month.
    expect([fmtDay(at), fmtMonth(at), fmtDate(at), fmtDateTime(at)]).toEqual(["16 Sep", "Sep", "16 Sep 2026", "Wed 16 Sep 2026 18:40"]);
    expect([fmtPrice(4108.05, 2), fmtPrice(1.08432, 5), fmtPrice(-0.4, 1)]).toEqual(["4,108.05", "1.08432", "\u22120.4"]);
  });

  it("gives clean ticks", () => {
    expect(ticks(0, 1, 5)).toEqual([0, 0.2, 0.4, 0.6, 0.8, 1]);
    expect(ticks(3, 3, 5)).toEqual([3]);
    expect(timeTicks(Date.UTC(2025, 10, 15), Date.UTC(2026, 3, 2), 6, "UTC").map((t) => t.text)).toEqual(["Dec", "2026", "Feb", "Mar", "Apr"]);
  });

  it("gives the time axis rising local times, also in the hour that repeats", () => {
    // London clocks go back at 01:00 UTC on 25 October 2026.
    const t = Array.from({ length: 10 }, (_, i) => Date.UTC(2026, 9, 24, 23) + i * 30 * M);
    const x = new Float64Array(10);
    wallClock(t, x, 0, 10, "Europe/London");
    expect(x[0]).toBe(Date.UTC(2026, 9, 25, 0) / 1000);
    expect(x[9]).toBe(Date.UTC(2026, 9, 25, 3, 30) / 1000);
    for (let i = 1; i < 10; i++) expect(x[i]!).toBeGreaterThan(x[i - 1]!);
  });

  it("reads local time across a clock change and falls back to UTC for unknown zones", () => {
    expect(minuteOfDay(Date.UTC(2026, 2, 28, 12), "Europe/London")).toBe(720);
    expect(minuteOfDay(Date.UTC(2026, 2, 30, 12), "Europe/London")).toBe(780);
    expect(zoneName("Nowhere/Land")).toBe("UTC");
    expect(zoneName("America/New_York")).toBe("New York");
  });
});

describe("texts on the chart", () => {
  const plot = { right: 400, height: 300, band: 18 };
  const word = (text: string, x: number, y: number, more: Partial<Word> = {}): Word => ({ text, x, y, align: "center", color: "", rank: 2, ...more });
  const place = (words: Word[], marks: { x: number; y: number }[] = []) => placeWords(words, (t) => t.length * 6, plot, marks).map((p) => [p.word.text, p.left, p.y]);

  it("keeps a text whole at the newest bar", () => {
    // 15 letters, 90 wide: centred on the last bar it would run 45 pixels behind the curtain.
    expect(place([word("Indication down", 398, 100)])).toEqual([["Indication down", 306, 100]]);
    expect(place([word("Indication up", 10, 2)])).toEqual([["Indication up", 4, 8]]);
  });

  it("never sets two texts on each other, and the more important one stays", () => {
    const level = word("Asia high", 394, 100, { align: "right", rank: 3 });
    const wave = word("Invalid above", 330, 104, { align: "left", otherY: 124 });
    // The name of the level steps aside on its own line; a second level there is left out.
    expect(place([level, word("Day open", 394, 103, { align: "right", rank: 3 }), wave])).toEqual([["Invalid above", 318, 104], ["Asia high", 256, 100]]);
    expect(place([word("Trigger above", 200, 100, { align: "left", otherY: 130 })], [{ x: 230, y: 100 }])).toEqual([["Trigger above", 200, 130]]);
  });

  it("leaves out what has scrolled away", () => {
    expect(place([word("Indication up", -5, 100), word("Invalid below", 200, 900), word("Indication up", 420, 100)])).toEqual([]);
  });
});
