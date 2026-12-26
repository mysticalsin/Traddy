import type { ReadinessItem } from "@/api/types/ReadinessItem";
import { openWith } from "@/lib/handoff";
import { ROUTES } from "@/routes";
import { go } from "@/shell/router";

/** Opens the place where a step is done, on the right page of it. */
export function openStep(item: ReadinessItem): void {
  switch (item.id) {
    case "data":
      return openWith("market", { tab: "data", action: "import" });
    case "limits":
      return openWith("preferences", { section: "limits" });
    case "rules":
      return openWith("library", { tab: "cards" });
    case "instrument":
      return openWith("market", { tab: "instruments" });
    case "calendar":
      return openWith("news", { tab: "calendar", action: "import" });
    case "session":
      return openWith("replay", { tab: "sessions", action: "new" });
  }
  const place = ROUTES.find((r) => r.id === item.route);
  if (place) go(place.id);
}
