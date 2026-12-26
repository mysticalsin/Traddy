import { type ReactNode, useEffect, useRef, useSyncExternalStore } from "react";

export interface Command {
  id: string;
  /** Starts with a verb: "Load sample data". */
  label: string;
  /** Extra words the search should find. */
  keywords?: string;
  hint?: string;
  /** Combo shown beside it. Register the key itself with useHotkeys. */
  combo?: string;
  icon?: ReactNode;
  run: () => void;
}

let sets: ReadonlyArray<{ group: string; commands: readonly Command[] }> = [];
const listeners = new Set<() => void>();
const publish = (next: typeof sets) => {
  sets = next;
  for (const l of listeners) l();
};

/** Adds commands to the palette while the component is mounted. `group` is the heading, usually the workspace name. */
export function useCommands(group: string, commands: readonly Command[]): void {
  const latest = useRef(commands);
  latest.current = commands;
  const signature = commands.map((c) => `${c.id}|${c.label}|${c.hint ?? ""}|${c.combo ?? ""}`).join("\n");
  useEffect(() => {
    const set = {
      group,
      commands: latest.current.map((c) => ({ ...c, run: () => latest.current.find((x) => x.id === c.id)?.run() })),
    };
    publish([...sets, set]);
    return () => publish(sets.filter((x) => x !== set));
  }, [group, signature]);
}

/** Every registered set, newest first, so the open workspace leads. */
export function useCommandSets(): typeof sets {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => sets,
  );
}
