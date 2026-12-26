import { RpcError, type Transport } from "./client";

/** A page from one of these addresses was handed out by a program on this computer. */
const THIS_COMPUTER = /^(localhost|127\.0\.0\.1|\[::1\])$/;

/** True when Traddy's server answers, false when something else does. Fails when nothing answers. */
async function ask(ms: number): Promise<boolean> {
  const r = await fetch("api/health", { cache: "no-store", signal: AbortSignal.timeout(ms) });
  return r.ok && (await r.text()).includes('"traddy"');
}

async function found(): Promise<boolean> {
  if (!THIS_COMPUTER.test(location.hostname)) return ask(2500).catch(() => false);
  // A busy server is slow to answer. Changing to the engine inside the page would then show an empty Traddy and
  // keep new work in another place, so the page waits for the program it came from.
  for (let tries = 1; ; tries++) {
    try {
      return await ask(10_000);
    } catch {
      if (tries === 4)
        throw new RpcError({ code: "offline", message: "The Traddy server does not answer.", hint: "It may be busy, or closed. Check that it is still running, then try again." });
      await new Promise((done) => setTimeout(done, 400 * tries));
    }
  }
}

/** Returns a connection when this page is served by the Traddy server, otherwise null. */
export async function connectServer(): Promise<Transport | null> {
  // A page that carries its engine as text is published on its own. No server is behind it, wherever it is opened.
  if (import.meta.env.VITE_EMBED_ENGINE === "1") return null;
  if (!location.protocol.startsWith("http") || !(await found())) return null;
  return {
    host: "server",
    async send(request) {
      const r = await fetch("api/rpc", {
        method: "POST",
        headers: { "content-type": "application/json", "x-traddy": "1" },
        body: request,
      });
      const text = await r.text();
      if (text.startsWith("{")) return text;
      throw new RpcError({ code: "offline", message: `The server answered with status ${r.status}.`, hint: null });
    },
  };
}
