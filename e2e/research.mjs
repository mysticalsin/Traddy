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
