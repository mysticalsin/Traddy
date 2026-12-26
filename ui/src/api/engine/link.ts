import type { HostEvents } from "./host";
import type { FromWorker, ToWorker } from "./messages";
import { createWorker } from "./parts";

/** A running engine as the page sees it. */
export interface Link {
  send(request: string): Promise<string>;
  /** Writes whatever is not on the disk yet. */
  flush(): void;
  /** Finishes the current request, saves everything and stops. Waits no longer than `patience` milliseconds. */
  close(patience: number): Promise<void>;
}

export interface LinkEvents extends HostEvents {
  /** The worker broke down. Its link answers nothing any more. */
  died(): void;
}

const HELLO_MS = 10_000;
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const lost = () =>
  JSON.stringify({ ok: false, error: { code: "internal", message: "Traddy's engine stopped before it answered. The change you asked for may not have been made.", hint: "Look at the current state, then try again if needed." } });

/** The engine in a worker, or on the page itself where the browser refuses workers. */
export async function startLink(module: Promise<WebAssembly.Module>, events: LinkEvents): Promise<Link> {
  const worker = await greetedWorker().catch((e: unknown) => {
    console.warn("Workers are refused here, so Traddy's engine runs on the page. Long work can make the page pause.", e);
    return null;
  });
  return worker ? workerLink(worker, await module, events) : pageLink(await module, events);
}

/** A worker that has proved that it runs. */
async function greetedWorker(): Promise<Worker> {
  const worker = await createWorker();
  try {
    await new Promise<void>((resolve, reject) => {
      worker.onmessage = () => resolve();
      worker.onerror = (e) => reject(new Error(e.message || "The browser refused to start the worker."));
      setTimeout(() => reject(new Error("The worker did not start.")), HELLO_MS);
    });
    return worker;
  } catch (e) {
    worker.terminate();
    throw e;
  }
}

function workerLink(worker: Worker, module: WebAssembly.Module, events: LinkEvents): Link {
  const post = (m: ToWorker) => worker.postMessage(m);
  const waiting = new Map<number, (answer: string) => void>();
  let next = 0;
  let closed: (() => void) | null = null;
  const stop = () => {
    worker.terminate();
    waiting.forEach((resolve) => resolve(lost()));
    waiting.clear();
  };
  worker.onmessage = ({ data }: MessageEvent<FromWorker>) => {
    if (data === "closed") closed?.();
    else if (data === "ownWork") events.ownWork();
    else if (data === "takenOver") events.takenOver();
    else if (typeof data === "string") return;
    else if ("ready" in data) events.ready(data.ready);
    else {
      waiting.get(data.id)?.(data.answer);
      waiting.delete(data.id);
    }
  };
  worker.onerror = (e) => {
    console.error("The engine's worker broke down.", e.message);
    stop();
    events.died();
  };
  post({ start: module });
  return {
    send: (request) =>
      new Promise((resolve) => {
        const id = ++next;
        waiting.set(id, resolve);
        post({ id, request });
      }),
    flush: () => post("flush"),
    async close(patience) {
      const done = new Promise<void>((r) => (closed = r));
      post("close");
      await Promise.race([done, pause(patience)]);
      stop();
    },
  };
}

async function pageLink(module: WebAssembly.Module, events: LinkEvents): Promise<Link> {
  const { EngineHost } = await import("./host");
  const host = new EngineHost(module, events);
  const open = new Set<(answer: string) => void>();
  return {
    async send(request) {
      // Gives the page a moment to draw between two requests.
      await pause(0);
      return new Promise((resolve) => {
        open.add(resolve);
        void host.handle(request, (answer) => (open.delete(resolve), resolve(answer)));
      });
    },
    flush: () => void host.flush(),
    async close(patience) {
      await Promise.race([host.close(), pause(patience)]);
      open.forEach((resolve) => resolve(lost()));
    },
  };
}
