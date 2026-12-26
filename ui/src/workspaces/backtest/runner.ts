import { useSyncExternalStore } from "react";
import { type Experiment, refreshAll, rpc, RpcError } from "@/api";
import { toast } from "@/kit";
import { openWith } from "@/lib/handoff";
import { readStored, writeStored } from "@/lib/storage";

/* Drives research.advance outside React, so a run goes on while the trader works somewhere else in Traddy. After a
   reload the Backtest workspace picks up the runs this browser had started. */

export interface Step {
  label: string;
  at: number;
  /** How long the engine worked on it. */
  ms: number;
}

export interface Run {
  id: string;
  driving: boolean;
  experiment: Experiment | null;
  steps: readonly Step[];
  error: RpcError | null;
}

const KEY = "backtest.driving";
/** One request should stay short enough that cancelling and other screens never wait long. */
const FAST = 150;
const SLOW = 600;
const MOST_UNITS = 8;

let runs: ReadonlyMap<string, Run> = new Map();
const listeners = new Set<() => void>();
const publish = (id: string, change: Partial<Run>) => {
  const before = runs.get(id) ?? { id, driving: false, experiment: null, steps: [], error: null };
  runs = new Map(runs).set(id, { ...before, ...change });
  for (const l of listeners) l();
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

export function useRun(id: string): Run | undefined {
  return useSyncExternalStore(subscribe, () => runs.get(id));
}
export function useRuns(): ReadonlyMap<string, Run> {
  return useSyncExternalStore(subscribe, () => runs);
}

export const isOver = (status: Experiment["status"]) => status === "done" || status === "failed" || status === "canceled";

const remember = (id: string, on: boolean) => {
  const now = readStored<string[]>(KEY, []).filter((x) => x !== id);
  writeStored(KEY, on ? [...now, id] : now);
};

/** Picks up the runs this browser was driving before a reload. */
export function resumeRuns(): void {
  for (const id of readStored<string[]>(KEY, [])) void drive(id);
}

/** Set by the page while a report is on screen, so its reader is not told what they can already see. */
let watching: string | null = null;
export function watch(id: string | null): void {
  watching = id;
}

export async function drive(id: string, name = "The experiment"): Promise<void> {
  if (runs.get(id)?.driving) return;
  publish(id, { driving: true, error: null });
  remember(id, true);
  let units = 1;
  let title = name;
  try {
    for (;;) {
      const before = performance.now();
      const at = Date.now();
      const label = runs.get(id)?.experiment?.progress.label;
      const e = await rpc("research.advance", { id, units });
      const ms = performance.now() - before;
      title = e.config.name;
      const steps = runs.get(id)?.steps ?? [];
      const last = steps[steps.length - 1];
      const step = { label: label ?? "Setting up", at, ms };
      publish(id, { experiment: e, steps: last?.label === step.label ? [...steps.slice(0, -1), { ...last, ms: last.ms + ms }] : [...steps, step] });
      if (isOver(e.status)) {
        if (watching !== id && e.status !== "canceled")
          toast(e.status === "done" ? `${title} has finished` : `${title} failed`, e.status === "done" ? "done" : "error", {
            label: "Open report",
            run: () => openWith("backtest", { experimentId: id }),
          });
        break;
      }
      if (ms < FAST) units = Math.min(MOST_UNITS, units * 2);
      else if (ms > SLOW) units = Math.max(1, Math.floor(units / 2));
      // A breath between requests, so clicks and other screens get their turn.
      await new Promise((r) => setTimeout(r, 0));
    }
    remember(id, false);
    publish(id, { driving: false });
  } catch (e) {
    const error = e instanceof RpcError ? e : new RpcError({ code: "client", message: String(e), hint: null });
    // While the engine is away the run stays remembered, so the next visit tries again.
    if (error.code !== "offline") remember(id, false);
    publish(id, { driving: false, error });
    if (watching !== id) toast(`${title} stopped: ${error.message}`, "error", { label: "Open run", run: () => openWith("backtest", { experimentId: id }) });
  }
  refreshAll();
}
