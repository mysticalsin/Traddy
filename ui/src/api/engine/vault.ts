import type { Change, Saved } from "./engine";

/* Keeps what the engine saved in this browser's IndexedDB. Changes that are not written yet, or cannot be, stay in
   memory and count as saved for as long as the page lives. So a browser without storage is not a special case:
   there, everything stays "not written yet". */

/** The last state of everything touched since the previous write. */
class Batch {
  erased = false;
  /** Null marks a deletion. */
  readonly docs = new Map<string, { key: [string, string]; json: string | null }>();
  readonly blobs = new Map<string, Uint8Array | null>();
  readonly audit: string[] = [];

  get empty(): boolean {
    return !this.erased && this.docs.size === 0 && this.blobs.size === 0 && this.audit.length === 0;
  }
  add(changes: readonly Change[], bytes: (key: string) => Uint8Array | null): void {
    for (const c of changes) {
      if (c.op === "erase") this.#erase();
      else if (c.op === "audit") this.audit.push(c.json);
      else if (c.op === "put") this.#doc([c.collection, c.id], c.json);
      else if (c.op === "delete") this.#doc([c.collection, c.id], null);
      else this.blobs.set(c.key, null);
    }
    // Only the last state of a blob matters, and that is what the engine holds now.
    for (const c of changes) if (c.op === "put_blob") this.blobs.set(c.key, bytes(c.key));
  }
  /** Puts a later batch on top of this one. */
  merge(later: Batch): void {
    if (later.erased) this.#erase();
    for (const d of later.docs.values()) this.#doc(d.key, d.json);
    for (const [k, b] of later.blobs) this.blobs.set(k, b);
    this.audit.push(...later.audit);
  }
  #doc(key: [string, string], json: string | null): void {
    this.docs.set(key.join("\n"), { key, json });
  }
  #erase(): void {
    this.erased = true;
    this.docs.clear();
    this.blobs.clear();
    this.audit.length = 0;
  }
}

const NAME = "traddy";
const STORES = ["docs", "blobs", "audit", "meta"] as const;
const RETRY_MS = 10_000;
const OPEN_MS = 20_000;

export type Trouble = "blocked" | "silent" | "full" | "refused" | "cleared";
const KEEP = "Everything works until you close this page. Export a backup from Preferences to keep your work.";
const NOTES: Record<Trouble, string> = {
  blocked: `This browser does not let Traddy keep data here, as in some private windows and embedded pages. ${KEEP}`,
  silent: "This browser's storage did not answer, so work saved earlier is not shown. Reload the page to try again. Changes made now last only until you close it.",
  full: "This browser's storage for Traddy is full. Newer changes last only until you close this page. Delete a dataset you no longer need, or export a backup from Preferences.",
  refused: "This browser refused to save the latest changes. Traddy keeps trying. Until it works, they last only until you close this page; export a backup from Preferences.",
  cleared: `Traddy's saved data was removed from this browser while Traddy was open. ${KEEP} Then reload.`,
};

/** Another tab has taken over the saved data. Nothing more may be written from here. */
class TakenOver extends Error {}
class Cleared extends Error {}
class Silent extends Error {}

const done = <T>(r: IDBRequest<T>): Promise<T> =>
  new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    // Some browsers never answer when storage is broken. Waiting for ever would be worse than going without.
    const timer = setTimeout(() => reject(new Silent()), OPEN_MS);
    const r = indexedDB.open(NAME, 1);
    r.onupgradeneeded = () => STORES.forEach((s) => r.result.createObjectStore(s));
    r.onerror = () => (clearTimeout(timer), reject(r.error));
    r.onsuccess = () => (clearTimeout(timer), resolve(r.result));
  });
}

export class Vault {
  /** Marks this page as the one that writes. A page that finds another mark stops writing. */
  readonly #me = `${Date.now()}-${Math.random()}`;
  readonly #onTakenOver: () => void;
  #db: IDBDatabase | null = null;
  #claimed = false;
  /** True when there was no storage at the start. It is not tried again: its data and this page's would mix. */
  #offline = false;
  #lost = false;
  #waiting = new Batch();
  #writing: Batch | null = null;
  #flush: Promise<void> | null = null;
  #trouble: Trouble | null = null;
  #triedAt = 0;

  private constructor(onTakenOver: () => void) {
    this.#onTakenOver = onTakenOver;
  }

  /** Never fails: without storage it keeps everything in memory and says so in `note`. */
  static async open(onTakenOver: () => void): Promise<Vault> {
    const v = new Vault(onTakenOver);
    try {
      await v.#connect();
      await v.flush();
    } catch (e) {
      v.#offline = true;
      v.#trouble = e instanceof Silent ? "silent" : "blocked";
    }
    return v;
  }

  /** Why changes are not being saved, or null when they are. */
  get trouble(): Trouble | null {
    return this.#trouble;
  }
  get note(): string | null {
    return this.#trouble && NOTES[this.#trouble];
  }

