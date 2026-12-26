#!/usr/bin/env node
/* Abuses every method of both hosts, the local server and the engine inside the page, and compares their answers.

     node scripts/abuse.mjs                    both hosts, a fixed sample of about 7,000 requests
     node scripts/abuse.mjs --quick            about a minute: a handful of bad values for each method
     node scripts/abuse.mjs --full             every bad value in every field
     node scripts/abuse.mjs --only session.    only methods whose name starts like this
     node scripts/abuse.mjs --accepted         also lists the odd requests that were accepted, to judge by eye

   First every method gets a request that must work. Then each field of that request is left out, or gets the wrong
   type, a huge number, a year of 1 or 9999, a megabyte of text and so on. What must hold every time:
   - an answer within five seconds (SLOW=20000 allows a busy computer more), with status 200 and a readable envelope
   - a refusal is a short sentence for a person, and nothing at all was written
   - after an odd request was accepted, every screen's reading still works
   - both hosts say the same
   Needs target/release/traddy (or TRADDY=path) and the engine from scripts/build-engine.sh (or ENGINE=path), both
   built from the same source, or they differ where the source does. Works in a temporary folder on a free port.
   Takes a few minutes. Exits with 1 when something is wrong. */
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { registerHooks } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

const ROOT = new URL("..", import.meta.url);
const flag = (name) => process.argv.includes(name);
const value = (name) => process.argv[process.argv.indexOf(name) + 1];
const FULL = flag("--full");
const ONLY = flag("--only") ? value("--only") : "";
const PER_METHOD = flag("--quick") ? 6 : 60;
const SLOW = Number(process.env.SLOW ?? 5_000);
const DAY = 86_400_000;
const METHODS = [...readFileSync(new URL("ui/src/api/rpc.gen.ts", ROOT), "utf8").matchAll(/^ {2}"([a-z_.]+)":/gm)].map((m) => m[1]);

// ---- the two hosts --------------------------------------------------------------------------------------------

