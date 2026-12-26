import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Instrument, RiskLimits } from "@/api";
import { readBackup } from "./backupFile";
import { readColours } from "./colours";
import { formatMicros, lateFrames, refreshNote, refreshRate, summarise } from "./frames";
import { ENGINE_PARTS, INTERFACE_PARTS } from "./licences";
import { ALL_LIMITS, exampleMarket, fillFrom, limitChanges, LIMIT_COUNT, missingLimits, STARTING_POINTS } from "./limits";
import { sectionFrom } from "./sections";
import { entry, TOOLS } from "./toolList";
import { findZones, regionOf, utcOffset } from "./zones";

// Vitest runs from ui/, one level below the repository.
const source = (path: string) => readFileSync(`../${path}`, "utf8");

const none: RiskLimits = {
  max_position_qty: null,
  max_trade_loss_micros: null,
  max_daily_loss_micros: null,
  max_drawdown_micros: null,
  max_leverage: null,
  max_open_positions: null,
  max_trades_per_day: null,
  max_spread_ticks: null,
  max_slippage_ticks: null,
  max_quote_age_ms: null,
  news_blackout_min: null,
  allowed_instruments: [],
  updated_at: null,
};
const BALANCE = 100_000_000_000;

describe("limits", () => {
  it("names the same limits as the engine", () => {
    const engine = source("crates/app/src/status.rs");
    for (const label of missingLimits(none)) expect(engine).toContain(`("${label}", l.`);
    expect(missingLimits(none)).toHaveLength(LIMIT_COUNT);
  });
  it("fills every number from a starting point and leaves the markets to the trader", () => {
    for (const p of STARTING_POINTS) expect(missingLimits({ ...none, ...fillFrom(p, BALANCE) })).toEqual(["Allowed markets"]);
    expect(fillFrom(STARTING_POINTS[1]!, BALANCE).max_trade_loss_micros).toBe(500_000_000);
  });
  it("explains a value with the trader's own balance", () => {
    const spec = ALL_LIMITS.find((x) => x.key === "max_trade_loss_micros")!;
    expect(spec.example(500_000_000, { balance: BALANCE, market: undefined, allowed: [], limits: none })).toContain("0.5% of $100,000 is $500 per trade");
  });
  it("says which allowed markets a spread limit would keep out", () => {
    const market = (id: string, spread: number) => ({ id, symbol: id, typical_spread_ticks: spread, tick_size: 0.01, price_decimals: 2 }) as Instrument;
    const known = [market("6J", 1), market("GC", 2), market("XAUUSD", 25)];
    const spread = ALL_LIMITS.find((x) => x.key === "max_spread_ticks")!;
    const trader = { balance: BALANCE, market: exampleMarket(known, []), allowed: known, limits: none };
    expect(trader.market?.id).toBe("XAUUSD");
    expect(exampleMarket(known, ["GC"])?.id).toBe("GC");
    expect(spread.example(40, trader)).toBe("On XAUUSD 40 ticks are 0.40 in price. Your markets usually have 1 (6J) to 25 (XAUUSD).");
    expect(spread.example(10, trader)).toContain("The usual spread of XAUUSD is wider, so it would rarely trade.");
  });
  it("lists what changes and warns when a limit is taken away", () => {
    const set = { ...none, max_leverage: 5 };
    expect(limitChanges(set, set)).toEqual([]);
    expect(limitChanges(none, set)).toEqual([{ label: "Leverage", from: "not set", to: "5 times", warning: undefined }]);
    expect(limitChanges(set, none)[0]?.warning).toBe("rejects every order");
  });
});

describe("time zones", () => {
  it("finds a zone by city, by region and by exchange", () => {
    expect(findZones("new yo")[0]).toBe("America/New_York");
    expect(findZones("cme")).toEqual(["America/Chicago"]);
    expect(findZones("zzzz")).toEqual([]);
    expect(regionOf("America/Argentina/Buenos_Aires")).toBe("America, Argentina");
    expect(regionOf("UTC")).toBe("");
  });
  it("follows summer time and half hours", () => {
    expect(utcOffset("Europe/Paris", Date.UTC(2026, 0, 5))).toBe("UTC+01:00");
    expect(utcOffset("Europe/Paris", Date.UTC(2026, 6, 5))).toBe("UTC+02:00");
    expect(utcOffset("Asia/Kolkata", Date.UTC(2026, 0, 5))).toBe("UTC+05:30");
    expect(utcOffset("UTC", 0)).toBe("UTC");
  });
});

describe("chart colours", () => {
  it("keeps only the settings the chart uses, in a form that reads back the same", () => {
    const r = readColours('{"mainSeriesProperties":{"candleStyle":{"upColor":"#112233"}},"account":"private"}');
    if (r.kind !== "good") throw new Error(r.kind);
    expect(r.keep).not.toContain("private");
    const again = readColours(r.keep);
    expect(again.kind === "good" && again.profile).toEqual(r.profile);
  });
  it("says what is wrong", () => {
    expect(readColours(" ").kind).toBe("none");
    expect(readColours("{").kind).toBe("bad");
    expect(readColours('{"a":1}').kind).toBe("bad");
  });
});

