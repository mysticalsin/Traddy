import { RpcError, type Transport } from "./client";

/** Returns a connection when this page is served by the Traddy server, otherwise null. */
export async function connectServer(): Promise<Transport | null> {
  if (!location.protocol.startsWith("http")) return null;
  try {
    const r = await fetch("api/health", { cache: "no-store", signal: AbortSignal.timeout(2500) });
    if (!r.ok || !(await r.text()).includes('"traddy"')) return null;
  } catch {
    return null;
  }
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
