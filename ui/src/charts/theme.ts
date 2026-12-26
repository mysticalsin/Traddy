import { useSyncExternalStore } from "react";

export type ThemeName = "dark" | "light";

const read = (): ThemeName => (document.documentElement.dataset.theme === "light" ? "light" : "dark");

function subscribe(cb: () => void) {
  const o = new MutationObserver(cb);
  o.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  return () => o.disconnect();
}

/** The current shell theme. Components using it render again when `data-theme` changes. */
export const useThemeName = (): ThemeName => useSyncExternalStore(subscribe, read, () => "dark");
