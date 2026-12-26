import type { CardStatus, Citation, RuleCard, Source, SourceStatus } from "@/api";
import type { Numbers } from "./drawings/scenes";

/** Rising waves need every other gating rule; falling waves need this one as well. */
const MIRROR = "icc.bearish";
/** The order in which the parts happen on a chart. */
const ORDER = ["icc.swing", "icc.indication", "icc.correction", "icc.continuation", "icc.invalidation", "icc.expiry", MIRROR, "icc.news_blackout"];

export const STATUS: Record<CardStatus, string> = {
  draft: "Draft",
  in_review: "In review",
  approved: "Approved",
  rejected: "Rejected",
  superseded: "Replaced",
};
export const VERDICT = { agree: "Agrees", disagree: "Disagrees", unsure: "Unsure" } as const;

export interface Groups {
  required: RuleCard[];
  mirror: RuleCard | undefined;
  others: RuleCard[];
  /** Everything in reading order. */
  all: RuleCard[];
}

export function group(cards: readonly RuleCard[]): Groups {
  const rank = (c: RuleCard) => (ORDER.indexOf(c.id) + ORDER.length + 1) % (ORDER.length + 1);
  const sorted = [...cards].sort((a, b) => rank(a) - rank(b) || a.title.localeCompare(b.title));
  const required = sorted.filter((c) => c.gates_proposals && c.id !== MIRROR);
  const mirror = sorted.find((c) => c.id === MIRROR);
  const others = sorted.filter((c) => !required.includes(c) && c !== mirror);
  return { required, mirror, others, all: [...required, ...(mirror ? [mirror] : []), ...others] };
}

export const isApproved = (c: RuleCard | undefined) => c?.status === "approved";
export const waiting = (g: Groups) => g.required.filter((c) => !isApproved(c));

/** What a rule decides for the engine, in a few words. */
const SETTLES: Record<string, string> = {
  "icc.swing": "Which highs and lows count as structure",
  "icc.indication": "When a wave may begin",
  "icc.correction": "How far a pullback must go, and may go",
  "icc.continuation": "Which close confirms the wave",
  "icc.invalidation": "When the wave is over",
  "icc.expiry": "How long the wave may take",
  [MIRROR]: "Whether falling waves may be proposed",
  "icc.news_blackout": "When no new trade is allowed around news",
};
export const settles = (c: RuleCard) => SETTLES[c.id] ?? "";

export function unlocks(c: RuleCard, g: Groups): string {
  const done = g.required.filter(isApproved).length;
  const all = g.required.length;
  if (c.id === MIRROR)
    return `Paper proposals for falling waves, once the ${all} definitions before it are approved as well. Until then falling waves are tracked and never proposed.`;
  if (g.required.includes(c))
    return done === all
      ? `All ${all} definitions are approved, so a confirmed rising wave may lead to a paper proposal. Withdraw this one and proposals stop.`
      : `Nothing by itself. A confirmed wave may lead to a paper proposal only when all ${all} definitions are approved. ${done === 0 ? "None is yet." : `${done} of ${all} are.`}`;
  if (c.id === "icc.news_blackout") return "Nothing waits for it. The window protects from the start, approved or not.";
  return "Nothing in the wave engine. It is kept as reviewed knowledge that reviewers and lessons can cite.";
}

/** What moving a number does. Only for numbers the engine reads. */
const EFFECT: Record<string, { up: string; down: string }> = {
  swing_left: { up: "Fewer, more prominent swings.", down: "More swings, many of them noise." },
  swing_right: { up: "Surer swings that are known later.", down: "Swings are known sooner and fail more often." },
  min_retrace_frac: { up: "Shallow pullbacks no longer count, so fewer waves.", down: "Short pauses count as corrections." },
  max_retrace_frac: { up: "Pullbacks that nearly erase the leg still count.", down: "Deep pullbacks end the wave sooner." },
  correction_expiry_bars: { up: "Slow corrections are still accepted.", down: "Only quick corrections are accepted." },
  continuation_expiry_bars: { up: "The confirmation may come late.", down: "The confirmation has to come soon." },
  news_blackout_min: { up: "Longer without new trades around a release.", down: "Trades closer to a release become possible." },
};
export const effect = (key: string) => EFFECT[key];

const asPercent = (unit: string) => unit === "of the leg";
export function formatParam(value: number, unit: string): string {
  if (asPercent(unit)) return `${Math.round(value * 100)}% of the leg`;
  const n = Number(value.toFixed(4));
  return n === 1 && unit.endsWith("s") ? `1 ${unit.slice(0, -1)}` : `${n} ${unit}`;
}

/** The bare figure, for places where the label already says what is counted. */
export const figure = (value: number, unit: string) => (asPercent(unit) ? `${Math.round(value * 100)}%` : String(Number(value.toFixed(4))));

export const numbers = (cards: readonly RuleCard[]): Numbers => Object.fromEntries(cards.flatMap((c) => c.params.map((p) => [p.key, p.value])));

/** A quote with an address in an imported document. */
export const isExact = (c: Citation) => Boolean(c.document_id && c.locator.trim() && c.quote.trim());

export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

export const SOURCE_STATUS: Record<SourceStatus, string> = { missing: "Missing", located: "Located, not here", imported: "Imported" };
export const SOURCE_KINDS = ["course", "manual", "workbook", "notes", "recording", "article", "other"].map((k) => ({ value: k, label: `${k[0]?.toUpperCase()}${k.slice(1)}` }));

/** Status words of the engine describe what was stored; a document that names the source counts as well. */
export function sourceIsHere(s: Source, documents: ReadonlyArray<{ id: string; source_id?: string | null }>): boolean {
  return documents.some((d) => d.source_id === s.id || s.document_ids.includes(d.id));
}

export function absent(s: Source, here: boolean): string {
  if (here) return "Its text is here.";
  if (s.status === "missing")
    return s.kind === "recording"
      ? "The recording was never found. Ask its author for a copy and a transcript."
      : "The original was never found. Ask its author, or look for your own copy.";
  if (s.status === "located")
    return s.kind === "recording"
      ? "The place is known. Make a transcript with timestamps and import it."
      : "The place is known. Export it as text, Markdown or CSV and import it.";
  return "It is marked as imported, but no document names it. Import it again.";
}

let counter = 0;
/** A key for something that exists only on this page. The engine names everything it stores. */
export const pageId = () => `page-${++counter}`;
