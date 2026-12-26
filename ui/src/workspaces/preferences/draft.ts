import { useSyncExternalStore } from "react";

/* Unsaved edits live outside the components, so looking at another section or workspace does not lose them. */

let drafts: ReadonlyMap<string, unknown> = new Map();
const listeners = new Set<() => void>();
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

function put(key: string, value: unknown): void {
  const next = new Map(drafts);
  if (value === undefined) next.delete(key);
  else next.set(key, value);
  drafts = next;
  for (const l of listeners) l();
}

/** Forgets every unsaved edit, for example after everything was replaced by a backup. */
export function dropDrafts(): void {
  drafts = new Map();
  for (const l of listeners) l();
}

/** Keys that hold an unsaved edit. */
export function useDraftKeys(): ReadonlySet<string> {
  const all = useSyncExternalStore(subscribe, () => drafts);
  return new Set(all.keys());
}

export interface Draft<T> {
  value: T;
  edit: (patch: Partial<T>) => void;
  discard: () => void;
}

/** The saved value with the trader's unsaved edits on top. Editing back to the saved value clears the draft. */
export function useDraft<T extends object>(key: string, saved: T): Draft<T> {
  const held = useSyncExternalStore(subscribe, () => drafts.get(key)) as Partial<T> | undefined;
  return {
    value: { ...saved, ...held },
    edit: (patch) => {
      const next: Partial<T> = { ...(drafts.get(key) as Partial<T> | undefined), ...patch };
      for (const k of Object.keys(next) as (keyof T)[]) if (JSON.stringify(next[k] ?? null) === JSON.stringify(saved[k] ?? null)) delete next[k];
      put(key, Object.keys(next).length > 0 ? next : undefined);
    },
    discard: () => put(key, undefined),
  };
}
