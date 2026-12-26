import { createContext, useContext } from "react";
import type { Rule } from "@/api/types/Rule";
import type { RuleCard } from "@/api/types/RuleCard";
import type { SpecIssue } from "@/api/types/SpecIssue";
import type { StrategySpec } from "@/api/types/StrategySpec";
import type { Edit } from "./draft";
import type { Told } from "./live";
import { shownId, update } from "./tree";

/** Whether a rule held at the bar being asked about. Null when that direction was not traced. */
export interface Mark {
  long: boolean | null;
  short: boolean | null;
}

export interface Studio {
  spec: StrategySpec;
  off: readonly string[];
  words: Map<string, Told>;
  issues: readonly SpecIssue[];
  cards: readonly RuleCard[] | undefined;
  marks: Map<string, Mark> | null;
  /** The rule whose details are open. */
  open: string | null;
  setOpen: (id: string | null) => void;
  edit: Edit;
  setOff: (id: string, off: boolean) => void;
  /** Focuses a rule once it is on screen, for one that was just added or moved. */
  reveal: (id: string) => void;
}

export const StudioContext = createContext<Studio | null>(null);
export function useStudio(): Studio {
  const s = useContext(StudioContext);
  if (!s) throw new Error("The rule editor needs a studio around it.");
  return s;
}

export const editRule = (edit: Edit, id: string, f: (r: Rule) => Rule, tag?: string) =>
  edit((s) => ({ ...s, entry_when: update(s.entry_when, id, f) }), tag);

/** The place on the page an issue is about: a rule, or a part such as the stop. */
export function placeOf(spec: StrategySpec, issue: SpecIssue): { rule: string } | { part: string } {
  const rule = shownId(spec.entry_when, issue.at);
  if (rule && rule !== spec.entry_when.id) return { rule };
  const part = issue.at.split(".")[0]!;
  return { part: ["name", "side", "base_tf", "entry", "stop", "target", "management", "risk_pct"].includes(part) ? part : "entry_when" };
}

/** Problems of one place. A missing source has its own mark, so notes are left out. */
export const problemsOf = (issues: readonly SpecIssue[]) => issues.filter((i) => i.level !== "note");
