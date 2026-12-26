import { useSyncExternalStore } from "react";
import { readStored, writeStored } from "./storage";

export type Theme = "dark" | "light";
export type ThemeChoice = Theme | "system";

const listeners = new Set<() => void>();
const systemLight = () => window.matchMedia("(prefers-color-scheme: light)");

export function currentTheme(): Theme {
  return document.documentElement.dataset.theme === "light" ? "light" : "dark";
}

function apply(choice: ThemeChoice): void {
  document.documentElement.dataset.theme = choice === "system" ? (systemLight().matches ? "light" : "dark") : choice;
  for (const l of listeners) l();
}

/** Applies and remembers a choice on this device. */
export function setTheme(choice: ThemeChoice): void {
  writeStored("theme", choice);
  apply(choice);
}

export function themeChoice(): ThemeChoice {
  return readStored<ThemeChoice>("theme", currentTheme());
}

/** The theme from Preferences, for a browser where nobody has chosen one yet. */
export function themeFromSettings(choice: ThemeChoice): void {
  if (readStored<ThemeChoice | null>("theme", null) === null) apply(choice);
}

/** Runs before the first paint. A saved choice wins, then whatever the page already carries, then dark. */
export function startTheme(): void {
  apply(themeChoice());
  systemLight().addEventListener("change", () => themeChoice() === "system" && apply("system"));
}

/** The theme on screen. Charts use it to redraw when it changes. */
export function useTheme(): Theme {
  return useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, currentTheme);
}