describe("backup files", () => {
  it("counts what is inside", () => {
    const text = JSON.stringify({ kind: "traddy-backup", format: 1, version: "0.1.0", created_at: 5, sha256: "", content: { documents: { datasets: { a: 1, b: 2 }, trades: { t: 1 } }, blobs: {}, audit: [1, 2, 3] } });
    expect(readBackup(text)).toEqual({ summary: { createdAt: 5, version: "0.1.0", markets: 2, trades: 1, audit: 3, size: text.length } });
  });
  it("refuses anything else", () => {
    for (const text of ["", "{", "[]", "null", '{"format":1}']) expect(readBackup(text)).toHaveProperty("problem");
  });
});

describe("frames", () => {
  it("turns gaps into a rate and says nothing about too few", () => {
    expect(summarise([16, 16])).toBeNull();
    const f = summarise([...Array<number>(59).fill(16), 48])!;
    expect(f.typical).toBe(16);
    expect(f.longest).toBe(48);
    expect(f.rate).toBeCloseTo(60_000 / (59 * 16 + 48), 6);
    // A busy computer that shows every second or third frame still has a display of 60.
    expect(1000 / summarise([...Array<number>(8).fill(16.7), ...Array<number>(30).fill(50)])!.refresh).toBeCloseTo(59.9, 1);
    expect(lateFrames([16, 25, 48], 16)).toBe(2);
  });
  it("reports the display as it is", () => {
    expect(refreshNote(59.94)).toContain("60 times a second, so 240 cannot be shown here");
    expect(refreshNote(240)).not.toContain("cannot");
    const run = (gap: number) => summarise(Array<number>(30).fill(gap))!;
    expect(refreshRate(run(100), run(16.7))).toBeCloseTo(59.9, 1);
    // Ten frames a second is a busy computer, not a display.
    expect(refreshRate(run(100), run(120))).toBeNull();
    expect(refreshNote(null)).toContain("too busy");
    expect([formatMicros(0.84), formatMicros(812), formatMicros(2100)]).toEqual(["0.84 µs", "812 µs", "2.10 ms"]);
  });
});

describe("lists that must match the rest of the repository", () => {
  it("has the tools the server offers, in the same order", () => {
    const names = [...source("crates/server/src/tools.rs").matchAll(/^\s+name: "(\w+)",\n\s+title: "[^"]+",\n\s+writes: (true|false)/gm)];
    expect(TOOLS.map((t) => [t.name, String(t.writes ?? false)])).toEqual(names.map((m) => [m[1], m[2]]));
  });
  it("give an agent the whole path of the program, whatever is in it", () => {
    for (const program of ["/home/a b/Traddy/target/release/traddy", 'C:\\Traddy\\"x"\\traddy.exe'])
      expect(JSON.parse(entry(program))).toEqual({ mcpServers: { traddy: { command: program, args: ["mcp"] } } });
    // The page takes the path from the server's health answer.
    expect(source("crates/server/src/http.rs")).toContain('"program": program');
    expect(source("ui/src/workspaces/preferences/Tools.tsx")).toContain("entry(program)");
  });
  it("names the versions that are shipped", () => {
    for (const p of INTERFACE_PARTS) expect([p.name, JSON.parse(readFileSync(`node_modules/${p.name}/package.json`, "utf8")).version]).toEqual([p.name, p.version]);
    const lock = source("Cargo.lock");
    for (const p of ENGINE_PARTS) if (p.name !== "SQLite") expect(lock).toContain(`name = "${p.name}"\nversion = "${p.version}"`);
  });
  it("carries the licence text of every part, which scripts/licences.mjs collects", () => {
    const texts = readFileSync("public/licences.txt", "utf8");
    for (const p of [...INTERFACE_PARTS, ...ENGINE_PARTS]) expect(texts).toContain(`${p.name} ${p.version} (${p.licence}) ${p.link}\n`);
    expect(texts.length).toBeGreaterThan(50_000);
  });
  it("shows the same parts and licences as THIRD_PARTY.md, which is written from cargo and npm", () => {
    const section = (title: string) => source("docs/research/THIRD_PARTY.md").split(`## ${title}\n`)[1]!.split(/\n## |\nA program built/)[0]!;
    const listed = (title: string) => [...section(title).matchAll(/^\| (\S+) \| ([\d.]+) \| ([^|]+) \|/gm)].map((m) => [m[1], m[2], m[3]!.replace("/Apache", " OR Apache")]);
    const shown = (parts: typeof ENGINE_PARTS) => parts.map((p) => [p.name, p.version, p.licence]).sort();
    expect(shown(ENGINE_PARTS)).toEqual(listed("Shipped in the engine").sort());
    expect(shown(INTERFACE_PARTS)).toEqual(listed("Shipped in the interface").sort());
  });
});

it("opens a section by its id or by a word that means it", () => {
  expect([sectionFrom("limits"), sectionFrom("backup"), sectionFrom("nonsense"), sectionFrom(undefined)]).toEqual(["limits", "data", null, null]);
});
