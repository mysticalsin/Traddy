import { useEffect } from "react";
import { type Hotkey, useHotkeys } from "@/lib/hotkeys";

/* Space and the arrow keys mean something to buttons, tabs, sliders and radio buttons. While one of those has the
   focus the key belongs to it, so the desk's shortcut must not see it. */
function ownsKey(e: KeyboardEvent): boolean {
  const t = e.target;
  if (!(t instanceof HTMLElement)) return false;
  if (e.key === " ") return t.closest('button, a, summary, input, [role="button"], [role="menuitem"], [role="slider"]') !== null;
  if (e.key.startsWith("Arrow")) return t.closest('input, [role="tablist"], [role="menu"], [role="separator"], [role="slider"]') !== null;
  return false;
}
const guard = (e: KeyboardEvent) => ownsKey(e) && e.stopPropagation();

/** Shortcuts of the desk. They pause while a control that needs the same key has the focus. */
export function useDeskKeys(keys: readonly Hotkey[]): void {
  useEffect(() => {
    // The shortcut listener sits on the window, one level further out.
    document.addEventListener("keydown", guard);
    return () => document.removeEventListener("keydown", guard);
  }, []);
  useHotkeys(keys);
}
