/** The places inside Preferences, in the order a new trader needs them. */
export const SECTIONS = [
  { id: "limits", label: "Risk limits", blurb: "What a paper order may never exceed" },
  { id: "paper", label: "Paper account", blurb: "Balance, costs and risk for new sessions" },
  { id: "display", label: "Display", blurb: "Theme, time zone and chart colours" },
  { id: "models", label: "Models", blurb: "Advice from programs on this computer" },
  { id: "tools", label: "Agent tools", blurb: "Let another program read and suggest" },
  { id: "audit", label: "Audit log", blurb: "What was done, by whom and when" },
  { id: "data", label: "Data and backup", blurb: "Where it lives, copies and restore" },
  { id: "performance", label: "Performance", blurb: "How fast this computer runs the engine" },
  { id: "about", label: "About", blurb: "Version, paper only, licences" },
] as const;

export type SectionId = (typeof SECTIONS)[number]["id"];

/** Other words a link may use for a section. */
const ALSO: Record<string, SectionId> = {
  risk: "limits",
  costs: "paper",
  account: "paper",
  theme: "display",
  chart: "display",
  colours: "display",
  providers: "models",
  mcp: "tools",
  agents: "tools",
  backup: "data",
  storage: "data",
  latency: "performance",
  licences: "about",
};

export function sectionFrom(text: string | undefined): SectionId | null {
  const hit = SECTIONS.find((x) => x.id === text);
  return hit ? hit.id : (ALSO[text ?? ""] ?? null);
}