  /** Everything saved so far, including what is still on its way to the disk. */
  async load(): Promise<Saved> {
    const docs = new Map<string, [string, string, string]>();
    let audit: string[] = [];
    let blobs = new Set<string>();
    const db = await this.#connect().catch(() => null);
    if (db) {
      const tx = db.transaction(["docs", "blobs", "audit"], "readonly");
      const [keys, texts, log, names] = await Promise.all([
        done(tx.objectStore("docs").getAllKeys()),
        done(tx.objectStore("docs").getAll()),
        done(tx.objectStore("audit").getAll()),
        done(tx.objectStore("blobs").getAllKeys()),
      ]);
      keys.forEach((k, i) => {
        const [collection, id] = k as [string, string];
        docs.set(`${collection}\n${id}`, [collection, id, texts[i] as string]);
      });
      audit = log as string[];
      blobs = new Set(names as string[]);
    }
    for (const b of [this.#writing, this.#waiting]) {
      if (!b) continue;
      if (b.erased) {
        docs.clear();
        blobs.clear();
        audit = [];
      }
      for (const [k, d] of b.docs) d.json === null ? docs.delete(k) : docs.set(k, [...d.key, d.json]);
      for (const [k, bytes] of b.blobs) bytes === null ? blobs.delete(k) : blobs.add(k);
      audit.push(...b.audit);
    }
    return { docs: [...docs.values()], audit, blobs: [...blobs] };
  }

  /** The bytes of a saved blob, or null when there is none. */
  async blob(key: string): Promise<Uint8Array | null> {
    for (const b of [this.#waiting, this.#writing]) {
      const bytes = b?.blobs.get(key);
      if (bytes !== undefined) return bytes;
      if (b?.erased) return null;
    }
    const db = await this.#connect();
    return ((await done(db.transaction("blobs").objectStore("blobs").get(key))) as Uint8Array | undefined) ?? null;
  }

  /** Takes over the changes of one request and starts writing them at once. */
  save(changes: readonly Change[], bytes: (key: string) => Uint8Array | null): Promise<void> {
    this.#waiting.add(changes, bytes);
    return this.flush();
  }

  /** Tries again after a failure, but not on every request. */
  retry(): void {
    if (this.#trouble && !this.#offline && Date.now() - this.#triedAt > RETRY_MS) void this.flush();
  }

  /** Resolves when everything is on the disk, or could not be written. Never rejects. */
  flush(): Promise<void> {
    // The first step runs now, not in a later task: the page may be closing.
    this.#flush ??= this.#writeAll().finally(() => (this.#flush = null));
    return this.#flush;
  }

  close(): void {
    this.#lost = true;
    this.#db?.close();
  }

  async #connect(): Promise<IDBDatabase> {
    if (this.#db) return this.#db;
    if (this.#offline) throw new Error("The browser's storage is not available.");
    const db = await openDb();
    // Both happen when the trader clears the browser's data while Traddy is open.
    db.onclose = () => (this.#db = null);
    db.onversionchange = () => (db.close(), (this.#db = null));
    this.#db = db;
    return db;
  }

  async #writeAll(): Promise<void> {
    while (!this.#lost && !this.#offline && (!this.#claimed || !this.#waiting.empty)) {
      const batch = (this.#writing = this.#waiting);
      this.#waiting = new Batch();
      this.#triedAt = Date.now();
      try {
        await this.#write(this.#db ?? (await this.#connect()), batch);
        this.#claimed = true;
        this.#trouble = null;
        this.#writing = null;
      } catch (e) {
        batch.merge(this.#waiting);
        this.#waiting = batch;
        this.#writing = null;
        if (e instanceof TakenOver) {
          this.close();
          this.#onTakenOver();
        } else {
          this.#trouble = e instanceof Cleared ? "cleared" : (e as DOMException | null)?.name === "QuotaExceededError" ? "full" : "refused";
        }
        return;
      }
    }
  }

  /** One batch, one transaction: all of it is on the disk afterwards or nothing is. */
  #write(db: IDBDatabase, batch: Batch): Promise<void> {
    return new Promise((resolve, reject) => {
      let why: Error | null = null;
      const tx = db.transaction(STORES, "readwrite");
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(why ?? tx.error);
      const [docs, blobs, audit, meta] = [tx.objectStore("docs"), tx.objectStore("blobs"), tx.objectStore("audit"), tx.objectStore("meta")];
      if (this.#claimed) {
        const owner = meta.get("owner");
        owner.onsuccess = () => {
          if (owner.result === this.#me) return;
          why = owner.result === undefined ? new Cleared() : new TakenOver();
          tx.abort();
        };
      } else {
        meta.put(this.#me, "owner");
      }
      if (batch.erased) [docs, blobs, audit].forEach((s) => s.clear());
      for (const { key, json } of batch.docs.values()) json === null ? docs.delete(key) : docs.put(json, key);
      for (const [key, bytes] of batch.blobs) bytes === null ? blobs.delete(key) : blobs.put(bytes, key);
      // The engine numbers its log, so the number keeps the order and a repeated write changes nothing.
      for (const json of batch.audit) audit.put(json, (JSON.parse(json) as { seq: number }).seq);
    });
  }
}
