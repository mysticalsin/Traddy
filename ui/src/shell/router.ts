import { useSyncExternalStore } from "react";
import { ROUTES, type RouteId } from "@/routes";

/** The hash holds the place and nothing else: "#journal". Unknown places open the command center.
 *  "kit" and "charts" are galleries for people who work on Traddy; the menu does not list them. */
export type Place = RouteId | "kit" | "charts";

function read(): Place {
  const id = window.location.hash.slice(1);
  return id === "kit" || id === "charts" || ROUTES.some((r) => r.id === id) ? (id as Place) : ROUTES[0].id;
}

export function go(place: Place): void {
  if (window.location.hash.slice(1) !== place) window.location.hash = place;
}

export function usePlace(): Place {
  return useSyncExternalStore((l) => {
    window.addEventListener("hashchange", l);
    return () => window.removeEventListener("hashchange", l);
  }, read);
}
