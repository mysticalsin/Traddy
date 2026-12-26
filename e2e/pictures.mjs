// Takes the pictures used in the documents, from a running Traddy with something in it.
//
//   node e2e/pictures.mjs --base http://127.0.0.1:4870             all pictures, into docs/images
//   node e2e/pictures.mjs --base ... --only command,ticket --out shots
//
// An entry: { name, place, theme?, width?, height?, steps?: async (page) => {}, part?: "a CSS selector" }.
// `place` is the address after the #. `steps` clicks or types before the picture. `part` photographs one element only.
// Needs Playwright with Chromium. Steps may only look: open, select, hover. Nothing here changes data.
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const { chromium } = createRequire(import.meta.url)("playwright");
const args = process.argv.slice(2);
const arg = (name, fallback) => (args.includes(`--${name}`) ? args[args.indexOf(`--${name}`) + 1] : fallback);
const base = arg("base", "http://127.0.0.1:4870").replace(/\/$/, "");
const out = resolve(arg("out", join(dirname(fileURLToPath(import.meta.url)), "../docs/images")));
const only = arg("only", "")
  .split(",")
  .filter(Boolean);

const PICTURES = [
  // Every place once
  ...["command", "terminal", "market", "news", "strategy", "backtest", "replay", "journal", "accounts", "library", "swarm", "memory", "preferences"].map((name) => ({ name, place: name })),
  { name: "terminal-light", place: "terminal", theme: "light" },
  { name: "phone", place: "command", width: 390, height: 844 },

  // Guide: trading (first hour, command center, terminal, replay, preferences)

  // Guide: preparing (market, news, strategy, backtest)

  // Guide: reviewing (journal, accounts, library, memory, swarm)
];

/** PNG in, WebP out, made by the browser itself so that no other tool is needed. */
async function webp(page, png) {
  const data = await page.evaluate(async (b64) => {
    const image = new Image();
    image.src = `data:image/png;base64,${b64}`;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    canvas.getContext("2d").drawImage(image, 0, 0);
    return canvas.toDataURL("image/webp", 0.86).split(",")[1];
  }, png.toString("base64"));
  return Buffer.from(data, "base64");
}

mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
const plain = await browser.newPage();
let failed = 0;
for (const p of PICTURES) {
  if (only.length && !only.includes(p.name)) continue;
  const context = await browser.newContext({ viewport: { width: p.width ?? 1440, height: p.height ?? 900 }, deviceScaleFactor: 2, colorScheme: p.theme ?? "dark", reducedMotion: "reduce" });
  await context.addInitScript((theme) => localStorage.setItem("traddy.theme", theme), p.theme ?? "dark");
  const page = await context.newPage();
  try {
    await page.goto(`${base}/#${p.place}`);
    await page.locator("main").waitFor({ timeout: 30_000 });
    await page.waitForFunction(() => !document.querySelector('[aria-busy="true"]'), null, { timeout: 30_000 }).catch(() => {});
    const skip = page.getByRole("button", { name: "Skip the tour" });
    if (await skip.isVisible().catch(() => false)) await skip.click();
    if (p.steps) await p.steps(page);
    await page.waitForTimeout(700);
    const png = p.part ? await page.locator(p.part).first().screenshot() : await page.screenshot();
    const small = await webp(plain, png);
    writeFileSync(join(out, `${p.name}.webp`), small);
    console.log(`ok    ${p.name} ${Math.round(small.length / 1024)} KB`);
  } catch (e) {
    failed++;
    console.log(`FAIL  ${p.name} ${String(e.message ?? e).split("\n")[0]}`);
  }
  await context.close();
}
await browser.close();
process.exit(failed ? 1 : 0);
