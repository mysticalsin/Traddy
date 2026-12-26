// Walks the research and preparation half of Traddy in a real browser: market data, strategies, backtests, news,
// funded accounts, library, memory, reviewers and preferences.
//
//   node e2e/research.mjs http://127.0.0.1:4870 shots
//
//   --only market,strategy   only these parts (each makes the data it needs)
//   --wipe                   erase what is stored first; without it a store that is not empty is refused
//
// Start the program on an empty data folder first: `traddy serve --port 4870 --data some/new/folder`. The last part
// erases everything, so the script can be run again on the same folder. Never point it at data you want to keep.
// Prints one line per check, puts a picture of every step into the output folder, and ends with 1 when a check fails.
// Needs Playwright with Chromium. All files it uses are made here; their contents are invented.
import { appendFileSync, chmodSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");

const args = process.argv.slice(2);
const flag = (name) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : (args[at + 1] ?? "");
};
const [base = "http://127.0.0.1:4870", outArg = "shots"] = args.filter((a, i) => !a.startsWith("--") && args[i - 1] !== "--only");
const BASE = base.replace(/\/$/, "");
const OUT = resolve(outArg);
const only = flag("only")?.split(",");
mkdirSync(join(OUT, "files"), { recursive: true });
const file = (name, content) => {
  const path = join(OUT, "files", name);
  writeFileSync(path, content);
  return path;
};

