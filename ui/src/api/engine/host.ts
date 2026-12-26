import { type Change, Engine, EngineStopped } from "./engine";
import { type Trouble, Vault } from "./vault";

/** What the page hears besides answers. */
export interface HostEvents {
  /** The engine is running for the first time. `trouble` says why changes cannot be saved, if they cannot. */
  ready(trouble: Trouble | null): void;
  /** The trader's own work has been saved for the first time. */
  ownWork(): void;
  /** Another tab writes the data now. */
  takenOver(): void;
}

/** Collections that hold only what the trader made. The others also fill up by themselves. */
const OWN = new Set(["sessions", "experiments", "trades", "playbooks", "day_notes", "drills", "accounts", "documents", "reviews"]);
const NOT_OWN = /^\s*\{\s*"method"\s*:\s*"system\.load_sample"/;

const failure = (message: string, hint: string) => JSON.stringify({ ok: false, error: { code: "internal", message, hint } });

/** Runs the engine: one request at a time, in order, with every change saved. Used by the worker, or by the page. */
export class EngineHost {
  readonly #module: Promise<WebAssembly.Module>;
  readonly #events: HostEvents;
  #vault: Promise<Vault>;
  #engine: Engine | null = null;
  #note: string | null = null;
  #queue: Promise<unknown> = Promise.resolve();
  #announced = false;
  #ownWork = false;
  #closed = false;

  constructor(module: WebAssembly.Module | Promise<WebAssembly.Module>, events: HostEvents) {
    this.#module = Promise.resolve(module);
    this.#events = events;
    this.#vault = Vault.open(() => events.takenOver());
    this.#queue = this.#start().catch(() => undefined);
  }

  /** `reply` is called before the changes are written, so the trader does not wait for the disk. */
  handle(request: string, reply: (answer: string) => void): Promise<void> {
    const work = this.#queue.then(() => (this.#closed ? undefined : this.#handle(request, reply)));
    this.#queue = work;
    return work;
  }

  /** Starts writing whatever is not on the disk yet. */
  async flush(): Promise<void> {
    await (await this.#vault).flush();
  }

  /** Finishes the request being worked on, writes everything and lets go of the storage. */
  async close(): Promise<void> {
    this.#closed = true;
    await this.#queue;
    const vault = await this.#vault;
    await vault.flush();
    vault.close();
    this.#engine = null;
  }

  async #start(): Promise<Engine> {
    if (this.#engine) return this.#engine;
    const [module, vault] = await Promise.all([this.#module, this.#vault]);
    const engine = await Engine.start(module, await vault.load());
    this.#engine = engine;
    this.#note = null;
    if (!this.#announced) {
      this.#announced = true;
      this.#events.ready(vault.trouble);
    }
    return engine;
  }

  async #handle(request: string, reply: (answer: string) => void): Promise<void> {
    const vault = await this.#vault;
    let answer: string;
    try {
      answer = await this.#ask(vault, request);
    } catch (e) {
      // The half-finished request was never drained, so nothing of it can reach the disk.
      this.#engine = null;
      console.error("Traddy's engine stopped.", request.slice(0, 200), e);
      reply(
        e instanceof EngineStopped
          ? failure("Traddy's engine stopped while working on this request. Nothing from this request was saved, and everything before it is safe.", "Try again. If it stops again, export a backup from Preferences and reload the page.")
          : failure("Traddy's engine could not start in this browser.", `Reload the page. The browser said: ${e instanceof Error ? e.message : String(e)}`),
      );
      return;
    }
    reply(answer);
    try {
      this.#save(vault, request);
    } catch (e) {
      this.#engine = null;
      console.error("Traddy's engine stopped while its changes were read.", e);
    }
  }

  async #ask(vault: Vault, request: string): Promise<string> {
    const engine = await this.#start();
    vault.retry();
    if (vault.note !== this.#note) engine.storageTrouble((this.#note = vault.note));
    const started = performance.now();
    let answer = engine.call(Date.now(), request);
    while (typeof answer !== "string") {
      for (const key of answer.needs) engine.giveBlob(key, await vault.blob(key));
      answer = engine.call(Date.now(), request);
    }
    return withTime(request, answer, performance.now() - started);
  }

  #save(vault: Vault, request: string): void {
    const engine = this.#engine;
    const changes = engine?.drain() ?? [];
    if (!engine || changes.length === 0) return;
    const saved = vault.save(changes, (key) => engine.blob(key));
    if (this.#ownWork || !isOwnWork(changes, request)) return;
    this.#ownWork = true;
    void saved.then(() => vault.trouble === null && this.#events.ownWork());
  }
}

const isOwnWork = (changes: Change[], request: string) =>
  !NOT_OWN.test(request) && changes.some((c) => (c.op === "put" && OWN.has(c.collection)) || c.op === "put_blob");

/** The engine has no clock, so the time of a speed test is measured here. */
function withTime(request: string, answer: string, elapsed: number): string {
  if (!/^\s*\{\s*"method"\s*:\s*"system\.bench"/.test(request)) return answer;
  const a = JSON.parse(answer) as { ok: boolean; result?: { elapsed_ms?: number | null } };
  if (a.result) a.result.elapsed_ms = elapsed;
  return JSON.stringify(a);
}
