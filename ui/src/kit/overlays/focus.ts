import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

const FOCUSABLE = 'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

export function focusables(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.tabIndex >= 0 && el.checkVisibility());
}

/** Keeps Tab inside `root`. */
export function trapTab(e: KeyboardEvent, root: HTMLElement | null): void {
  if (e.key !== "Tab" || !root) return;
  e.stopPropagation();
  const all = focusables(root);
  const first = all[0];
  const last = all[all.length - 1];
  const active = document.activeElement;
  if (!first || !last) {
    e.preventDefault();
    root.focus();
  } else if (e.shiftKey && (active === first || active === root)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && active === last) {
    e.preventDefault();
    first.focus();
  }
}

const openModals: HTMLElement[] = [];
function syncInert() {
  const app = document.getElementById("root");
  if (app) app.inert = openModals.length > 0;
  openModals.forEach((el, i) => {
    el.inert = i < openModals.length - 1;
  });
}

/** While open: focus moves in, everything behind is inert, and focus returns to where it was on close. */
export function useModal(open: boolean, root: RefObject<HTMLElement | null>, box: RefObject<HTMLElement | null>): void {
  const cameFrom = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const el = root.current;
    if (!open || !el) return;
    cameFrom.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    openModals.push(el);
    syncInert();
    const inside = box.current;
    if (inside && !inside.contains(document.activeElement)) (inside.querySelector<HTMLElement>("[data-autofocus]") ?? focusables(inside)[0] ?? inside).focus();
    return () => {
      openModals.splice(openModals.indexOf(el), 1);
      syncInert();
      cameFrom.current?.focus();
    };
  }, [open, root, box]);
}