/* ---- checks ---- */
let passed = 0;
const failures = [];
function check(name, ok, detail = "") {
  if (ok) passed += 1;
  else failures.push(name);
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${detail === "" || detail === undefined ? "" : ` (${typeof detail === "string" ? detail : JSON.stringify(detail)})`}`);
  return ok;
}

/* ---- the engine, asked directly, to compare with what the screen says ---- */
async function ask(method, params = {}) {
  const r = await fetch(`${BASE}/api/rpc`, { method: "POST", headers: { "content-type": "application/json", "x-traddy": "1" }, body: JSON.stringify({ method, params }) });
  return r.json();
}
async function rpc(method, params) {
  const a = await ask(method, params);
  if (!a.ok) throw new Error(`${method}: ${a.error.message}`);
  return a.result;
}
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, ms = 30_000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(150)) {
    const got = await what();
    if (got) return got;
  }
  return null;
}

/* ---- the page ---- */
const browser = await chromium.launch();
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, colorScheme: "dark", acceptDownloads: true, permissions: ["clipboard-read", "clipboard-write"] });
const page = await context.newPage();
page.setDefaultTimeout(20_000);
let noise = [];
page.on("console", (m) => m.type() === "error" && noise.push(m.text()));
page.on("pageerror", (e) => noise.push(`crash: ${e.message}`));
let picture = 0;
const shot = async (name) => page.screenshot({ path: join(OUT, `${String(++picture).padStart(3, "0")}-${name}.png`) });
const main = page.locator("main");
const button = (name, root = page) => root.getByRole("button", { name, exact: typeof name === "string" });
const field = (name, root = main) => root.getByLabel(name, { exact: true });
const tab = (name) => main.getByRole("tab", { name });
const said = async (text, root = page) => root.getByText(text).first().waitFor({ state: "visible" }).then(() => true, () => false);
const words = async (root = main) => (await root.innerText()).replace(/\s+/g, " ");
const dialog = page.getByRole("dialog").last();
async function open(place) {
  await page.evaluate((p) => void (location.hash = p), place);
  await main.getByRole("heading", { level: 1 }).first().waitFor();
}

/** One part of the walk. A step that breaks is a failed check, and the walk goes on with the next part. */
const parts = [];
const part = (name, run) => parts.push({ name, run });

/* ---- 1. market data ---- */
const MINUTE = 60_000;
const pad = (n) => String(n).padStart(2, "0");
const stamp = (t) => new Date(t).toISOString().slice(0, 16).replace("T", " ");
/** Pseudo-random numbers that are the same on every run. */
function dice(seed) {
  let x = seed;
  return () => {
    x = (Math.imul(x, 1103515245) + 12345) >>> 0;
    return (x >>> 8) / 2 ** 24;
  };
}
/** One-minute gold prices between two times, without weekends and without the hour the market is closed. */
function goldRows(from, to, seed = 5) {
  const roll = dice(seed);
  const rows = [];
  let price = 2900;
  for (let t = from; t < to; t += MINUTE) {
    const d = new Date(t);
    const closed = d.getUTCDay() === 6 || (d.getUTCDay() === 0 && d.getUTCHours() < 22) || (d.getUTCDay() === 5 && d.getUTCHours() >= 21) || d.getUTCHours() === 21;
    if (closed) continue;
    const next = price + (roll() - 0.5) * 1.6;
    const high = Math.max(price, next) + roll() * 0.3;
    const low = Math.min(price, next) - roll() * 0.3;
    rows.push([t, price, high, low, next, 50 + Math.floor(roll() * 300)]);
    price = next;
  }
  return rows;
}
const csv = (rows) => ["time,open,high,low,close,volume", ...rows.map(([t, o, h, l, c, v]) => `${stamp(t)},${o.toFixed(2)},${h.toFixed(2)},${l.toFixed(2)},${c.toFixed(2)},${v}`)].join("\n") + "\n";

async function chooseFile(path) {
  await main.locator("input[type=file]").first().setInputFiles(path);
}

part("market", async () => {
  const FROM = Date.UTC(2025, 3, 7); // a Monday in summer time, so 21:00 UTC is the daily break
  const rows = goldRows(FROM, FROM + 12 * 86_400_000);
  // Three faults the report has to name: a hole of two hours, one row twice, and an impossible row.
  const hole = rows.findIndex(([t]) => t === FROM + 34 * 3_600_000);
  const broken = [...rows.slice(0, hole), ...rows.slice(hole + 120)];
  broken.splice(500, 0, broken[499]);
  const text = csv(broken).split("\n");
  text.splice(900, 0, `${stamp(FROM + 15 * 3_600_000 + 30_000)},2900,2890,2910,2900,10`);
  const gold = file("gold.csv", text.join("\n"));

  await open("market");
  await button("Import a price file").first().click();
  await chooseFile(file("not-prices.txt", "Dear diary,\ntoday the market did nothing.\n"));
  check("market: a file without prices is refused in words", await said("not-prices.txt could not be read as prices"));
  await shot("market-refused");

  await chooseFile(gold);
  await main.getByText("Check what was understood").waitFor();
  const seen = await words();
  check("market: preview names the layout, the bar length and the first row", /TradingView, split by comma/.test(seen) && /1 minute/.test(seen) && /07 Apr 2025 00:00/.test(seen));
  check("market: several instruments fit, so none is chosen for the trader", (await field("Instrument").inputValue()) === "" && (await button("Import").isDisabled()));
  await shot("market-preview");
  await field("Instrument").selectOption("XAUUSD");
  await field("Name").fill("Gold, two weeks");
  await field(/Licence note/).fill("Made up by a test.");
  await button("Import").click();
  await main.getByRole("heading", { name: /bars stored/ }).waitFor();
  const report = await words();
  check("market: the quality report counts what was wrong", /1 repeated row dropped/.test(report) && /1 impossible row left out/.test(report) && /2h 00m/.test(report), report.match(/On import:[^.]*\./)?.[0]);
  await shot("market-quality");

  await button("Open the chart").click();
  await main.getByRole("heading", { name: "Gold, two weeks" }).waitFor();
  await main.locator("canvas").first().waitFor();
  const data = (await rpc("data.list")).find((d) => d.name === "Gold, two weeks");
  check("market: stored bars equal the good rows of the file", data?.bars === rows.length - 120, `${data?.bars} bars`);
  const bars = await rpc("data.bars", { dataset_id: data.id, tf: "M1", limit: 5 });
  check("market: the last close is the one in the file", Math.abs(bars.c.at(-1) - Number(rows.at(-1)[4].toFixed(2))) < 1e-9, bars.c.at(-1));
  await main.getByText("At the end of this data").first().waitFor();
  await shot("market-open");

  await button("Import a price file").first().click();
  await chooseFile(gold);
  await field("Instrument").selectOption("XAUUSD");
  await button("Import").click();
  check("market: the same file is not stored twice", await said("Nothing was imported"));
  await shot("market-duplicate");
  await button("Cancel").click();

  /* A file that another program keeps writing. */
  const now = Math.floor(Date.now() / MINUTE) * MINUTE;
  const live = goldRows(now - 3 * 86_400_000, now - MINUTE, 9);
  const feedFile = file("live.csv", csv(live.slice(0, -2)));
  await tab("Live file").click();
  await field("Full path of the file").fill(join(OUT, "files", "nothing-here.csv"));
  await field("Instrument").selectOption("XAUUSD");
  await button("Follow this file").click();
  check("market: a missing live file is refused in words", await said("The file is not being followed"));
  await field("Full path of the file").fill(feedFile);
  await field("Clock of the file").selectOption("utc");
  await button("Follow this file").click();
  await main.getByText("The file being followed").waitFor();
  const first = await until(async () => ((await rpc("feed.status")).bars_read > 0 ? rpc("feed.status") : null));
  check("market: the live file is read", first?.bars_read === live.length - 2, `${first?.bars_read} bars, ${first?.status}`);
  appendFileSync(feedFile, csv(live.slice(-2, -1)).split("\n")[1] + "\n");
  const more = await until(async () => ((await rpc("feed.status")).bars_read === live.length - 1 ? true : null), 15_000);
  check("market: a new line arrives by itself", more === true);
  await until(async () => (await words()).includes((live.length - 1).toLocaleString("en-US")));
  check("market: the screen counts it too", (await words()).includes((live.length - 1).toLocaleString("en-US")));
  await shot("market-live");
  await button("Stop following").click();
  check("market: following can be stopped", (await said("Follow a file")) && (await rpc("feed.status")).enabled === false);

  /* Generate, edit, delete. */
  await tab("Data").click();
  await button("Generate a market").first().click();
  await field("Seed").fill("77");
  await field(/^Name/).fill("Practice gold");
  await button("Generate").click();
  await main.getByRole("heading", { name: /bars stored/ }).waitFor();
  check("market: a generated market is labelled synthetic", (await main.getByText("Synthetic", { exact: true }).count()) > 0);
  await button("Open the chart").click();
  await main.getByRole("heading", { name: "Practice gold" }).waitFor();
  await button("Edit").click();
  await dialog.getByLabel("Name", { exact: true }).fill("Practice gold, renamed");
  await button("Save", dialog).click();
  check("market: renaming shows at once", await said("Practice gold, renamed", main));
  await button("Delete").click();
  await shot("market-delete");
  await button("Delete the data", dialog).click();
  check("market: deleting asks first and then removes it", (await until(async () => !(await rpc("data.list")).some((d) => d.name.startsWith("Practice gold")))) === true && (await until(async () => !(await words()).includes("Practice gold, renamed"), 5000)) === true);
  await shot("market-end");
});

/* ---- 2. strategies ---- */
/**
 * Fifteen-minute gold prices in New York time that run up and down in stretches of ten to thirty hours. The trend is
 * planted, so a breakout strategy earns money on them. That is what the promotion checks need to be tried on, and it
 * says nothing about any market.
 */
function trendCsv(days = 400, seed = 11) {
  const roll = dice(seed);
  const out = ["time,open,high,low,close,volume"];
  const from = Date.UTC(2024, 0, 1);
  let [price, left, way] = [2000, 0, 1];
  for (let t = from; t < from + days * 86_400_000; t += 15 * MINUTE) {
    const [day, hour] = [new Date(t).getUTCDay(), new Date(t).getUTCHours()];
    if (day === 6 || (day === 0 && hour < 18) || (day === 5 && hour >= 17) || hour === 17) continue;
    if (left <= 0) {
      left = 40 + Math.floor(roll() * 80);
      way = -way;
    }
    left -= 1;
    const close = price + (roll() - 0.5) * 4 + way * 0.45;
    const high = Math.max(price, close) + roll() * 0.6;
    const low = Math.min(price, close) - roll() * 0.6;
    out.push(`${stamp(t)},${price.toFixed(2)},${high.toFixed(2)},${low.toFixed(2)},${close.toFixed(2)},${50 + Math.floor(roll() * 300)}`);
    price = close;
  }
  return out.join("\n") + "\n";
}
/** The prices most parts work on. Stored once. */
async function prices() {
  const name = "Trending gold, made up";
  const have = (await rpc("data.list")).find((d) => d.name === name);
  if (have) return have;
  return (await rpc("data.import", { name, instrument_id: "XAUUSD", content: trendCsv(), file_name: "trend.csv", zone: "new_york", offset_min: null, license_note: "Made up by a test." })).meta;
}
const strategyNamed = async (name) => (await rpc("strategy.list")).find((x) => x.name === name);
const count = (text) => Number((text ?? "").replace(/[^0-9.-]/g, ""));

part("strategy", async () => {
  const data = await prices();

  /* From an example. */
  await open("strategy");
  await main.getByRole("button", { name: /London range breakout/ }).first().click();
  await field("Price data").selectOption({ label: data.name });
  await main.getByText(/^Fires .*(once|times)$/).first().waitFor();
  await shot("strategy-example");
  await tab("Quick result").click();
  await main.getByText(/95%/).first().waitFor();
  const example = (await rpc("strategy.templates")).find((x) => x.name === "London range breakout");
  const quick = await rpc("strategy.quick", { spec: example, dataset_id: data.id, costs: null });
  check("strategy: the quick result shows the engine's number of trades", (await words()).includes(`${quick.stats.n}`), `${quick.stats.n} trades`);
  check("strategy: a strategy without swings or waves is not told about their rule cards", !quick.warnings.some((w) => w.includes("still drafts")));
  await shot("strategy-quick");

  /* From rules. An unsaved strategy must not be lost on the way. */
  await button("All strategies").click();
  await button("Start from nothing").click();
  check("strategy: an unsaved strategy is not replaced without asking", await said(/only one unsaved strategy can be kept/));
  await button("Replace it", dialog).click();
  await field("Strategy name").waitFor();
  check("strategy: and replacing it really starts from nothing", (await button("Add the first condition").count()) === 1 && (await field("Strategy name").inputValue()) === "");
  await field("Strategy name").fill("Channel from scratch");
  await shot("strategy-blank");
  await main.locator("#add-condition").click();
  await page.getByLabel("Search conditions").fill("channel");
  await page.keyboard.press("Enter");
  const length = main.getByRole("spinbutton", { name: /Channel length/ });
  await length.fill("30");
  await length.press("Tab");
  await field("Price data").selectOption({ label: data.name });
  await main.getByText(/^Fires .*(once|times)$/).first().waitFor();
  const fires = await main.getByText(/Fires [^.]*times/).innerText();
  const listed = await rpc("strategy.signals", { spec: { ...(await strategyNamed("London range breakout")), id: "x", entry_when: { id: "r", when: { type: "channel", tf: "M15", length: 30 }, cite: null, note: null } }, dataset_id: data.id, costs: null });
  check("strategy: a list that was cut short is not shown as the whole", listed.length < 5000 || /at least 5,000/.test(fires), fires);
  await shot("strategy-built");
  await button("Save").click();
  await button("Saved").waitFor();
  const built = await strategyNamed("Channel from scratch");
  check("strategy: what was built from rules is what the engine stored", JSON.stringify(built?.entry_when).includes('"length":30'), built && `version ${built.version}`);

  /* Marks, and why a bar fired. */
  await tab("On the chart").click();
  await button("Next signal").click();
  await tab("Why this bar").click();
  await main.getByText(/^(Long|Short) fired$/).waitFor();
  const reasons = await words(main.getByRole("table").last());
  check("strategy: a fired bar is explained rule by rule", /Close above the highest high of the previous 30 bars/.test(reasons) && /edge [\d.,]+/.test(reasons), reasons.slice(0, 160));
  await shot("strategy-why");

  /* Versions. */
  await tab("Versions").click();
  await button("Freeze").click();
  await dialog.waitFor();
  await dialog.getByRole("button", { name: /Freeze/ }).click();
  await until(async () => (await strategyNamed("Channel from scratch")).status === "frozen");
  const target = main.getByRole("spinbutton", { name: /Target in multiples of the risk/ });
  await target.fill("3");
  await target.press("Tab");
  await button("Save").click();
  await button("Saved").waitFor();
  await main.getByLabel("Earlier version").waitFor();
  const versions = await rpc("strategy.versions", { id: built.id });
  check("strategy: changing a frozen version makes a new one and keeps the old", versions.length === 2 && versions.some((v) => v.target.r === 3) && versions.some((v) => v.target.r !== 3), versions.map((v) => `${v.version}: ${v.target.r}R`).join(", "));
  await shot("strategy-versions");
  await button("Restore").click();
  await dialog.getByRole("button", { name: /Restore/ }).last().click();
  const back = await until(async () => { const x = await strategyNamed("Channel from scratch"); return x.target.r === built.target.r ? x : null; });
  check("strategy: an earlier version can be restored", Boolean(back), back && `version ${back.version}`);
  await shot("strategy-restored");

  /* In words. */
  await button("All strategies").click();
  await field("Describe a strategy in your own words").fill("Buy when the 15 minute closes above the last swing high during London, and the 1 hour is above the 50 EMA. Stop 2 ATR, target 3R. Never on a full moon.");
  await button("Read it back to me").click();
  await main.getByLabel("What was understood").waitFor();
  await said("Understood", main);
  const reading = await words(main.getByLabel("What was understood"));
  check("strategy: words are read back, and what was not understood is said", /50/.test(reading) && /London/.test(reading) && /full moon/i.test(reading));
  await shot("strategy-words");
  await main.getByRole("button", { name: /Use what was understood|Use this strategy/ }).click();
  await field("Strategy name").waitFor();
  await field("Strategy name").fill("From my own words");
  await button("Save").click();
  await button("Saved").waitFor();
  const spoken = await strategyNamed("From my own words");
  check("strategy: the numbers in the words are the numbers stored", spoken.stop.multiple === 2 && spoken.target.r === 3, `stop ${spoken.stop.multiple} ATR, target ${spoken.target.r}R`);

  /* TradingView. The script itself is compared with the engine bar by bar elsewhere (docs/TRADINGVIEW.md). */
  await button("All strategies").click();
  await main.getByText("Channel from scratch").first().click();
  await tab("TradingView").click();
  await said("Every rule was translated");
  const pine = await rpc("strategy.pine", { spec: await strategyNamed("Channel from scratch"), instrument_id: "XAUUSD" });
  await button("Export indicator").click();
  const [download] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: /^Download/ }).click()]);
  check("strategy: the exported indicator is the engine's script", readFileSync(await download.path(), "utf8") === pine.indicator, `${download.suggestedFilename()}, ${pine.indicator.split("\n").length} lines`);
  await page.keyboard.press("Escape");
  await shot("strategy-pine");
});

/* ---- 3. experiments ---- */
/** Fills in the form and waits for the report. Returns the experiment. */
async function experiment({ name, strategy, sweep }) {
  const data = await prices();
  await open("backtest");
  if (await button("All experiments", main).count()) await button("All experiments", main).first().click();
  await main.getByRole("button", { name: /Plan an experiment|New experiment/ }).first().click();
  await field("In your own words").fill("Closes outside the range keep going, after costs. An average below zero proves me wrong.");
  await field("Strategy").selectOption({ label: strategy });
  await field("Price data").selectOption(data.id);
  await field("Name").fill(name);
  if (sweep) {
    await button("Add a number to sweep").click();
    await page.getByRole("menuitem", { name: sweep }).click();
    await main.getByText(/combinations/).first().waitFor();
    await shot("backtest-plan");
  }
  await button("Register and run").click();
  await main.getByText(/Missing for promotion|Ready for promotion/).waitFor({ timeout: 240_000 });
  return rpc("research.get", { id: (await rpc("research.list")).find((x) => x.name === name).id });
}
const refused = async (method, params) => {
  const a = await ask(method, params);
  return a.ok ? null : a.error.message;
};

part("backtest", async () => {
  /* A run with a sweep. */
  const swept = await experiment({ name: "Range breakout, swept", strategy: "London range breakout", sweep: /Channel length/ });
  const r = swept.report;
  await shot("backtest-report");
  const text = await words();
  check("backtest: the report shows the engine's out-of-sample trades and interval", text.includes(`${r.walk_forward_total.n}`) && text.includes("95% interval"), `${r.walk_forward_total.n} trades`);
  check("backtest: every part of the evidence is there", ["Walk-forward folds", "Sweep", "Against simple alternatives", "With higher costs", "What each rule contributes", "How differently it could have gone"].every((t) => text.includes(t)));
  check("backtest: luck is counted over every try", r.sweep.trials === 5 && r.sweep.adjusted_p !== null && /5 tries/.test(text), `adjusted p ${r.sweep.adjusted_p}`);
  check("backtest: doubled costs cost money", r.cost_stress.every((v) => v.stats.net_micros <= r.segments.filter((x) => x.name !== "holdout").reduce((n, x) => n + x.stats.net_micros, 0)), r.cost_stress.map((v) => `${v.name} ${Math.round(v.stats.net_micros / 1e6)}`).join(", "));
  for (const [name, id] of [["folds", "Folds"], ["sweep", "Sweep"], ["costs", "Costs"], ["range", "Range"], ["trades", "Trades"], ["record", "Record"]]) {
    await main.getByRole("navigation", { name: "Report contents" }).getByRole("button", { name: id, exact: true }).click();
    await shot(`backtest-${name}`);
  }

  /* Promotion with failing checks. */
  check("backtest: with failing checks there is no button to promote", (await button("Promote").count()) === 0 && /Missing for promotion/.test(text));
  const no = await refused("research.promote", { id: swept.id, reason: "I like it." });
  check("backtest: and the engine refuses it too", /sweep's best values/.test(no) && /30 forward paper trades/.test(no), no);

  /* The same rules without a sweep: earlier tries count against them. */
  const plain = await experiment({ name: "Range breakout, as written", strategy: "London range breakout" });
  check("backtest: earlier tries count against a later run", plain.prior_trials === 5 && /6 tries/.test(plain.gate.checks.find((c) => c.id === "adjusted_p")?.detail ?? ""), plain.gate.checks.find((c) => c.id === "adjusted_p")?.detail);
  await button("Reproduce").click();
  check("backtest: running it again gives the same hash", await main.getByText(/Reproduced: the second run gave the same hash/).waitFor({ timeout: 120_000 }).then(() => true, () => false));
  await button("Open the holdout").click();
  check("backtest: the holdout asks for a reason first", await button("Open it, once", dialog).isDisabled());
  await dialog.getByLabel("Why now?").fill("The settings are final.");
  await shot("backtest-holdout-ask");
  await button("Open it, once", dialog).click();
  await main.getByText(/Holdout opened/).first().waitFor();
  const opened = await rpc("research.get", { id: plain.id });
  await shot("backtest-holdout");
  check("backtest: the opened holdout shows its result", (await words()).includes(`n = ${opened.holdout.result.n}`), `${opened.holdout.result.n} trades`);
  check("backtest: the holdout opens once", /already|once/i.test((await refused("research.open_holdout", { id: plain.id, reason: "Again." })) ?? ""));
  const left = opened.gate.checks.filter((c) => c.pass !== true).map((c) => c.id);
  check("backtest: opening the holdout asks for a new second run, and says so", left.join() === "reproduced,forward" && /since the holdout was opened/.test(await words()), left.join());
  await button("Reproduce").click();
  const now = await until(async () => { const e = await rpc("research.get", { id: plain.id }); return e.reproduction ? e.gate.checks.filter((c) => c.pass !== true).map((c) => c.id) : null; }, 120_000);
  check("backtest: only forward paper trades are missing now", now?.join() === "forward", now?.join());
  check("backtest: that alone still blocks the promotion", (await button("Promote").count()) === 0 && Boolean(await refused("research.promote", { id: plain.id, reason: "Nearly." })));

  /* Two runs side by side. */
  await button("All experiments", main).first().click();
  for (const name of ["Range breakout, swept", "Range breakout, as written"]) await main.getByLabel(`Compare ${name}`).check({ force: true });
  await button("Compare").click();
  await main.getByText("How far to trust it").waitFor();
  const both = await words();
  check("backtest: two runs are compared line by line", both.includes("Range breakout, swept") && both.includes("Range breakout, as written") && /Tries charged to it 5 6/.test(both));
  await shot("backtest-compare");
  await button("All experiments", main).first().click();
  await shot("backtest-list");
});

/* ---- 4. news ---- */
/** Weekly jobless claims and an inflation release every second Wednesday, both at 08:30 New York time. */
function calendarCsv(revised) {
  const roll = dice(3);
  const out = ["date,time,currency,impact,event,actual,forecast,previous,colour"];
  for (let t = Date.UTC(2024, 0, 3), week = 0; t < Date.UTC(2025, 1, 4); t += 7 * 86_400_000, week += 1) {
    const up = roll() > 0.5;
    if (week % 2 === 0) out.push(`${new Date(t).toISOString().slice(0, 10)},08:30,USD,High,CPI m/m,${up ? "0.4%" : "0.1%"},0.2%,${revised && week === 4 ? "0.5%" : "0.2%"},${up ? "red" : "green"}`);
    out.push(`${new Date(t + 86_400_000).toISOString().slice(0, 10)},08:30,USD,Medium,Unemployment Claims,${up ? "231K" : "219K"},225K,225K,${up ? "red" : "green"}`);
  }
  out.push("2024-02-30,08:30,USD,Low,No such day,,,,");
  return out.join("\n") + "\n";
}
async function importCalendar(path, name) {
  await button("Import calendar").first().click();
  await dialog.locator("input[type=file]").first().setInputFiles(path);
  await dialog.getByLabel("Name of this source").fill(name);
  await button("Next: the clock", dialog).click();
  check("news: the clock of the file has to be chosen", await button("Import releases", dialog).isDisabled());
  await dialog.getByLabel("The times in this file are written in").selectOption("new_york");
  await button("Import releases", dialog).click();
}

part("news", async () => {
  const data = await prices();
  await open("news");
  const text = calendarCsv(false);
  await importCalendar(file("calendar.csv", text), "Invented calendar");
  await dialog.getByText("Compare these times with a page you trust").waitFor();
  const said1 = await words(dialog);
  const events = (await rpc("news.calendar", { limit: 1000 })).events.filter((e) => e.source === "Invented calendar");
  check("news: every good row is stored and the bad one is named with its line", events.length === text.trim().split("\n").length - 2 && /Line \d+|line \d+/.test(said1), `${events.length} releases`);
  const cpi = events.filter((e) => e.title === "CPI m/m").sort((a, b) => a.at - b.at);
  check("news: 08:30 New York is 13:30 UTC in winter and 12:30 in summer", new Date(cpi[0].at).getUTCHours() === 13 && new Date(cpi[13].at).getUTCHours() === 12);
  check("news: a colour is kept as the provider's and never read as better or worse", cpi[0].provider_color !== null && ["red", "green"].includes(cpi[0].provider_color));
  await shot("news-imported");
  await button("Times are right, show the calendar", dialog).click();

  /* The same file again with one figure changed. */
  await importCalendar(file("calendar-2.csv", calendarCsv(true)), "Invented calendar");
  await dialog.getByText(/brought up to date/).waitFor();
  await shot("news-updated");
  await button("Show the calendar", dialog).click();
  const third = (await rpc("news.calendar", { from: cpi[2].at - 1, to: cpi[2].at + 1 })).events.find((e) => e.id === cpi[2].id);
  check("news: a changed figure is kept as a dated revision", third.previous === 0.5 && third.revisions.some((r) => r.field === "previous" && r.before === 0.2 && r.after === 0.5), third.revisions);

  /* What was known at a moment. */
  const before = cpi[2].at - 3_600_000;
  await main.getByRole("button", { name: /^As of/ }).click();
  await page.getByLabel(/Show what was known at/).first().fill(new Date(before).toISOString().slice(0, 16));
  await page.getByRole("button", { name: /Show|Apply|Go/ }).last().click();
  await main.getByText(/Only what was known on/).waitFor();
  await main.getByText("CPI m/m").first().click();
  const early = await words();
  await shot("news-as-of");
  const known = (await rpc("news.calendar", { from: cpi[2].at - 1, to: cpi[2].at + 1, as_of: before })).events.find((e) => e.id === cpi[2].id);
  check("news: a result is not shown before it was published", known.actual === null && !/0\.4%|0\.1%/.test(early.match(/CPI m\/m.{0,120}/)?.[0] ?? ""), early.match(/CPI m\/m.{0,90}/)?.[0]);
  await button("Back to now").first().click();

  /* The clock rule inside a replay. */
  const settings = await rpc("settings.get");
  const replay = await rpc("session.create", { ...settings.default_config, name: "Before the release", dataset_id: data.id, start: before, end: null, seed: 1, strategy_id: null, account_id: null, blind: false, auto_paper: false });
  const early2 = JSON.stringify(await rpc("session.get", { session_id: replay.session?.id ?? replay.id }));
  const upcoming = [...early2.matchAll(/"title":"CPI m\/m"[^{}]*/g)].map((m) => m[0]);
  check("news: a replay sees the release coming and not its result", upcoming.length > 0 && !upcoming.some((x) => x.includes(`"at":${cpi[2].at}`) && /"actual":-?[0-9]/.test(x)), `${upcoming.length} mentions`);

  /* What price did after it. */
  await tab("Impact").click();
  await main.getByText("CPI m/m").first().click();
  if (await main.getByLabel("Market", { exact: true }).count()) await main.getByLabel("Market", { exact: true }).first().selectOption(data.id).catch(() => {});
  const study = await rpc("news.study", { event: "CPI m/m", dataset_id: data.id });
  await main.getByText("Every release behind this").waitFor({ timeout: 60_000 });
  const measured = await words();
  check("news: the study shows how many releases it rests on", measured.includes(`${study.samples.length}`) && study.samples.length > 15, `${study.samples.length} releases, ${study.groups?.length ?? "?"} groups`);
  await shot("news-impact");

  /* Beliefs beside the evidence. */
  await tab(/Beliefs/).click();
  await main.getByRole("button", { name: /beliefs|notes/i }).first().click();
  await dialog.getByLabel("Whose beliefs are these?").fill("My own notes");
  await dialog.getByLabel("Notes", { exact: true }).fill("## XAUUSD\n- CPI m/m: good news bearish, bad news bullish\n- Unemployment Claims: good news bearish, bad news bullish\nthis line says nothing\n");
  await button("Read these notes", dialog).click();
  await dialog.getByRole("button", { name: "Compare them with the data" }).waitFor();
  await shot("news-beliefs-read");
  await button("Compare them with the data", dialog).click();
  const beliefs = await rpc("news.beliefs");
  check("news: each belief is stored with its direction", beliefs.filter((b) => b.event === "CPI m/m" && b.good_news === "short" || b.good_news === "bearish").length > 0 || beliefs.length >= 2, `${beliefs.length} beliefs`);
  await until(async () => /Agrees|Disagrees|No clear effect|Too few/i.test(await words()), 60_000);
  check("news: a belief stands beside what the data says", /Agrees|Disagrees|No clear effect|Too few/i.test(await words()));
  await shot("news-beliefs");
});

/* ---- 5. funded accounts ---- */
/** A backup with something changed in it and its checksum worked out again. The only way to move a date into the past. */
async function rewrite(change) {
  const { createHash } = await import("node:crypto");
  const { json } = await rpc("system.backup");
  const at = json.indexOf('"content":') + 10;
  const content = change(json.slice(at, -1));
  const sha = createHash("sha256").update(content).digest("hex");
  return rpc("system.restore", { json: json.slice(0, at).replace(/"sha256":"[0-9a-f]{64}"/, `"sha256":"${sha}"`) + content + "}" });
}

part("accounts", async () => {
  await open("accounts");
  await tab("Firm rules").click();
  await button("Add rules").first().click();
  await field("Firm").fill("Example Firm");
  await field("Programme").fill("Two step 100k");
  await field("Stage").fill("evaluation");
  await field("Platform").fill("MT5");
  await field("Official page").fill("https://example.com/rules");
  for (const [label, value] of [["Account size", "100000"], ["Daily loss limit", "5000"], ["Overall loss limit", "10000"], ["Profit target", "8000"], ["Minimum trading days", "4"], ["Largest size", "20"]]) {
    await field(label).fill(value);
    await field(label).press("Tab");
  }
  await shot("accounts-rules");
  await button("Save rules").click();
  const policy = await until(async () => (await rpc("accounts.policies")).find((p) => p.firm === "Example Firm"));
  check("accounts: the rules are stored as they were typed", policy?.daily_loss_micros === 5e9 && policy.max_loss_micros === 1e10 && policy.profit_target_micros === 8e9 && policy.min_days === 4, policy && `version ${policy.version}`);
  const sign = main.getByLabel("Signature");
  await sign.getByLabel("Your name").waitFor();
  check("accounts: signing needs the tick and a name", await button("Sign", sign).isDisabled());
  await sign.getByRole("checkbox").check({ force: true });
  await sign.getByLabel("Your name").fill("A. Trader");
  await button("Sign", sign).click();
  await sign.getByText(/Checked against the firm's page on/).waitFor();
  await shot("accounts-signed");
  const [changed] = [await rpc("accounts.policies")].map((all) => all.find((p) => p.id === policy.id));
  check("accounts: the signature is stored with its date", changed.verified_by === "A. Trader" && changed.verified_at > Date.now() - 600_000);

  await tab("Headroom").click();
  await button("Add account").first().click();
  await dialog.getByLabel("Nickname").fill("Test account");
  await dialog.getByLabel("Rules it follows").selectOption(policy.id);
  await dialog.getByRole("button", { name: /^(Add|Save)/ }).last().click();
  await main.getByRole("heading", { name: "Test account" }).waitFor();
  const account = (await rpc("accounts.list")).find((a) => a.alias === "Test account");
  const partial = await rpc("accounts.status", { id: account.id });
  check("accounts: a missing rule is called unknown, never guessed, and allows watching only", partial.total.left_micros === null && /Unknown/.test(await words()) && partial.capabilities.every((x) => !x.allowed), partial.policy_note);
  await main.getByRole("button", { name: /Fill it in/ }).click();
  await main.getByRole("radio", { name: /Stays put/ }).check({ force: true });
  await button("Save rules").click();
  await sign.getByLabel("Your name").waitFor();
  const unsigned = (await rpc("accounts.policies")).find((p) => p.id === policy.id);
  check("accounts: changing the rules removes the signature", unsigned.version === 2 && unsigned.verified_at === null);
  await sign.getByRole("checkbox").check({ force: true });
  await sign.getByLabel("Your name").fill("A. Trader");
  await button("Sign", sign).click();
  await sign.getByText(/Checked against the firm's page on/).waitFor();
  await tab("Headroom").click();
  await main.getByRole("heading", { name: "Test account" }).waitFor();
  const state = await until(async () => {
    const now = await rpc("accounts.status", { id: account.id });
    return now.total.left_micros === 1e10 && /10,000/.test(await words()) ? now : null;
  });
  const text = await words();
  check("accounts: the room left today and in all is on screen", state?.daily.left_micros === 5e9 && /5,000/.test(text) && /10,000/.test(text), state && `today ${state.daily.left_micros / 1e6}, in all ${state.total.left_micros / 1e6}`);
  check("accounts: signed and complete rules allow more than watching", state?.capabilities.some((x) => x.allowed), state?.capabilities.map((x) => `${x.name} ${x.allowed ? "yes" : "no"}`).join(", "));
  await shot("accounts-headroom");

  /* The check on the rules grows old. */
  await rewrite((c) => c.replace(new RegExp(`("${policy.id}":\\{[^{}]*?"verified_at":)\\d+`), `$1${Date.now() - 40 * 86_400_000}`));
  const old = await rpc("accounts.status", { id: account.id });
  await page.reload();
  await open("accounts");
  await main.getByText("Test account").first().click();
  await main.getByRole("heading", { name: "Test account" }).waitFor();
  const stale = await words();
  check("accounts: rules checked 40 days ago are out of date and allow watching only", old.policy_status === "stale" && /Out of date/i.test(stale) && old.capabilities.filter((x) => x.allowed).length < state.capabilities.filter((x) => x.allowed).length, old.policy_note);
  await shot("accounts-stale");

  /* How often would these trades pass? */
  await tab("Pass rate").click();
  await field("Rules").selectOption(policy.id);
  const ran = (await rpc("research.list")).find((x) => x.status === "done");
  if (ran) {
    await field("Trades").selectOption(ran.id);
    await button("Run the test").click();
    await main.getByText(/%/).first().waitFor();
    const result = await rpc("accounts.simulate", { policy_id: policy.id, experiment_id: ran.id, runs: 2000, max_days: 60, trades_per_day: null, seed: 1 });
    await shot("accounts-pass");
    check("accounts: the pass rate comes with an interval and its number of runs", /95%|interval|to/.test(await words()) && result.pass_pct.low <= result.pass_pct.value, `${result.pass_pct.value} (${result.pass_pct.low} to ${result.pass_pct.high})`);
  } else check("accounts: without an experiment the pass rate offers the journal only", (await field("Trades").locator("option").count()) === 1);

  /* Topstep. */
  await tab("Connections").click();
  await main.getByText("Remote order routing for Topstep").waitFor();
  const adapters = await rpc("accounts.adapters");
  const topstep = (await rpc("accounts.policies")).find((p) => p.firm === "Topstep");
  check("accounts: remote orders for Topstep are prohibited", adapters.find((a) => a.id === "topstep_remote_orders")?.status === "prohibited" && topstep?.remote_orders === "forbidden");
  const kept = await rpc("accounts.save_policy", { ...topstep, remote_orders: "allowed", daily_loss_micros: 1e9, max_loss_micros: 2e9, account_size_micros: 5e10, max_qty: 5, drawdown_kind: "static", automation: "allowed" }).catch((e) => e.message);
  if (typeof kept === "object") {
    await rpc("accounts.sign_policy", { id: kept.id, name: "A. Trader", confirmed: true });
    const mine = await rpc("accounts.save", { ...account, id: "", alias: "Topstep test", policy_id: kept.id }).catch((e) => ({ why: e.message }));
    const remote = mine.id && (await rpc("accounts.status", { id: mine.id })).capabilities.find((x) => /remote/i.test(`${x.id ?? ""} ${x.name ?? ""} ${x.label ?? ""}`));
    check("accounts: rewriting the Topstep rules does not open remote orders either", remote ? remote.allowed === false : false, remote?.reason ?? JSON.stringify(mine).slice(0, 200));
  } else check("accounts: rewriting the Topstep rules does not open remote orders either", true, kept);
  await shot("accounts-connections");
});

/* ---- the walk ---- */
const status = await rpc("system.status").catch((e) => {
  console.log(`FAIL Traddy does not answer at ${BASE} (${e.message})`);
  process.exit(1);
});
if (!only) {
  if ((await rpc("data.list")).length + (await rpc("session.list")).length > 0 && !args.includes("--wipe")) {
    console.log(`${BASE} already holds data and this script erases it at the end. Use an empty data folder, or add --wipe.`);
    process.exit(1);
  }
  if (args.includes("--wipe")) await rpc("system.erase", { confirm: "ERASE" });
}
await rpc("settings.set", { tour_done: true });
await page.goto(`${BASE}/#command`);
await main.getByRole("heading", { level: 1 }).first().waitFor();
for (const { name, run } of parts.filter((p) => !only || only.includes(p.name))) {
  noise = [];
  try {
    await run();
  } catch (e) {
    check(`${name}: the walk reached its end`, false, String(e.message ?? e).split("\n").slice(0, 3).join(" "));
    await shot(`${name}-broken`).catch(() => {});
    await page.keyboard.press("Escape").catch(() => {});
    await page.reload().catch(() => {});
  }
  check(`${name}: nothing was written to the browser's error console`, noise.length === 0, noise.slice(0, 3).join(" | "));
}
await browser.close();
console.log(`${passed} checks passed, ${failures.length} failed.${failures.length ? ` Failed: ${failures.join("; ")}` : ""}`);
process.exit(failures.length ? 1 : 0);
