import { RpcError } from "../client";

/* Where the compiled engine and its worker come from. A normal build keeps them as files of their own. A build made
   with VITE_EMBED_ENGINE=1 carries both as text inside JavaScript, for hosts that refuse anything else. The globs
   are empty when scripts/build-engine.sh has not run, so the interface builds without the engine. */

const EMBED = import.meta.env.VITE_EMBED_ENGINE === "1";

const files = EMBED ? {} : import.meta.glob<string>("./engine.wasm", { query: "?url", import: "default" });
const texts = EMBED ? import.meta.glob<string>("./engine.embed.js", { import: "default" }) : {};

export async function loadEngine(): Promise<WebAssembly.Module> {
  const load = Object.values<() => Promise<string>>(EMBED ? texts : files)[0];
  if (!load) {
    throw new RpcError({
      code: "not_built",
      message: "Traddy's engine for the browser has not been built yet.",
      hint: "Run scripts/build-engine.sh in the project folder and reload this page, or start the Traddy server.",
    });
  }
  if (typeof WebAssembly !== "object") {
    throw new RpcError({ code: "unsupported", message: "This browser cannot run Traddy's engine, because WebAssembly is switched off or missing.", hint: "Use a current version of Chrome, Edge, Firefox or Safari." });
  }
  try {
    const source = await load();
    return await (EMBED ? unpack(source) : download(source));
  } catch (e) {
    console.error("Traddy's engine could not be loaded.", e);
    throw new RpcError({ code: "offline", message: "Traddy's engine could not be loaded.", hint: `Reload the page. The browser said: ${e instanceof Error ? e.message : String(e)}` });
  }
}

async function download(url: string): Promise<WebAssembly.Module> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`The engine file was answered with status ${response.status}.`);
  // Streaming starts compiling while the file still arrives, but only when the host labels the file correctly.
  if (WebAssembly.compileStreaming && response.headers.get("content-type")?.startsWith("application/wasm")) return WebAssembly.compileStreaming(response);
  return WebAssembly.compile(await response.arrayBuffer());
}

async function unpack(base64: string): Promise<WebAssembly.Module> {
  const packed = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const plain = new Blob([packed]).stream().pipeThrough(new DecompressionStream("gzip"));
  return WebAssembly.compile(await new Response(plain).arrayBuffer());
}

/** Throws where workers are refused at once. Some browsers refuse later, with an error event. */
export async function createWorker(): Promise<Worker> {
  if (EMBED) {
    const { default: EngineWorker } = await import("./worker?worker&inline");
    return new EngineWorker({ name: "traddy-engine" });
  }
  const { default: EngineWorker } = await import("./worker?worker");
  return new EngineWorker({ name: "traddy-engine" });
}
