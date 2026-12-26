// Opens a build of the browser edition the way a strict host shows it and checks that it starts and keeps working.
//
//   (cd ui && VITE_EMBED_ENGINE=1 npx vite build --outDir dist-page)
//   node e2e/in-page.mjs ui/dist-page
//
// The page sits in a sandboxed frame below a sub-path, with a policy that allows nothing but its own files. Checked:
// something to read at once and never an empty page, an honest word on whether changes are kept, every place without a
// connection, and no request to another host. Prints one line per check and ends with 1 when one fails.
// Needs Playwright with Chromium. Runs scripts/build-engine.sh first if the engine is missing from the build.
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join, resolve } from "node:path";

const { chromium } = createRequire(import.meta.url)("playwright");
const folder = resolve(process.argv[2] ?? "ui/dist-page");

const POLICY =
  "default-src 'none'; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' data: blob:; worker-src blob: data:";
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".wasm": "application/wasm", ".woff2": "font/woff2" };
const PLACES = ["terminal", "market", "news", "strategy", "backtest", "replay", "journal", "accounts", "library", "swarm", "memory", "preferences", "command"];

/** The page's own server, and the host that frames it. `open` answers with the header a sandboxed page needs. */
const serve = (answer) => new Promise((ok) => { const s = createServer(answer).listen(0, "127.0.0.1", () => ok(s)); });
const app = await serve((q, r) => {
  const [, kind, name] = /^\/(open|shut)\/a\/b\/([^?]*)/.exec(q.url) ?? [];
  const file = join(folder, name || "index.html");
  try {
    if (!kind || !file.startsWith(folder)) throw new Error("not here");
    const body = readFileSync(file);
    r.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream", "content-security-policy": POLICY, ...(kind === "open" && { "access-control-allow-origin": "*" }) }).end(body);
  } catch {
    r.writeHead(404).end();
  }
});
const at = (kind) => `http://app.localhost:${app.address().port}/${kind}/a/b/`;
const host = await serve((q, r) => {
  const [, kind, same] = q.url.split("/");
  r.writeHead(200, { "content-type": "text/html" }).end(
    `<!doctype html><title>Host</title><iframe style="border:0;width:100%;height:95vh" sandbox="allow-scripts allow-forms allow-popups allow-modals ${same ? "allow-same-origin" : ""}" src="${at(kind)}"></iframe>`,
  );
});

const browser = await chromium.launch();
let failed = 0;
const say = (ok, what, detail = "") => {
  if (!ok) failed += 1;
  console.log(`${ok ? "ok  " : "FAIL"} ${what}${detail && `: ${detail}`}`);
};

async function open(path) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await context.newPage();
  const elsewhere = [];
  const fetched = new Set();
  page.on("request", (q) => /^(https?|wss?):\/\/(app|host)\.localhost|^(blob|data):/.test(q.url()) || elsewhere.push(q.url()));
  page.on("requestfinished", (q) => fetched.add(/([a-z]+)-[^/]*\.js$/.exec(q.url())?.[1]));
  const began = Date.now();
  await page.goto(`http://host.localhost:${host.address().port}/${path}`, { waitUntil: "commit" });
  const frame = await (await page.waitForSelector("iframe")).contentFrame();
  const reads = (words) => frame.waitForFunction((w) => new RegExp(w).test(document.body?.innerText ?? ""), words, { timeout: 60_000 }).then(() => Date.now() - began, () => null);
  return { context, frame, reads, elsewhere, fetched };
}

for (const [path, name, kept] of [["open", "strict frame", false], ["open/same", "frame that may keep data", true]]) {
  const { context, frame, reads, elsewhere, fetched } = await open(path);
  const words = await reads("\\S");
  say(words !== null, `${name}: something to read`, `${words} ms`);
  const ready = await reads("Load sample markets");
  say(ready !== null, `${name}: ready to use`, `${ready} ms`);
  const strip = await frame.getByText("Changes cannot be saved").count();
  say(strip > 0 === !kept, `${name}: says ${kept ? "nothing, because changes are kept" : "that changes are not kept"}`);

  // The places are fetched right after the start. Then the connection goes.
  for (let waited = 0; waited < 30_000 && !PLACES.every((p) => fetched.has(p)); waited += 250) await frame.waitForTimeout(250);
  await context.setOffline(true);
  await frame.getByRole("button", { name: "Skip the tour" }).click();
  const broken = [];
  for (const place of PLACES) {
    await frame.locator(`nav a[href="#${place}"]`).first().click();
    await frame.waitForTimeout(400);
    if (await frame.getByText("stopped working").count()) broken.push(place);
  }
  say(broken.length === 0, `${name}: every place opens without a connection`, broken.join(", "));
  say(elsewhere.length === 0, `${name}: asks no other host`, elsewhere.join(", "));
  await context.close();
}

// A sandboxed page has no origin, so without that one header the browser refuses its scripts.
const shut = await open("shut");
say((await shut.reads("not allowed to load its own files")) !== null, "scripts refused by the host: the page says so");

await browser.close();
app.closeAllConnections();
host.closeAllConnections();
app.close();
host.close();
process.exitCode = failed ? 1 : 0;
