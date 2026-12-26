import { useCallback, useState } from "react";

/** localStorage that never throws. Where the browser blocks it, values last until the page closes. */
const memory = new Map<string, string>();
const PREFIX = "traddy:";

export function readStored<T>(key: string, fallback: T): T {
  let raw: string | null = null;
  try {
    raw = globalThis.localStorage.getItem(PREFIX + key);
  } catch {
    // blocked storage: the memory copy below answers
  }
  raw ??= memory.get(key) ?? null;
  if (raw === null) return fallback;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function writeStored<T>(key: string, value: T): void {
  const raw = JSON.stringify(value);
  memory.set(key, raw);
  try {
    globalThis.localStorage.setItem(PREFIX + key, raw);
  } catch {
    // blocked or full: the memory copy still serves this visit
  }
}

export function removeStored(key: string): void {
  memory.delete(key);
  try {
    globalThis.localStorage.removeItem(PREFIX + key);
  } catch {
    // nothing was stored
  }
}

/** useState that survives a reload. */
export function useStored<T>(key: string, fallback: T): [T, (value: T) => void] {
  const [value, setValue] = useState<T>(() => readStored(key, fallback));
  const set = useCallback(
    (next: T) => {
      setValue(next);
      writeStored(key, next);
    },
    [key],
  );
  return [value, set];
}
