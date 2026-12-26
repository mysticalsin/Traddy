import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiError } from "../types/ApiError";
import type { Method, RpcMap } from "../rpc.gen";
import { Engine, EngineStopped, type Saved } from "./engine";
import { EngineHost } from "./host";

/* Runs the real engine when scripts/build-engine.sh has built it. Node has no IndexedDB, so these tests also cover a
   browser that refuses storage. The disk itself is tested in a real browser. */

const FILE = new URL("./engine.wasm", import.meta.url);
const NOW = Date.UTC(2026, 0, 15, 14, 30);
const EMPTY: Saved = { docs: [], audit: [], blobs: [] };

const envelope = <M extends Method>(method: M, params: RpcMap[M]["params"]) => JSON.stringify({ method, params });
type Answer<M extends Method> = { ok: true; result: RpcMap[M]["result"] } | { ok: false; error: ApiError };
const quiet = () => vi.spyOn(console, "error").mockImplementation(() => undefined);

vi.setConfig({ testTimeout: 300_000 });
afterEach(() => vi.restoreAllMocks());

/** The smallest module with the engine's exports, where every call aborts. */
function brokenModule(): WebAssembly.Module {
  const text = (s: string) => [s.length, ...new TextEncoder().encode(s)];
  const section = (id: number, body: number[]) => [id, body.length, ...body];
  const [open, call] = ["traddy_open", "traddy_call"].map(text) as [number[], number[]];
  const alloc = text("traddy_alloc");
  const memory = text("memory");
  return new WebAssembly.Module(
    new Uint8Array([
      0, 0x61, 0x73, 0x6d, 1, 0, 0, 0,
      // alloc(i32) -> i32, open(i32, i32) -> i32, call(f64, i32, i32) -> i64
      ...section(1, [3, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 2, 0x7f, 0x7f, 1, 0x7f, 0x60, 3, 0x7c, 0x7f, 0x7f, 1, 0x7e]),
      ...section(3, [3, 0, 1, 2]),
      ...section(5, [1, 0, 1]),
      ...section(7, [4, ...memory, 2, 0, ...alloc, 0, 0, ...open, 0, 1, ...call, 0, 2]),
      // alloc gives address 8, open says yes, call hits `unreachable`.
      ...section(10, [3, 4, 0, 0x41, 8, 0x0b, 4, 0, 0x41, 1, 0x0b, 3, 0, 0x00, 0x0b]),
    ]),
  );
}

describe("a module that aborts", () => {
  it("is reported once and never used again", async () => {
    const e = await Engine.start(brokenModule(), EMPTY);
    expect(() => e.call(NOW, "{}")).toThrow(EngineStopped);
    expect(() => e.call(NOW, "{}")).toThrow("already stopped");
  });

  it("answers in the normal envelope and starts afresh for each request", async () => {
    quiet();
    const start = vi.spyOn(Engine, "start");
    const host = new EngineHost(brokenModule(), { ready: () => undefined, ownWork: () => undefined, takenOver: () => undefined });
    const answers: string[] = [];
    await Promise.all([1, 2].map(() => host.handle("{}", (a) => answers.push(a))));
    expect(answers.map((a) => (JSON.parse(a) as { error: ApiError }).error.code)).toEqual(["internal", "internal"]);
    expect(start).toHaveBeenCalledTimes(2);
  });
});

