import { useEffect, useRef, useSyncExternalStore } from "react";

/** Keyboard shortcuts. A combo is "mod+k", "shift+arrowleft", "?" or "1". `mod` is Cmd on a Mac, Ctrl elsewhere.
 *  The newest registration wins, so a workspace can take a key over while it is open. */
export interface Hotkey {
  combo: string;
  /** What it does, for the shortcut sheet. */
  label: string;
  /** Heading in the shortcut sheet. */
  group: string;
  run: (e: KeyboardEvent) => void;
  /** Also fire while the caret is in a text field. Defaults to true for combos with `mod`. */
  inFields?: boolean;
}

let list: readonly Hotkey[] = [];
const listeners = new Set<() => void>();
function setList(next: readonly Hotkey[]) {
  list = next;
  for (const l of listeners) l();
}

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent);

type KeyLike = Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

export function matches(combo: string, e: KeyLike, mac = isMac): boolean {
  // "+" itself is a valid key, so split only between characters
  const parts = combo.toLowerCase().split(/(?<=.)\+(?=.)/);
  const key = parts.pop();
  const mod = mac ? e.metaKey : e.ctrlKey;
  const otherMod = mac ? e.ctrlKey : e.metaKey;
  if (otherMod || mod !== parts.includes("mod") || e.altKey !== parts.includes("alt")) return false;
  const pressed = e.key === " " ? "space" : e.key.toLowerCase();
  // Shift is part of typing "?", so it only counts where the combo names it or the key is a letter or a named key.
  const shiftMatters = parts.includes("shift") || /^([a-z]|.{2,})$/.test(key ?? "");
  if (shiftMatters && e.shiftKey !== parts.includes("shift")) return false;
  return pressed === key;
}

function inField(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  return target instanceof HTMLInputElement && !["checkbox", "radio", "button", "range"].includes(target.type);
}

function onKeyDown(e: KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing) return;
  // An open dialog owns the keyboard.
  const dialogOpen = document.querySelector('[role="dialog"][aria-modal="true"]') !== null;
  for (let i = list.length - 1; i >= 0; i--) {
    const h = list[i];
    if (!h || !matches(h.combo, e)) continue;
    const global = h.combo.startsWith("mod+");
    if (dialogOpen && !global) return;
    if (inField(e.target) && !(h.inFields ?? global)) return;
    e.preventDefault();
    h.run(e);
    return;
  }
}

/** Registers shortcuts while the component is mounted. They appear in the "?" sheet by themselves. */
export function useHotkeys(keys: readonly Hotkey[]): void {
  const latest = useRef(keys);
  latest.current = keys;
  const signature = keys.map((k) => `${k.combo}|${k.label}|${k.group}|${k.inFields ?? ""}`).join("\n");
  useEffect(() => {
    const mine = latest.current.map((k, i) => ({ ...k, run: (e: KeyboardEvent) => latest.current[i]?.run(e) }));
    if (list.length === 0) window.addEventListener("keydown", onKeyDown);
    setList([...list, ...mine]);
    return () => {
      setList(list.filter((k) => !mine.includes(k)));
      if (list.length === 0) window.removeEventListener("keydown", onKeyDown);
    };
  }, [signature]);
}

/** Everything registered right now, for the shortcut sheet. */
export function useHotkeyList(): readonly Hotkey[] {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => list,
  );
}

/** True while a key opens a place. The open place may use the same key for something else, and then no hint may promise it. */
export function useOpensPlace(combo: string): boolean {
  return useHotkeyList().findLast((k) => k.combo === combo)?.group === "Places";
}

const NAMES: Record<string, string> = {
  arrowleft: "←",
  arrowright: "→",
  arrowup: "↑",
  arrowdown: "↓",
  escape: "Esc",
  enter: "Enter",
  space: "Space",
};

/** "mod+k" as key caps: ["⌘", "K"] or ["Ctrl", "K"]. */
export function comboCaps(combo: string, mac = isMac): string[] {
  return combo
    .toLowerCase()
    .split(/(?<=.)\+(?=.)/)
    .map((k) =>
      k === "mod" ? (mac ? "⌘" : "Ctrl") : k === "alt" ? (mac ? "⌥" : "Alt") : k === "shift" ? (mac ? "⇧" : "Shift") : (NAMES[k] ?? (k.length === 1 ? k.toUpperCase() : k[0]?.toUpperCase() + k.slice(1))),
    );
}