async function server() {
  const program = process.env.TRADDY ?? new URL("target/release/traddy", ROOT).pathname;
  if (!existsSync(program)) throw new Error(`${program} is missing. Build it with: cargo build --release -p traddy`);
  const folder = mkdtempSync(join(tmpdir(), "traddy-abuse-"));
  const child = spawn(program, ["serve", "--port", "0", "--data", folder], { stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  child.stderr.on("data", (d) => (log += d));
  let said = "";
  child.stdout.on("data", (d) => (said += d));
  const stop = () => {
    child.kill();
    rmSync(folder, { recursive: true, force: true });
  };
  process.on("exit", stop);
  for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => process.exit(1));
  let port;
  const ask = async (body) => {
    const started = performance.now();
    const r = await fetch(`http://127.0.0.1:${port}/api/rpc`, { method: "POST", headers: { "content-type": "application/json", "x-traddy": "1" }, body, signal: AbortSignal.timeout(600_000) });
    return { status: r.status, text: await r.text(), ms: performance.now() - started };
  };
  for (let i = 0; ; i++) {
    port = /:(\d+)$/m.exec(said)?.[1];
    if (port && (await ask('{"method":"settings.get"}').then((r) => r.status === 200, () => false))) break;
    if (i > 300 || child.exitCode !== null) throw new Error(`The server did not start. ${log}`);
    await new Promise((r) => setTimeout(r, 100));
  }
  // SQLite says whether any other connection has saved something since the last look.
  const db = new DatabaseSync(join(folder, "traddy.db"), { readOnly: true });
  let seen = 0;
  const wrote = () => {
    const now = db.prepare("PRAGMA data_version").get().data_version;
    const changed = now !== seen;
    seen = now;
    return changed;
  };
  return { name: "server", ask, wrote, log: () => log, memory: () => Number(/VmRSS:\s+(\d+)/.exec(existsSync(`/proc/${child.pid}/status`) ? readFileSync(`/proc/${child.pid}/status`, "utf8") : "")?.[1] ?? 0) / 1024 };
}

/** The same `EngineHost` that the page's worker runs. Node has no IndexedDB, so it keeps everything in memory. */
async function engine() {
  const file = process.env.ENGINE ?? new URL("ui/src/api/engine/engine.wasm", ROOT);
  if (!existsSync(file)) throw new Error("The engine is missing. Build it with scripts/build-engine.sh");
  registerHooks({
    resolve: (name, context, next) => next(/^\.\.?\/[^.]*$/.test(name) && context.parentURL?.endsWith(".ts") ? `${name}.ts` : name, context),
  });
  const [{ EngineHost }, { Engine }] = await Promise.all(["host.ts", "engine.ts"].map((f) => import(new URL(`ui/src/api/engine/${f}`, ROOT).href)));
  const drain = Engine.prototype.drain;
  let changes = 0;
  let bytes = 0;
  let log = "";
  Engine.prototype.drain = function () {
    const list = drain.call(this);
    changes += list.length;
    bytes = this.memory;
    return list;
  };
  console.error = (...a) => (log += `${a.map(String).join(" ").slice(0, 2_000)}\n`);
  const host = new EngineHost(new WebAssembly.Module(readFileSync(file)), { ready() {}, ownWork() {}, takenOver() {} });
  const ask = async (body) => {
    const started = performance.now();
    let answer = "";
    let ms = 0;
    await host.handle(body, (a) => ((answer = a), (ms = performance.now() - started)));
    return { status: 200, text: answer, ms };
  };
  const wrote = () => {
    const changed = changes > 0;
    changes = 0;
    return changed;
  };
  await ask('{"method":"settings.get"}');
  return { name: "browser engine", ask, wrote, log: () => log, memory: () => bytes / 2 ** 20 };
}

const need = async (host, method, params = {}) => {
  const a = JSON.parse((await host.ask(JSON.stringify({ method, params }))).text);
  if (!a.ok) throw new Error(`${host.name}, ${method}: ${JSON.stringify(a.error)}\nAsked: ${JSON.stringify(params).slice(0, 400)}`);
  return a.result;
};

// ---- a small world, and one good request for every method --------------------------------------------------------

/** Fills an empty Traddy with a little of everything and returns the ids the requests need. */
async function build(host) {
  const ask = (m, p) => need(host, m, p);
  const START = Date.UTC(2026, 0, 5);
  const gold = (await ask("data.generate", { instrument_id: "XAUUSD", seed: 4, days: 60, start: START, name: "Gold" })).meta;
  const yen = (await ask("data.generate", { instrument_id: "USDJPY", seed: 5, days: 10, start: START, name: "Yen" })).meta;
  const spare = (await ask("data.generate", { instrument_id: "US30", seed: 6, days: 5, start: START, name: "Nothing uses this" })).meta;
  const settings = await ask("settings.get");
  const limits = {
    max_trade_loss_micros: 5e9, max_position_qty: 10, max_daily_loss_micros: 2e10, max_drawdown_micros: 5e10, max_leverage: 50, max_open_positions: 5, max_trades_per_day: 50,
    max_spread_ticks: 1_000, max_slippage_ticks: 100, max_quote_age_ms: 600_000, news_blackout_min: 0, allowed_instruments: ["XAUUSD", "USDJPY", "US30"],
  };
  await ask("settings.set", { limits });
  const note = "Read and agreed.";
  for (const c of await ask("library.cards")) if (c.gates_proposals) await ask("library.decide", { id: c.id, approve: true, note });

  const calendar = ["date,time,currency,impact,event,actual,forecast,previous"];
  for (let d = 0; d < 80; d++) calendar.push(`${new Date(START + d * DAY).toISOString().slice(0, 10)},13:30,USD,High,${d % 2 ? "CPI m/m" : "ISM Services PMI"},0.${d % 9}%,0.3%,0.2%`);
  await ask("news.import", { content: calendar.join("\n"), file_name: "calendar.csv", source: "Example", zone: "utc" });
  await ask("news.import_beliefs", { namespace: "Example", text: "## XAU/USD\n- CPI m/m: good news bearish, bad news bullish\n" });

  const session = (await ask("session.create", { name: "Main", kind: "replay", dataset_id: gold.id, config: { ...settings.default_config, companions: [yen.id] } })).meta.id;
  let v = await ask("session.step", { id: session, bars: 600 });
  let pending;
  for (let i = 0; i < 40 && !pending; i++) {
    v = await ask("session.step", { id: session, bars: 500, stop_on: "proposal" });
    pending = v.proposals.find((p) => p.status === "pending");
  }
  const price = v.market.price;
  const order = (key, more) => ({ client_key: key, side: "buy", kind: "market", qty: 0.1, stop_loss: Math.round(price * 0.98), take_profit: Math.round(price * 1.05), setup: "wave", note: "By hand", ...more });
  await ask("session.order", { id: session, order: order("first") });
  await ask("session.order", { id: session, order: order("waiting", { kind: "limit", price: Math.round(price * 0.985), stop_loss: Math.round(price * 0.97) }) });
  v = await ask("session.step", { id: session, bars: 2 });
  const position = v.positions[0].id;
  const waiting = v.orders.find((o) => o.kind === "limit").id;
  const review = await ask("swarm.review", { session_id: session });

  const done = (await ask("session.create", { name: "Closed", kind: "replay", dataset_id: gold.id })).meta.id;
  await ask("session.step", { id: done, bars: 300 });
  for (let i = 0; i < 6; i++) {
    await ask("session.order", { id: done, order: order(`t${i}`, { side: i % 2 ? "buy" : "sell", stop_loss: Math.round(price * (i % 2 ? 0.9 : 1.1)), take_profit: null }) });
    await ask("session.step", { id: done, bars: 45 });
    await ask("session.flatten", { id: done });
    await ask("session.step", { id: done, bars: 5 });
  }
  await ask("session.finish", { id: done });
  const blind = (await ask("session.create", { name: "Blind", kind: "replay", dataset_id: gold.id, config: { ...settings.default_config, blind: true } })).meta.id;
  // As long as it runs, it covers every stored market and most readings are refused.
  await ask("session.finish", { id: blind });
  const other = (await ask("session.create", { name: "Other", kind: "replay", dataset_id: gold.id, config: settings.default_config })).meta.id;
  await ask("session.activate", { id: session });

  const statement = "Ticket,Open Time,Type,Size,Item,Price,S / L,T / P,Close Time,Price,Commission,Taxes,Swap,Profit\n" +
    Array.from({ length: 30 }, (_, i) => `${900 + i},2026.01.${String(6 + (i % 20)).padStart(2, "0")} 1${i % 9}:00:00,${i % 2 ? "buy" : "sell"},0.10,XAUUSD,4000.00,0.00,0.00,2026.01.${String(6 + (i % 20)).padStart(2, "0")} 1${i % 9}:30:00,40${10 + i}.00,0,0,0,${i % 2 ? 100 + 10 * i : -100 - 10 * i}.00`).join("\n");
  await ask("journal.import", { content: statement, file_name: "statement.csv", zone: "utc" });
  const trade = (await ask("journal.list", { session_id: done })).trades[0].id;
  const playbook = (await ask("journal.save_playbook", { id: "", name: "Waves", setup: "wave", rules: ["Wait for the close"], notes: "", updated_at: 0 })).id;
  const picture = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  const attachment = (await ask("journal.attach", { trade_id: trade, name: "entry.png", mime: "image/png", base64: picture })).screenshots[0].id;
  await ask("journal.day_note", { date: "2026-01-06", text: "A calm day." });
  const drill = await ask("coach.start", { kind: "mixed", dataset_id: gold.id, count: 4, seed: 2 });

  const templates = await ask("strategy.templates");
  const spec = templates.find((t) => /breakout/i.test(t.name)) ?? templates[0];
  const strategy = (await ask("strategy.save", { spec })).spec;
  const unused = (await ask("strategy.save", { spec: { ...templates[1], id: "", name: "Unused" } })).spec;
  const config = {
    name: "Breakout", hypothesis: "Strong closes go on.", strategy, dataset_id: gold.id, starting_balance_micros: 1e11, costs: settings.default_config.broker,
    split: { train_pct: 60, validation_pct: 20, holdout_pct: 20, embargo_bars: 10 }, walk_forward: { folds: 2, train_ratio: 0.7, anchored: false }, sweep: [], ablation: false, cost_stress: true, baselines: true,
    monte_carlo: { runs: 100, block: 5 }, seed: 7,
  };
  const experiment = (await ask("research.create", config)).id;
  for (let e = { status: "queued" }; e.status === "queued" || e.status === "running"; ) e = await ask("research.advance", { id: experiment, units: 50 });
  const running = (await ask("research.create", { ...config, name: "Not started" })).id;

  const policy = await ask("accounts.save_policy", {
    id: "", firm: "Example Firm", program: "Two step", stage: "evaluation", terminal: "MT5", policy_url: "https://example.com/rules", verified_at: null, verified_by: null, stale_after_days: 30,
    account_size_micros: 1e11, daily_loss_micros: 5e9, max_loss_micros: 1e10, drawdown_kind: "static", trail_stops_at_start: null, profit_target_micros: 8e9, min_days: 4, consistency_pct: null, max_qty: null,
    news_window_min: 2, overnight: "allowed", weekend: "forbidden", automation: "unknown", remote_orders: "unknown", copy_trading: "forbidden", reset_zone: "new_york", reset_min: 1020, restrictions: [], notes: "", updated_at: 0,
  });
  await ask("accounts.sign_policy", { id: policy.id, name: "Example Trader", confirmed: true });
  const free = (await ask("accounts.save_policy", { ...policy, id: "", program: "No account uses this" })).id;
  const account = await ask("accounts.save", { id: "", alias: "First", policy_id: policy.id, started_at: START, starting_balance_micros: 1e11, note: "" });

  const source = (await ask("library.save_source", { id: "", namespace: "Example", title: "Notes", kind: "notes", status: "located", location: null, document_ids: [], note: "", updated_at: 0 })).id;
  const document = (await ask("library.import", { file_name: "notes.md", content: "# Opening range\n\nWait for a close outside, not a wick.\n\n## Risk\n\nNever move a stop away from price.\n", namespace: "Example" })).id;
  const cards = await ask("library.cards");
  const card = await ask("library.save_card", { ...cards[0], id: "", title: "A rule of my own", namespace: "Example", gates_proposals: false, status: "draft", reviews: [], history: [], tests: [] });
  const idea = (await ask("memory.retain", { bank: "hypotheses", text: "Gold spreads widen after a release.", known_at: START, instrument_id: "XAUUSD", tags: ["news"] })).id;
  const instrument = (await ask("instruments.list")).find((i) => i.id === "XAGUSD");
  const secret = /alerts\/([^/"]+)/.exec(JSON.stringify(await ask("forward.report")))?.[1] ?? "none";
  const clock = v.meta.clock;
  return { gold, yen, spare, settings, limits, session, done, blind, other, price, order, position, waiting, pending: pending?.id ?? "none", review, trade, playbook, picture, attachment, drill, spec, strategy, unused, config, experiment, running, policy, free, account, source, document, card, idea, instrument, secret, clock, statement, calendar: calendar.join("\n"), START, note };
}

const PRICES = Array.from({ length: 12 }, (_, i) => `2026.01.05,0${Math.floor(i / 10)}:${String((i * 5) % 60).padStart(2, "0")},4000.10,4001.20,3999.30,40${"00"}.40,${10 + i}`).slice(0, 12).join("\n");

/** Requests that must succeed. A list of requests is asked in order, each on the untouched world. */
const good = (w) => ({
  "system.kill": [{ engage: true, reason: "Test" }],
  "system.audit": [{}, { kind: "order", text: "gold", before_seq: 40, limit: 5 }],
  "system.restore": [{ json: w.backup }],
  "system.erase": [{ confirm: "ERASE" }],
  "system.bench": [{ units: 1 }],
  "settings.set": [{ theme: "dark", display_zone: "london", limits: w.limits, default_config: w.settings.default_config, reviewer_name: "Me", tour_done: true }],
  "instruments.resolve": [{ query: "gold" }],
  "instruments.save": [{ instrument: w.instrument, confirmed: true }],
  "data.preview": [{ content: PRICES, file_name: "gold.csv" }],
  "data.import": [{ name: "Mine", instrument_id: "XAUUSD", content: PRICES, file_name: "gold.csv", zone: "utc", offset_min: 60, license_note: "Mine" }],
  "data.generate": [{ instrument_id: "XAGUSD", seed: 9, days: 5, start: w.START, name: "Silver" }],
  "data.edit": [{ id: w.spare.id, name: "Dow", license_note: "None" }],
  "data.delete": [{ id: w.spare.id }],
  "data.quality": [{ id: w.gold.id }],
  "data.bars": [{ dataset_id: w.yen.id, tf: "M15", after: w.START, before: w.START + 5 * DAY, limit: 50 }, { dataset_id: w.yen.id, tf: "D1" }],
  "market.state": [{ dataset_id: w.yen.id, at: w.START + 5 * DAY }],
  "market.overlays": [{ dataset_id: w.yen.id, tf: "M15", from: w.START, at: w.START + 5 * DAY }],
  "feed.configure": [{ enabled: false, path: "/tmp/none.csv", instrument_id: "XAUUSD", zone: "utc" }],
  "session.create": [{ name: "New", kind: "replay", dataset_id: w.yen.id, start_at: w.START + 3 * DAY, end_at: w.START + 6 * DAY, config: w.settings.default_config }],
  "session.get": [{ id: w.session }, { id: w.blind }, { id: w.done }],
  "session.activate": [{ id: w.other }],
  "session.step": [{ id: w.session, bars: 5, stop_on: "any_event" }],
  "session.seek": [{ id: w.session, to: w.clock - DAY }, { id: w.session, to: w.clock + DAY }],
  "session.bars": [{ id: w.session, tf: "M5", dataset_id: w.yen.id, after: w.START, before: w.START + 3 * DAY, limit: 20 }, { id: w.blind, tf: "H1" }],
  "session.overlays": [{ id: w.session, tf: "M15", from: w.START }],
  "session.check": [{ id: w.session, order: w.order("check") }],
  "session.size": [{ id: w.session, side: "buy", entry: w.price, stop_loss: Math.round(w.price * 0.98), risk_pct: 0.5 }],
  "session.order": [{ id: w.session, order: w.order("new", { kind: "stop", price: Math.round(w.price * 1.01), expires_bars: 20 }) }],
  "session.cancel": [{ id: w.session, target_id: w.waiting }],
  "session.modify": [{ id: w.session, target_id: w.position, stop_loss: Math.round(w.price * 0.975), take_profit: Math.round(w.price * 1.06) }],
  "session.close": [{ id: w.session, target_id: w.position, qty: 0.05 }],
  "session.flatten": [{ id: w.session }],
  "session.decide": [{ id: w.session, proposal_id: w.pending, approve: false, reason: "Not now" }],
  "session.prove": [{ id: w.done }],
  "session.finish": [{ id: w.other }],
  "session.delete": [{ id: w.done }],
  "forward.ingest": [{ secret: w.secret, body: JSON.stringify({ strategy: "x", symbol: "XAUUSD", side: "buy", price: 4000 }) }],
  "strategy.save": [{ spec: { ...w.strategy, name: "Changed" } }],
  "strategy.delete": [{ id: w.unused.id }],
  "strategy.versions": [{ id: w.strategy.id }],
  "strategy.set_status": [{ id: w.strategy.id, status: "frozen", note: "Done" }],
  "strategy.validate": [{ spec: w.spec }],
  "strategy.describe": [{ spec: w.spec }],
  "strategy.numbers": [{ spec: w.spec }],
  "strategy.diff": [{ before: w.spec, after: { ...w.spec, risk_pct: 1 } }],
  "strategy.from_text": [{ text: "Buy when the 15 minute bar closes above the high of the last 20 bars, stop 1.5 ATR, target 2R" }],
  "strategy.pine": [{ spec: w.spec, instrument_id: "XAUUSD" }],
  "strategy.trace": [{ spec: w.spec, dataset_id: w.yen.id, at: w.START + 5 * DAY }],
  "strategy.signals": [{ spec: w.spec, dataset_id: w.yen.id, costs: w.settings.default_config.broker }],
  "strategy.quick": [{ spec: w.spec, dataset_id: w.yen.id, costs: w.settings.default_config.broker }],
  "research.create": [{ ...w.config, name: "Another" }],
  "research.get": [{ id: w.experiment }],
  "research.advance": [{ id: w.running, units: 1 }],
  "research.cancel": [{ id: w.running }],
  "research.open_holdout": [{ id: w.experiment, reason: "Everything is decided." }],
  "research.reproduce": [{ id: w.experiment }],
  "research.promote": [],
  "research.manifest": [{ id: w.experiment }],
  "news.calendar": [{ from: w.START, to: w.START + 9 * DAY, currencies: ["USD"], min_impact: "medium", text: "cpi", limit: 5, as_of: w.START + 5 * DAY }, {}],
  "news.import": [{ content: "date,time,currency,impact,event,actual,forecast,previous\n2026-05-05,13:30,USD,High,CPI m/m,,0.3%,0.2%", file_name: "more.csv", source: "More", source_url: null, zone: "utc", offset_min: 0 }],
  "news.remove_source": [{ source: "Example" }],
  "news.study": [{ event: "CPI m/m", dataset_id: w.gold.id, exclude_overlaps: true, as_of: w.START + 50 * DAY }],
  "news.beliefs": [{ instrument_id: "XAUUSD" }],
  "news.import_beliefs": [{ text: "## XAU/USD\n- ISM Services PMI: good news bearish, bad news bullish\n", namespace: "Other" }],
  "news.remove_beliefs": [{ namespace: "Example" }],
  "journal.list": [{}, { instruments: ["XAUUSD"], sources: ["paper"], market_sessions: ["london"], setups: ["none"], tags: ["x"], mistakes: ["y"], account_id: "none", session_id: w.done, direction: "long", outcome: "win", from: w.START, to: w.START + 90 * DAY, text: "a", unreviewed: true, playbooks: ["none"] }],
  "journal.report": [{}, { direction: "long", from: w.START }],
  "journal.get": [{ id: w.trade }],
  "journal.update": [{ id: w.trade, patch: { tags: ["calm"], mistakes: ["late"], note: "Fine", rating: 4, setup: "wave", playbook_id: w.playbook, account_id: w.account.id, plan: { entry: 4000, stop: 3990, target: 4020, qty: 0.1, reason: "Close outside" }, reviewed: true } }],
  "journal.delete": [{ ids: [w.trade] }],
  "journal.import": [{ content: w.statement.replaceAll("\n9", "\n8"), file_name: "statement.csv", account_id: w.account.id, zone: "utc", offset_min: 120 }],
  "journal.attach": [{ trade_id: w.trade, name: "exit.png", mime: "image/png", base64: w.picture }],
  "journal.attachment": [{ trade_id: w.trade, attachment_id: w.attachment }],
  "journal.detach": [{ trade_id: w.trade, attachment_id: w.attachment }],
  "journal.save_playbook": [{ id: w.playbook, name: "Waves", setup: "wave", rules: ["Wait"], notes: "x", updated_at: 0 }],
  "journal.delete_playbook": [{ id: w.playbook }],
  "journal.day_note": [{ date: "2026-01-07", text: "Another day." }],
  "journal.replay": [{ id: w.trade }],
  "coach.report": [{}],
  "coach.start": [{ kind: "mixed", dataset_id: w.gold.id, count: 4, seed: 3 }],
  "coach.bars": [{ drill_id: w.drill.id, item_id: w.drill.items[0].id, tf: "M15" }],
  "coach.answer": [{ drill_id: w.drill.id, item_id: w.drill.items[0].id, answer: "wait", elapsed_ms: 900 }],
  "accounts.save_policy": [{ ...w.policy, notes: "Changed" }],
  "accounts.sign_policy": [{ id: w.policy.id, name: "Me", confirmed: true }],
  "accounts.delete_policy": [{ id: w.free }],
  "accounts.save": [{ ...w.account, alias: "Second" }],
  "accounts.delete": [{ id: w.account.id }],
  "accounts.status": [{ id: w.account.id }],
  "accounts.simulate": [{ policy_id: w.policy.id, experiment_id: null, runs: 100, trades_per_day: 2, max_days: 30, seed: 3 }],
  "library.save_source": [{ id: w.source, namespace: "Example", title: "Notes", kind: "notes", status: "missing", location: null, document_ids: [w.document], note: "", updated_at: 0 }],
  "library.delete_source": [{ id: w.source }],
  "library.document": [{ id: w.document }],
  "library.import": [{ file_name: "b.md", content: "# Other\n\nSome text about waves.", namespace: "Example", title: "Other", source_id: w.source }],
  "library.delete_document": [{ id: w.document }],
  "library.search": [{ query: "wick close", namespace: "Example", limit: 5 }],
  "library.save_card": [{ ...w.card, statement: "Something else." }],
  "library.review": [{ id: w.card.id, reviewer: "Me", verdict: "agree", note: "Yes" }],
  "library.decide": [{ id: w.card.id, approve: false, note: "No" }],
  "library.delete_card": [{ id: w.card.id }],
  "library.import_pack": [{ files: [{ name: "a.md", content: "# Rules\n\nWait for the close." }] }],
  "memory.recall": [{ query: "gold spread", banks: ["hypotheses"], as_of: w.START + 30 * DAY, instrument_id: "XAUUSD", market_session: "london", regime: "normal", direction: "long", limit: 5 }],
  "memory.retain": [{ bank: "hypotheses", text: "An idea", known_at: w.START, instrument_id: "XAUUSD", tags: ["a"], source_ref: "me" }],
  "memory.list": [{ bank: "hypotheses", limit: 5 }],
  "memory.decide": [{ id: w.idea, approve: true, note: "Seen often" }],
  "memory.delete": [{ id: w.idea }, { bank: "hypotheses" }],
  "memory.graph": [{ focus: null, limit: 20 }],
  "swarm.review": [{ session_id: w.session }],
  "swarm.history": [{ limit: 5 }],
  "swarm.evaluate": [{ dataset_id: w.gold.id, holdout_pct: 30 }],
  "swarm.set_provider": [],
  "swarm.ask": [],
});

/** Never a success here, but worth abusing. */
const refused = (w) => ({
  "research.promote": [{ id: w.experiment, reason: "Good" }],
  "swarm.set_provider": [{ id: "none", enabled: true }],
  "swarm.ask": [{ provider: "none", review_id: w.review.id }],
  "feed.configure": [{ enabled: true, path: "/tmp/traddy-none.csv", instrument_id: "XAUUSD", zone: "utc" }],
});

// ---- bad values -------------------------------------------------------------------------------------------------

/** Text put into the request as it is, so numbers no parser can hold also arrive. */
const raw = (text) => ({ raw: text });
const LONG = "x".repeat(1 << 20);
const DEEP = raw("[".repeat(20_000) + "]".repeat(20_000));
const YEAR_1 = -62_135_596_800_000;
const YEAR_9999 = 253_402_300_799_999;
const TEXTS = ["", " ", "no-such-id", "NaN", "null", "\u0000", "a\nb", "\u202e\u200bé日本🐻\ud83d", "../../etc/passwd", "'; DROP TABLE docs; --", "<img src=x onerror=alert(1)>", LONG, "é".repeat(200_000)];
const NUMBERS = [0, -1, 1, 0.1, -0.5, 1e-300, 1e9, 1e15, 9007199254740993, raw("9223372036854775807"), raw("-9223372036854775808"), raw("18446744073709551616"), 4294967296, raw("1e308"), raw("1e999"), YEAR_1, YEAR_9999];
const OTHERS = { string: [5, true, [], {}], number: ["5", "NaN", "Infinity", "", true, []], boolean: ["true", 1, "", []], object: ["", 5, [], {}, [[]]], array: ["", 5, {}, [null], [[]]] };

const kind = (v) => (Array.isArray(v) ? "array" : typeof v);

function* places(v, at = []) {
  if (at.length) yield [at, v];
  if (v && typeof v === "object") for (const k of Object.keys(v)) yield* places(v[k], [...at, k]);
}

/** The request as text with the value at `at` replaced, or left out. */
function put(params, at, bad) {
  const mark = "\u0001here\u0001";
  const copy = structuredClone(params);
  let o = copy;
  for (const k of at.slice(0, -1)) o = o[k];
  const last = at.at(-1);
  if (bad === undefined) Array.isArray(o) ? o.splice(Number(last), 1) : delete o[last];
  else o[last] = mark;
  return JSON.stringify(copy).replace(JSON.stringify(mark), () => (bad?.raw ?? JSON.stringify(bad)));
}

function* spoiled(params) {
  for (const [at, v] of places(params)) {
    const k = v === null ? "string" : kind(v);
    const same = k === "string" ? TEXTS : k === "number" ? NUMBERS : k === "array" ? [[], v.length ? Array(5_000).fill(v[0]) : Array(5_000).fill("x")] : k === "boolean" ? [!v] : [];
    for (const bad of [undefined, null, DEEP, ...OTHERS[k], ...same]) {
      const shown = bad === undefined ? "left out" : bad?.raw ? bad.raw.slice(0, 24) : JSON.stringify(bad).slice(0, 40);
      yield { where: at.join("."), what: shown, params: () => put(params, at, bad) };
    }
  }
}

/** The same sample every time: it depends only on the method's name. */
function sample(list, name, n) {
  if (FULL || list.length <= n) return list;
  let seed = [...name].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
  const next = () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32);
  const pool = [...list];
  return Array.from({ length: n }, () => pool.splice(Math.floor(next() * pool.length), 1)[0]);
}

// ---- judging ----------------------------------------------------------------------------------------------------

const problems = new Map();
const accepted = [];
const times = [];
let calls = 0;
const trouble = (what, method, detail) => {
  const key = `${what} | ${method}`;
  if (!problems.has(key)) problems.set(key, []);
  problems.get(key).push(detail);
};

function judge(host, method, label, r, mustWork) {
  calls++;
  times.push([r.ms, `${host.name} ${method} ${label}`]);
  if (r.ms > SLOW) trouble("Slower than 5 seconds", method, `${host.name}: ${Math.round(r.ms)} ms, ${label}`);
  let a;
  try {
    a = JSON.parse(r.text);
  } catch {
    trouble("Not an envelope", method, `${host.name}: status ${r.status}, ${label}: ${r.text.slice(0, 200)}`);
    return null;
  }
  if (r.status !== 200) trouble(`Status ${r.status}`, method, `${host.name}: ${label}: ${r.text.slice(0, 200)}`);
  if (a.ok) return a;
  const { code, message, hint } = a.error ?? {};
  const said = `${host.name}: ${label}: ${code}: ${String(message).slice(0, 220)}`;
  if (mustWork) trouble("A good request was refused", method, said);
  if (code === "internal") trouble("Something broke inside", method, said);
  // The words of a person end as they like.
  const own = /it was already (approved|rejected)\. /.test(message);
  if (typeof message !== "string" || !(own || /[.?!)]$/.test(message)) || !/^[\p{Lu}\p{N}"$(<]/u.test(message)) trouble("Not a sentence", method, said);
  if (`${message}${hint ?? ""}`.length > 700) trouble("A very long refusal", method, `${host.name}: ${label}: ${`${message}${hint ?? ""}`.length} characters`);
  if (/\b(undefined|unwrap|panicked|Some\(|None\b|src\/|i64|f64|u32)\b/.test(`${message}${hint ?? ""}`) && !/not in the expected form/.test(message)) trouble("Programmer's words", method, said);
  return a;
}

/** Fields that may differ between two hosts asked at almost the same time, and why. */
const TIMING = new Set(["elapsed_ms", "age_ms", "p50_us", "p95_us", "p99_us"]);
const HOST = new Set(["host", "storage_note", "storage_ok", "warnings"]);
/** Hashes that cover the time of writing. */
const STAMPED = new Set(["hash", "prev", "head", "sha256", "json", "retrieval_id"]);
let began = Date.now();
function plain(v, key = "") {
  // A memory fades with every moment, so its score differs in the last digits.
  if (typeof v === "number") return v > began - 60_000 && v < Date.now() + 60_000 ? "now" : key === "score" ? v.toFixed(6) : v;
  // Each host has its own audit chain, because the times in it differ.
  if (typeof v === "string") return v.replace(/log that ended with [0-9a-f]+/, "log that ended").replace(/Runs in the [a-z ]+\./, "");
  if (Array.isArray(v)) return v.map((x) => plain(x, key));
  if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).filter(([k]) => !TIMING.has(k) && !HOST.has(k) && !STAMPED.has(k)).map(([k, x]) => [k, plain(x, k)]));
  return v;
}
function difference(a, b, at = "") {
  if (Object.is(a, b)) return null;
  if (a && b && typeof a === "object" && typeof b === "object" && Array.isArray(a) === Array.isArray(b)) {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const d = difference(a[k], b[k], at ? `${at}.${k}` : k);
      if (d) return d;
    }
    return null;
  }
  return `${at}: ${JSON.stringify(a)?.slice(0, 120)} on the server, ${JSON.stringify(b)?.slice(0, 120)} in the page`;
}
/** Only the server can do these. */
const SERVER_ONLY = new Set(["accounts.adapters", "feed.configure", "feed.status", "swarm.ask", "swarm.set_provider", "swarm.providers", "system.latency", "system.backup", "forward.report", "forward.rotate_secret", "forward.ingest"]);

/** What the screens read. If one of these fails after an odd request, that request has broken the program. */
const READS = [
  "system.status", "settings.get", "instruments.list", "data.list", "market.watch", "feed.status", "session.list", "forward.report", "strategy.list", "research.list", "news.calendar", "news.names", "news.beliefs", "journal.list",
  "journal.report", "journal.playbooks", "coach.report", "coach.drills", "coach.scores", "accounts.policies", "accounts.list", "library.sources", "library.documents", "library.cards", "library.coverage", "memory.stats", "memory.list",
  "memory.graph", "memory.export", "swarm.history", "swarm.evaluations", "system.audit", "system.verify_audit",
];
async function healthy(host, method, after) {
  for (const read of READS) {
    const a = judge(host, read, `after ${method}`, await host.ask(JSON.stringify({ method: read, params: {} })), false);
    if (/while a blind session runs/.test(a?.error?.message)) continue;
    if (!a?.ok) return trouble("Reading fails after an odd request", method, `${host.name}: ${read}: ${a?.error?.message?.slice(0, 200)} after ${after}`);
    if (read === "system.verify_audit" && !a.result.ok) trouble("The audit chain is broken", method, `${host.name}: ${a.result.message}`);
    if (read === "session.list") for (const s of a.result) if (!judge(host, "session.get", `after ${method}`, await host.ask(JSON.stringify({ method: "session.get", params: { id: s.id } })), false)?.ok) trouble("A session cannot be opened after an odd request", method, `${host.name}: ${s.id} after ${after}`);
    if (read === "accounts.list") for (const s of a.result) judge(host, "accounts.status", `after ${method}`, await host.ask(JSON.stringify({ method: "accounts.status", params: { id: s.id } })), false);
  }
}

// ---- the run ----------------------------------------------------------------------------------------------------

const hosts = [await server(), await engine()];
let t = performance.now();
const world = await build(hosts[0]);
world.backup = (await need(hosts[0], "system.backup")).json;
const reset = () =>
  Promise.all(
    hosts.map(async (h) => {
      await need(h, "system.restore", { json: world.backup });
      // A file does not release the kill switch.
      if ((await need(h, "system.status")).kill.engaged) await need(h, "system.kill", { engage: false, reason: "The next test begins." });
      h.wrote();
    }),
  );
await reset();
console.log(`Prepared in ${((performance.now() - t) / 1000).toFixed(1)} s. The backup holds ${(world.backup.length / 1e6).toFixed(1)} MB.`);

const requests = good(world);
const extra = refused(world);
for (const m of METHODS) if (!(m in requests)) requests[m] = [{}];
for (const m of Object.keys(requests)) if (!METHODS.includes(m)) throw new Error(`There is no method ${m}.`);

/** Asks both hosts and compares. Returns whether anything was written. */
async function both(method, label, params, mustWork) {
  const body = `{"method":"${method}","params":${params}}`;
  const answers = [];
  let wrote = false;
  for (const h of hosts) {
    const a = judge(h, method, label, await h.ask(body), mustWork && (h === hosts[0] || !SERVER_ONLY.has(method)));
    const changed = h.wrote();
    if (changed && a && !a.ok) trouble("Something was written although the request was refused", method, `${h.name}: ${label}`);
    wrote ||= changed;
    answers.push(a);
  }
  const [a, b] = answers;
  if (a && b && !SERVER_ONLY.has(method)) {
    const d = difference(plain(a), plain(b));
    if (d) trouble("The hosts disagree", method, `${label}: ${d}`);
  }
  if (a?.ok && !mustWork) accepted.push(`${method} ${label}`);
  return wrote;
}

t = performance.now();
for (const method of METHODS.filter((m) => m.startsWith(ONLY))) {
  // The address for alerts belongs to the computer, so a restore does not bring an old one back.
  if (method === "forward.ingest") requests[method][0].secret = /alerts\/([^/"]+)/.exec(JSON.stringify(await need(hosts[0], "forward.report")))[1];
  for (const params of requests[method]) if (await both(method, "a good request", JSON.stringify(params), true)) await reset();
  const list = [...requests[method], ...(extra[method] ?? [])].flatMap((p) => [...spoiled(p)]);
  // A backup inside a request is large, and one bad value for the whole text says it all.
  const odd = [...["null", "[]", '"text"', "7", DEEP.raw].map((p) => ({ where: "params", what: p.slice(0, 20), params: () => p })), ...sample(list, method, PER_METHOD)];
  const since = [];
  for (const { where, what, params } of odd) {
    const before = accepted.length;
    if (await both(method, `${where} = ${what}`, params(), false) && accepted.length > before) since.push(`${where} = ${what}`);
  }
  if (since.length) {
    for (const h of hosts) await healthy(h, method, since.slice(-6).join("; "));
    await reset();
  }
}

// ---- the report -------------------------------------------------------------------------------------------------

for (const [key, list] of problems) {
  console.log(`\n${key} (${list.length})`);
  for (const d of [...new Set(list)].slice(0, FULL ? 40 : 6)) console.log(`   ${d}`);
}
if (flag("--accepted")) console.log(`\nAccepted:\n${accepted.join("\n")}`);
times.sort((a, b) => a[0] - b[0]);
const at = (p) => times[Math.min(times.length - 1, Math.floor(times.length * p))][0].toFixed(1);
console.log(`\n${calls} answers in ${((performance.now() - t) / 1000).toFixed(0)} s. Half within ${at(0.5)} ms, 95 percent within ${at(0.95)} ms, 99 percent within ${at(0.99)} ms.`);
console.log(`Slowest: ${times.slice(-3).reverse().map(([ms, what]) => `${Math.round(ms)} ms ${what}`).join("; ")}`);
for (const h of hosts) {
  console.log(`${h.name}: ${h.memory().toFixed(0)} MB of memory at the end.`);
  if (h.log().includes("panicked")) trouble("The program panicked", h.name, h.log().split("\n").filter((l) => l.includes("panicked")).slice(0, 5).join("\n"));
}
const bad = [...problems.values()].reduce((n, l) => n + l.length, 0);
console.log(bad ? `${bad} findings in ${problems.size} groups.` : `Nothing wrong in ${METHODS.filter((m) => m.startsWith(ONLY)).length} methods.`);
process.exit(bad ? 1 : 0);