describe.skipIf(!existsSync(FILE))("the built engine", () => {
  const module = existsSync(FILE) ? new WebAssembly.Module(readFileSync(FILE)) : (null as never);

  /** Asks an engine and keeps what it wants saved, like the page does. */
  function keeper(engine: Engine, saved: Saved, bytes: Map<string, Uint8Array>) {
    return <M extends Method>(method: M, params: RpcMap[M]["params"], now = NOW): Answer<M> => {
      let a = engine.call(now, envelope(method, params));
      while (typeof a !== "string") {
        for (const key of a.needs) engine.giveBlob(key, bytes.get(key) ?? null);
        a = engine.call(now, envelope(method, params));
      }
      for (const c of engine.drain()) {
        if (c.op === "put" || c.op === "delete") saved.docs = saved.docs.filter(([k, id]) => k !== c.collection || id !== c.id);
        if (c.op === "put") saved.docs.push([c.collection, c.id, c.json]);
        if (c.op === "audit") saved.audit.push(c.json);
        const blob = c.op === "put_blob" ? engine.blob(c.key) : null;
        if (c.op === "put_blob" && blob) bytes.set(c.key, blob);
      }
      return JSON.parse(a) as Answer<M>;
    };
  }
  const result = <T,>(a: { ok: true; result: T } | { ok: false; error: ApiError }): T => {
    if (!a.ok) throw new Error(a.error.message);
    return a.result;
  };

  it("imports nothing from the page", () => {
    expect(WebAssembly.Module.imports(module)).toEqual([]);
  });

  it("answers nonsense with an error instead of stopping", async () => {
    const e = await Engine.start(module, EMPTY);
    for (const text of ["", "null", "{", '{"method":7}', '{"method":"no.such"}', "\u0000\ud83d\ude00", "[".repeat(100_000)]) {
      expect(JSON.parse(e.call(NOW, text) as string)).toMatchObject({ ok: false });
    }
    expect(JSON.parse(e.call(Number.NaN, envelope("settings.get", {})) as string)).toMatchObject({ ok: true });
  });

  it("carries on from what was saved, reading bars only when they are needed", async () => {
    const saved: Saved = { docs: [], audit: [], blobs: [] };
    const bytes = new Map<string, Uint8Array>();
    const ask = keeper(await Engine.start(module, EMPTY), saved, bytes);
    const sample = result(ask("system.load_sample", {}));
    const id = sample.datasets[0]?.id ?? "";
    const before = result(ask("data.bars", { dataset_id: id, tf: "M5" }));

    const engine = await Engine.start(module, { ...saved, blobs: [...bytes.keys()] });
    expect(engine.call(NOW, envelope("data.bars", { dataset_id: id, tf: "M5" }))).toEqual({ needs: [`bars/${id}`] });
    const again = keeper(engine, saved, bytes);
    expect(result(again("data.bars", { dataset_id: id, tf: "M5" }))).toEqual(before);
    expect(result(again("data.list", {}))).toHaveLength(sample.datasets.length);
    expect(result(again("system.verify_audit", {}))).toMatchObject({ ok: true, checked: saved.audit.length });
  });

  it("restarts after an abort with everything saved before it, and says that storage is refused", async () => {
    quiet();
    const host = new EngineHost(module, { ready: () => undefined, ownWork: () => undefined, takenOver: () => undefined });
    const ask = async <M extends Method>(method: M, params: RpcMap[M]["params"]) => {
      let answer = "";
      await host.handle(envelope(method, params), (a) => (answer = a));
      return JSON.parse(answer) as Answer<M>;
    };
    expect(result(await ask("settings.set", { reviewer_name: "Desk one" })).reviewer_name).toBe("Desk one");
    vi.spyOn(Engine.prototype, "call").mockImplementationOnce(() => {
      throw new EngineStopped("test");
    });
    expect(await ask("settings.set", { reviewer_name: "Never saved" })).toMatchObject({ ok: false, error: { code: "internal" } });
    expect(result(await ask("settings.get", {})).reviewer_name).toBe("Desk one");
    expect(result(await ask("system.verify_audit", {})).ok).toBe(true);
    expect(result(await ask("system.status", {}))).toMatchObject({ storage_ok: false, storage_note: expect.stringContaining("does not let Traddy keep data") });
  });

  it("does not grow over 2,000 calls", async () => {
    const e = await Engine.start(module, EMPTY);
    const requests = [envelope("system.status", {}), envelope("instruments.list", {}), envelope("library.cards", {}), envelope("settings.set", { tour_done: true })];
    const run = (n: number) => {
      for (let i = 0; i < n; i++) {
        e.call(NOW + i, requests[i % requests.length] ?? "");
        e.drain();
      }
    };
    run(400);
    const settled = e.memory;
    run(1_600);
    // The audit log grows by one short entry for each change; anything beyond that would be a leak.
    expect(e.memory - settled).toBeLessThan(4 * 1024 * 1024);
  });

  // `scripts/build-engine.sh --check` builds the native program and names it here.
  it.skipIf(!process.env.TRADDY_NATIVE)("gives the same bytes as the native build", async () => {
    // The page's engine goes first and decides what to ask next; the native one then gets the very same requests.
    const e = await Engine.start(module, EMPTY);
    const asked: string[] = [];
    const ours: string[] = [];
    workday((method, params) => {
      const request = JSON.stringify({ method, params });
      const answer = e.call(NOW + asked.length, request) as string;
      asked.push(request);
      ours.push(answer, JSON.stringify(e.drain()));
      return result(JSON.parse(answer) as Answer<typeof method>);
    });
    const native = spawnSync(process.env.TRADDY_NATIVE ?? "", { input: asked.map((r, i) => `${NOW + i} ${r}\n`).join(""), encoding: "utf8", maxBuffer: 1 << 30 });
    expect(native.status, native.stderr).toBe(0);
    const theirs = native.stdout.split("\n");
    const differences = asked.flatMap((r, i) => {
      const drained = JSON.stringify(JSON.parse(theirs[2 * i + 1] ?? "[]"));
      return [firstDifference(ours[2 * i] ?? "", theirs[2 * i] ?? ""), firstDifference(ours[2 * i + 1] ?? "", drained)].flatMap((d) => (d ? [`${r.slice(0, 90)}: ${d}`] : []));
    });
    expect(differences).toEqual([]);
  });
});

