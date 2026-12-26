import type { ApiError } from "./types/ApiError";
import type { Method, RpcMap } from "./rpc.gen";

/** A failure the interface can show: a sentence, and often a hint about what to do. */
export class RpcError extends Error {
  readonly code: string;
  readonly hint: string | null;
  constructor(e: ApiError) {
    super(e.message);
    this.name = "RpcError";
    this.code = e.code;
    this.hint = e.hint ?? null;
  }
}

/** Carries one request envelope to the engine and brings the answer envelope back, both as JSON text. */
export interface Transport {
  readonly host: "server" | "browser";
  send(request: string): Promise<string>;
}

let ready: Promise<Transport> | null = null;

async function connect(): Promise<Transport> {
  const server = await import("./http").then((m) => m.connectServer());
  if (server) return server;
  return import("./browser").then((m) => m.connectBrowser());
}

/** The engine: the local server when it is running, otherwise the same engine inside this page. */
export function transport(): Promise<Transport> {
  ready ??= connect().catch((e: unknown) => {
    ready = null;
    throw e;
  });
  return ready;
}

/** Tests and demos can supply their own engine. */
export function setTransport(t: Transport): void {
  ready = Promise.resolve(t);
}

export async function rpc<M extends Method>(method: M, params: RpcMap[M]["params"]): Promise<RpcMap[M]["result"]> {
  let text: string;
  try {
    text = await (await transport()).send(JSON.stringify({ method, params }));
  } catch (e) {
    if (e instanceof RpcError) throw e;
    throw new RpcError({
      code: "offline",
      message: "Traddy's engine did not answer.",
      hint: "Check that the Traddy server is still running, then try again.",
    });
  }
  const answer = JSON.parse(text) as { ok: true; result: RpcMap[M]["result"] } | { ok: false; error: ApiError };
  if (!answer.ok) throw new RpcError(answer.error);
  return answer.result;
}
