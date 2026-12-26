// Photographs all thirteen places and checks each one while it is open.
//
//   node e2e/screens.mjs --base http://127.0.0.1:4870 --out shots
//
//   --only command,news     only these places
//   --sizes 1440x900,390x844    window sizes; the default is the four below
//   --themes dark,light     only for the sizes given with --sizes
//   --axe path/to/axe.min.js    where the accessibility rules are, when axe-core is not installed
//   --jobs 3                pages open at the same time
//
// Each picture is <out>/<size>-<theme>-<place>.png, and <out>/report.json says what was found. The program ends with
// 1 when a place logs an error or a warning, never finishes loading, scrolls sideways, cuts a text off without an
// ellipsis, moves while its data arrives, or breaks a serious or critical accessibility rule.
// Needs Playwright with Chromium. It only looks: nothing is clicked except "Skip the tour".
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");

const args = process.argv.slice(2);
const arg = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const base = arg("base", "http://127.0.0.1:4870").replace(/\/$/, "");
const out = resolve(arg("out", "shots"));
const PLACES = ["command", "terminal", "market", "news", "strategy", "backtest", "replay", "journal", "accounts", "library", "swarm", "memory", "preferences"];
const only = arg("only", PLACES.join(",")).split(",");
const sizes = arg("sizes", "");
const themes = arg("themes", "dark,light").split(",");
const VIEWS = sizes
  ? sizes.split(",").flatMap((size) => themes.map((theme) => ({ size, theme })))
  : [
      { size: "1440x900", theme: "dark" },
      { size: "1440x900", theme: "light" },
      { size: "1024x768", theme: "dark" },
      { size: "390x844", theme: "dark" },
    ];

/** A page that moves more than this while it fills is felt as a jump. */
const MOVES = 0.05;
const LOADED_WITHIN = 45_000;

function findAxe() {
  const given = arg("axe", "");
  if (given) return given;
  try {
    return require.resolve("axe-core/axe.min.js");
  } catch {
    return null;
  }
}
const axePath = findAxe();
const axe = axePath && existsSync(axePath) ? readFileSync(axePath, "utf8") : null;
if (!axe) console.log("axe-core was not found, so accessibility rules are not checked. Name it with --axe.");

/** Runs in the page. Texts that are cut off with nothing to show for it. */
function cutTexts() {
  const found = [];
  /** Text for screen readers only, kept in a box of one pixel. */
  const unseen = (el) => {
    for (let box = el; box && box !== document.body; box = box.parentElement) {
      if (getComputedStyle(box).clipPath === "inset(50%)" || box.clientWidth === 1) return true;
    }
    return false;
  };
  for (const el of document.querySelectorAll("body *")) {
    if (el.children.length > 0 && ![...el.childNodes].some((n) => n.nodeType === 3 && n.data.trim())) continue;
    if (!el.textContent.trim() || el.closest(".visually-hidden, [aria-hidden='true'], svg, canvas, textarea, input, select")) continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    // Walk up: some ancestor that hides its overflow may cut this text. A scroller only hides what can be reached.
    const range = document.createRange();
    range.selectNodeContents(el);
    const text = range.getBoundingClientRect();
    for (let box = el; box && box !== document.body; box = box.parentElement) {
      const st = getComputedStyle(box);
      if (st.position === "fixed") break;
      if (/auto|scroll/.test(st.overflowX) || /auto|scroll/.test(st.overflowY)) break;
      if (st.overflowX !== "hidden" && st.overflowX !== "clip") continue;
      const b = box.getBoundingClientRect();
      // With an ellipsis, a fifth of a pixel too much already costs a letter or two.
      const slack = st.textOverflow === "ellipsis" ? 0.2 : 1.5;
      const cut = text.right - b.right > slack || b.left - text.left > slack || text.bottom - b.bottom > 4;
      if (!cut) continue;
      if (unseen(el)) break;
      // A field that found no room is left out whole, as in the row above a price chart. Nothing of it can be seen.
      if (text.top >= b.bottom - 1 || text.left >= b.right - 1) break;
      const title = Boolean(el.closest("th, [role='columnheader']"));
      const softly = !title && (st.textOverflow === "ellipsis" || st.webkitLineClamp !== "none");
      if (softly && box.title) break; // The whole text is one hover away.
      found.push({ text: el.textContent.trim().slice(0, 60), softly, by: `${Math.round(Math.max(text.right - b.right, b.left - text.left))} px`, where: el.className?.toString().slice(0, 60) });
      break;
    }
  }
  return found;
}