function firstDifference(a: string, b: string): string | null {
  if (a === b) return null;
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  const near = (t: string) => t.slice(Math.max(0, i - 60), i + 40);
  return `at ${i}: ${near(a)} in WebAssembly, ${near(b)} natively`;
}

type Ask = <M extends Method>(method: M, params: RpcMap[M]["params"]) => RpcMap[M]["result"];

/** One session from its start to its end, with everything that can trade switched on and one step back in the middle. */
function wholeSession(ask: Ask, dataset: string, companion: string): void {
  const { instrument_id } = ask("data.quality", { id: dataset }) && (ask("data.list", {}).find((d) => d.id === dataset) ?? { instrument_id: "" });
  const limits = { max_position_qty: 50, max_trade_loss_micros: 5e9, max_daily_loss_micros: 5e10, max_drawdown_micros: 9e10, max_leverage: 50, max_open_positions: 5 };
  ask("settings.set", { limits: { ...limits, max_trades_per_day: 50, max_spread_ticks: 200, max_slippage_ticks: 50, max_quote_age_ms: 180_000, news_blackout_min: 5, allowed_instruments: [instrument_id], updated_at: null } });
  for (const c of ask("library.cards", {})) ask("library.decide", { id: c.id, approve: true, note: "Checked for this comparison." });
  const config = { ...ask("settings.get", {}).default_config, auto_paper: true, companions: [companion] };
  let view = ask("session.create", { kind: "replay", dataset_id: dataset, config });
  const { id, start_at, bars_total } = view.meta;
  const step = () => (view = ask("session.step", { id, bars: 5_000 }));
  step();
  step();
  ask("session.seek", { id, to: start_at + 2 * 86_400_000 });
  do step();
  while (view.meta.bars_done < (bars_total ?? 0));
  if (view.trades.length < 3) throw new Error("The session hardly traded, so it compares little.");
  if (!ask("session.prove", { id }).equal) throw new Error("A second run of the session gave another state.");
  ask("session.finish", { id });
  ask("journal.list", {});
}

/** Touches every engine: generated markets, signals, a replay, an experiment, and a backup of everything they stored. */
function workday(ask: Ask): void {
  const { datasets } = ask("system.load_sample", {});
  ask("market.watch", {});
  for (const d of datasets) {
    ask("data.bars", { dataset_id: d.id, tf: "M15" });
    ask("market.state", { dataset_id: d.id });
    ask("data.quality", { id: d.id });
  }
  const data = datasets[0];
  const spec = ask("strategy.templates", {})[0];
  if (!data || !spec) throw new Error("The sample is empty.");
  ask("strategy.quick", { spec, dataset_id: data.id });
  const session = ask("session.create", { kind: "replay", dataset_id: data.id });
  const { id } = session.meta;
  for (let i = 0; i < 5; i++) ask("session.step", { id, bars: 60 });
  ask("session.prove", { id });
  wholeSession(ask, data.id, datasets[1]?.id ?? "");
  // Statistics print all their digits, so they show a difference that prices, rounded to ticks, would hide.
  let experiment = ask("research.create", {
    name: "Parity",
    hypothesis: "Both builds count alike.",
    strategy: spec,
    dataset_id: data.id,
    starting_balance_micros: 100_000_000_000,
    costs: ask("settings.get", {}).default_config.broker,
    split: { train_pct: 60, validation_pct: 20, holdout_pct: 20, embargo_bars: 10 },
    sweep: [],
    ablation: true,
    cost_stress: true,
    baselines: true,
    monte_carlo: { runs: 200, block: 5 },
    seed: 7,
  });
  for (let i = 0; i < 200 && (experiment.status === "queued" || experiment.status === "running"); i++) experiment = ask("research.advance", { id: experiment.id, units: 5 });
  if (experiment.status !== "done") throw new Error(`The experiment is ${experiment.status}.`);
  for (let i = 0; i < 12; i++) ask("memory.retain", { bank: "wave_examples", text: `London sweep number ${i} ${i % 3 ? "held above" : "failed below"} the range`, known_at: NOW - i * 86_400_000 });
  ask("memory.recall", { query: "london sweep held" });
  ask("swarm.evaluate", { dataset_id: data.id });
  ask("journal.report", {});
  ask("system.backup", {});
}
