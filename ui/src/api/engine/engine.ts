/** The engine's exports. crates/wasm/src/lib.rs explains who owns which buffer. */
interface Exports {
  memory: WebAssembly.Memory;
  traddy_alloc(len: number): number;
  traddy_dealloc(at: number, len: number): number;
  traddy_open(at: number, len: number): number;
  traddy_call(now: number, at: number, len: number): bigint;
  traddy_drain(): bigint;
  traddy_blob_read(at: number, len: number): bigint;
  traddy_blob_write(keyAt: number, keyLen: number, at: number, len: number, found: number): number;
  traddy_storage_trouble(at: number, len: number): number;
  traddy_last_words(): bigint;
}

/** What was saved, in the form the engine opens. Texts stay exactly as the engine wrote them. */
export interface Saved {
  docs: [collection: string, id: string, json: string][];
  audit: string[];
  /** Keys only. The bytes are handed over when a request needs them. */
  blobs: string[];
}

/** One change to save. For blobs, ask `blob` for the bytes. */
export type Change =
  | { op: "put"; collection: string; id: string; json: string }
  | { op: "delete"; collection: string; id: string }
  | { op: "put_blob"; key: string }
  | { op: "delete_blob"; key: string }
  | { op: "audit"; json: string }
  | { op: "erase" };

/** The engine aborted. This instance is finished; what was saved is not. */
export class EngineStopped extends Error {
  override name = "EngineStopped";
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** One running engine. Every method is synchronous and throws `EngineStopped` when the module aborts. */
export class Engine {
  readonly #x: Exports;
  #stopped = false;

  private constructor(x: Exports) {
    this.#x = x;
  }

  static async start(module: WebAssembly.Module, saved: Saved): Promise<Engine> {
    const instance = await WebAssembly.instantiate(module, {});
    const engine = new Engine(instance.exports as unknown as Exports);
    engine.#run((x) => {
      if (!x.traddy_open(...engine.#lend(JSON.stringify(saved)))) throw new EngineStopped("The engine could not read what was saved.");
    });
    return engine;
  }

  /** Bytes of memory in use. */
  get memory(): number {
    return this.#x.memory.buffer.byteLength;
  }

  /** Answers one request envelope, or names the blobs to hand over before asking again. */
  call(now: number, request: string): string | { needs: string[] } {
    const answer = this.#run((x) => this.#text(x.traddy_call(now, ...this.#lend(request))));
    return answer.startsWith('{"needs":') ? (JSON.parse(answer) as { needs: string[] }) : answer;
  }

  /** Changes since the last call, in order. */
  drain(): Change[] {
    const text = this.#run((x) => this.#text(x.traddy_drain()));
    return text ? (JSON.parse(text) as Change[]) : [];
  }

  /** The bytes of a blob, or null when the engine does not hold it. */
  blob(key: string): Uint8Array<ArrayBuffer> | null {
    return this.#run((x) => this.#take(x.traddy_blob_read(...this.#lend(key))));
  }

  /** Hands over a blob the engine asked for; null says it is not there after all. */
  giveBlob(key: string, bytes: Uint8Array | null): void {
    this.#run((x) => {
      const k = this.#lend(key);
      const [at, len] = bytes ? this.#lend(bytes) : [0, 0];
      x.traddy_blob_write(...k, at, len, bytes ? 1 : 0);
    });
  }

  /** Why changes are not being saved, or null when they are. */
  storageTrouble(note: string | null): void {
    this.#run((x) => x.traddy_storage_trouble(...this.#lend(note ?? "")));
  }

  #run<T>(f: (x: Exports) => T): T {
    if (this.#stopped) throw new EngineStopped("This engine has already stopped.");
    try {
      return f(this.#x);
    } catch (e) {
      this.#stopped = true;
      throw e instanceof EngineStopped ? e : new EngineStopped(this.#lastWords() ?? String(e));
    }
  }

  /** Writes into a buffer that the function receiving it will free. */
  #lend(data: string | Uint8Array): [at: number, len: number] {
    const bytes = typeof data === "string" ? encoder.encode(data) : data;
    const at = this.#x.traddy_alloc(bytes.length) >>> 0;
    if (at === 0) throw new EngineStopped("The engine has no memory left.");
    new Uint8Array(this.#x.memory.buffer, at, bytes.length).set(bytes);
    return [at, bytes.length];
  }

  #take(packed: bigint): Uint8Array<ArrayBuffer> | null {
    const at = Number(BigInt.asUintN(64, packed) >> 32n);
    const len = Number(packed & 0xffff_ffffn);
    if (at === 0) return null;
    const copy = new Uint8Array(this.#x.memory.buffer, at, len).slice();
    this.#x.traddy_dealloc(at, len);
    return copy;
  }

  #text(packed: bigint): string {
    const bytes = this.#take(packed);
    return bytes ? decoder.decode(bytes) : "";
  }

  #lastWords(): string | null {
    try {
      return this.#text(this.#x.traddy_last_words()) || null;
    } catch {
      return null;
    }
  }
}
