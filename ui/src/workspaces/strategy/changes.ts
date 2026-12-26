import type { SpecChange } from "@/api/types/SpecChange";
import { KINDS, percentOf, TF_LABEL } from "./vocabulary";

export interface Change {
  what: string;
  before: string | null;
  after: string | null;
}
export interface ChangeGroup {
  /** A heading: a part of the strategy, or a rule in words. */
  title: string;
  /** A rule that exists on one side only. */
  whole?: "added" | "removed";
  lines: Change[];
}

const PARTS: Record<string, string> = { name: "Name", description: "Description", notes: "Notes", side: "Direction", base_tf: "Bar length", entry: "Order", stop: "Stop", target: "Target", management: "Manage", risk_pct: "Risk" };
const FIELDS: Record<string, string> = {
  type: "Kind",
  tf: "Bar length",
  offset_atr: "Distance, ATR",
  expires_bars: "Kept for, bars",
  multiple: "Distance, ATR",
  buffer_atr: "Room, ATR",
  r: "Target, R",
  min_r: "At least, R",
  breakeven_at_r: "Breakeven at, R",
  trail_atr: "Trailing distance, ATR",
  time_stop_bars: "Time stop, bars",
  max_trades_per_day: "Most trades per day",
  cite: "Source",
  note: "Note",
  group: "Part of",
  risk_pct: "Percent of equity",
};
for (const k of Object.values(KINDS)) for (const f of k.fields) FIELDS[f.key] ??= f.name;

const VALUES: Record<string, string> = {
  ...TF_LABEL,
  both: "longs and shorts",
  long: "longs only",
  short: "shorts only",
  market: "next bar's open",
  limit: "limit order",
  stop: "stop order",
  atr: "fixed distance",
  swing: "beyond the last swing",
  wave_correction: "beyond the wave's correction",
  r_multiple: "multiple of the risk",
  next_level: "next level in the way",
};
for (const k of Object.values(KINDS)) for (const f of k.fields) for (const c of f.choices ?? []) VALUES[c.value] ??= c.label;

function read(field: string, v: string | null | undefined): string | null {
  if (v == null) return null;
  if (field === "name" || field === "description" || field === "notes" || field === "note" || field === "cite") return v || "empty";
  if (field === "min_frac" || field === "max_frac") return `${percentOf(Number(v))}%`;
  return v.split(", ").map((x) => VALUES[x] ?? x).join(", ") || "none";
}

/** Turns the engine's list of paths into headings and lines a reader can follow. `words` names rules by id. */
export function readable(changes: readonly SpecChange[], words: Map<string, string>): ChangeGroup[] {
  const groups = new Map<string, ChangeGroup>();
  const group = (key: string, title: string) => {
    let g = groups.get(key);
    if (!g) groups.set(key, (g = { title, lines: [] }));
    return g;
  };
  for (const c of changes) {
    const rule = /^rule (.+?)(?:\.(cite|note|group|[a-z_]+))?$/.exec(c.path);
    if (rule) {
      const [, id = "", field] = rule;
      const g = group(`rule ${id}`, words.get(id) ?? c.after ?? c.before ?? id);
      if (field) {
        const place = (v: string | null | undefined) => (v == null ? null : v === "top" ? "the main list" : (words.get(v) ?? v));
        g.lines.push(field === "group" ? { what: "Part of", before: place(c.before), after: place(c.after) } : { what: FIELDS[field] ?? field, before: read(field, c.before), after: read(field, c.after) });
      } else if (c.before != null && c.after != null) g.lines.push({ what: "Condition", before: c.before, after: c.after });
      else {
        g.whole = c.after != null ? "added" : "removed";
        g.title = c.after ?? c.before ?? g.title;
      }
      continue;
    }
    const [part = "", field = part] = c.path.split(".");
    const g = group(part, PARTS[part] ?? part);
    g.lines.push({ what: field === part ? (FIELDS[part] ?? "") : (FIELDS[field] ?? field), before: read(field, c.before), after: read(field, c.after) });
  }
  return [...groups.values()];
}

