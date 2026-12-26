/* One tab at a time owns the saved data. The Web Locks API says who; a broadcast channel lets another tab ask the
   owner to finish its work before it takes over. The mark in the storage (vault.ts) is the last line of defence. */

const NAME = "traddy";

export interface TabEvents {
  /** Another tab is taking over: finish and save. This tab may not touch the data afterwards. */
  yield(): Promise<void>;
}

export class Tabs {
  readonly #events: TabEvents;
  readonly #channel: BroadcastChannel | null;
  #release: (() => void) | null = null;
  #owner = false;

  constructor(events: TabEvents) {
    this.#events = events;
    this.#channel = typeof BroadcastChannel === "function" ? new BroadcastChannel(NAME) : null;
    this.#channel?.addEventListener("message", (e) => e.data === "yield" && void this.#giveUp());
  }

  /** `true`: this tab may work. `false`: another tab has the data. `null`: this browser cannot tell. */
  async claim(): Promise<boolean | null> {
    const owned = await this.#tryLock({ ifAvailable: true });
    // Without locks another tab may be at work: ask it to finish first, in case it is there.
    if (owned === null) await this.#ask(300);
    this.#owner = owned !== false;
    return owned;
  }

  /** Takes the data over from whichever tab has it. */
  async takeOver(): Promise<void> {
    // The other tab may be closed by now. Then there is nobody to wait for.
    if (!(await this.#tryLock({ ifAvailable: true }))) {
      await this.#ask(4_000);
      await this.#tryLock({ steal: true });
    }
    this.#owner = true;
  }

  /** Lets go without being asked, for example after another tab turned out to have taken over. */
  release(): void {
    this.#owner = false;
    this.#release?.();
    this.#release = null;
  }

  async #giveUp(): Promise<void> {
    if (!this.#owner) return;
    this.#owner = false;
    await this.#events.yield();
    this.release();
    this.#channel?.postMessage("yielded");
  }

  #ask(patience: number): Promise<void> {
    return new Promise((resolve) => {
      const channel = this.#channel;
      if (!channel) return resolve();
      const finish = () => {
        clearTimeout(timer);
        channel.removeEventListener("message", heard);
        resolve();
      };
      const heard = (e: MessageEvent) => e.data === "yielded" && finish();
      const timer = setTimeout(finish, patience);
      channel.addEventListener("message", heard);
      channel.postMessage("yield");
    });
  }

  /** Null where there are no locks: old browsers, and pages without an origin (which share no storage either). */
  #tryLock(options: LockOptions): Promise<boolean | null> {
    return navigator.locks ? this.#lock(options).catch(() => null) : Promise.resolve(null);
  }

  /** Holds the lock until it is released, taken away, or the page is gone. */
  #lock(options: LockOptions): Promise<boolean> {
    return new Promise((resolve, reject) => {
      let mine: (() => void) | null = null;
      navigator.locks
        .request(NAME, options, (lock) => {
          resolve(lock !== null);
          return lock ? new Promise<void>((r) => (this.#release = mine = r)) : undefined;
        })
        .catch((e: unknown) => {
          // Rejected before it was granted: no locks here. Afterwards: another tab took it without waiting.
          reject(e);
          if (mine && this.#release === mine) {
            this.release();
            void this.#events.yield();
          }
        });
    });
  }
}