async function look(browser, { size, theme }, place) {
  const [width, height] = size.split("x").map(Number);
  const context = await browser.newContext({ viewport: { width, height }, colorScheme: theme, deviceScaleFactor: 1, hasTouch: width < 600, isMobile: width < 600 });
  await context.addInitScript((t) => {
    localStorage.setItem("traddy:theme", JSON.stringify(t));
    window.__moved = 0;
    window.__movers = [];
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (e.hadRecentInput) continue;
        window.__moved += e.value;
        const first = e.sources[0];
        if (e.value > 0.01 && first) window.__movers.push(`${first.node?.className || first.node?.nodeName || "something gone"} by ${Math.round(first.currentRect.x - first.previousRect.x)}, ${Math.round(first.currentRect.y - first.previousRect.y)} px`);
      }
    }).observe({ type: "layout-shift", buffered: true });
  }, theme);
  const page = await context.newPage();
  const problems = [];
  const notes = [];
  page.on("console", (m) => ["error", "warning"].includes(m.type()) && problems.push(`console ${m.type()}: ${m.text().slice(0, 300)}`));
  page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
  await page.goto(`${base}/#${place}`, { waitUntil: "load" });
  const settled = await page
    .waitForFunction(
      () => {
        const main = document.querySelector("main");
        return main && main.innerText.length > 40 && ![...document.querySelectorAll(".visually-hidden")].some((x) => x.textContent === "Loading") && !main.querySelector('[aria-busy="true"]');
      },
      undefined,
      { timeout: LOADED_WITHIN, polling: 200 },
    )
    .then(() => true, () => false);
  if (!settled) problems.push(`still loading after ${LOADED_WITHIN / 1000} s`);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(700);
  const file = join(out, `${size}-${theme}-${place}.png`);
  const skip = page.getByRole("button", { name: "Skip the tour" });
  if (await skip.count()) {
    await page.screenshot({ path: file.replace(/\.png$/, "-tour.png") });
    await skip.click();
    await page.waitForTimeout(300);
  }
  await page.screenshot({ path: file });

  const seen = await page.evaluate(() => ({
    sideways: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    inside: [...document.querySelectorAll("main, main > *, main > * > *")].filter((e) => e.scrollWidth - e.clientWidth > 1 && getComputedStyle(e).overflowX !== "visible").map((e) => `${e.tagName.toLowerCase()} by ${e.scrollWidth - e.clientWidth} px`),
    moved: window.__moved,
    movers: window.__movers,
    smallest: Math.min(...[...document.querySelectorAll("main *")].filter((e) => [...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim())).map((e) => Number.parseFloat(getComputedStyle(e).fontSize))),
  }));
  if (seen.sideways > 0) problems.push(`the page scrolls sideways by ${seen.sideways} px`);
  for (const i of seen.inside) problems.push(`the place scrolls sideways: ${i}`);
  if (seen.moved > MOVES) problems.push(`the page moved while it filled (layout shift ${seen.moved.toFixed(3)}): ${seen.movers.slice(0, 5).join("; ")}`);
  for (const c of await page.evaluate(cutTexts)) (c.softly ? notes : problems).push(`${c.softly ? "shortened with an ellipsis" : "text cut off"}: "${c.text}" ${c.by} [${c.where}]`);

  if (axe) {
    await page.evaluate(axe);
    const r = await page.evaluate(() => window.axe.run(document, { runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] }));
    for (const v of r.violations) {
      const line = `axe ${v.impact}: ${v.id} x${v.nodes.length}: ${v.help} (${v.nodes.slice(0, 3).map((n) => n.target.join(" ")).join(" | ")})`;
      (v.impact === "serious" || v.impact === "critical" ? problems : notes).push(line);
    }
  }
  await context.close();
  return { place, size, theme, file, layoutShift: Number(seen.moved.toFixed(4)), smallestText: seen.smallest, problems, notes };
}

mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
const queue = VIEWS.flatMap((view) => only.map((place) => ({ view, place })));
const results = [];
const worker = async () => {
  for (let job = queue.shift(); job; job = queue.shift()) {
    let r;
    try {
      r = await look(browser, job.view, job.place);
    } catch (e) {
      r = { ...job.view, place: job.place, problems: [`could not be opened: ${e.message.split("\n")[0]}`], notes: [] };
    }
    results.push(r);
    console.log(`${r.problems.length ? "LOOK" : "ok  "} ${r.size} ${r.theme} ${r.place}${r.problems.map((p) => `\n       ${p}`).join("")}`);
  }
};
await Promise.all(Array.from({ length: Number(arg("jobs", "3")) }, worker));
await browser.close();
results.sort((a, b) => `${a.size}${a.theme}`.localeCompare(`${b.size}${b.theme}`) || PLACES.indexOf(a.place) - PLACES.indexOf(b.place));
writeFileSync(join(out, "report.json"), JSON.stringify(results, null, 1));
const bad = results.filter((r) => r.problems.length > 0);
console.log(`\n${results.length} pictures in ${out}. ${bad.length ? `${bad.length} with something to fix.` : "Nothing to fix."}`);
process.exit(bad.length ? 1 : 0);
