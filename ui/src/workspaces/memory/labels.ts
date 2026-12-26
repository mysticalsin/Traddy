import type { Bank, MemoryItem, SessionName, VolRegime } from "@/api";

export const BANKS: readonly { id: Bank; name: string; holds: string }[] = [
  { id: "paper_trades", name: "Paper trades", holds: "What happened in simulated trades: the setup, and later its result." },
  { id: "wave_examples", name: "Wave examples", holds: "Waves that did what the rules describe." },
  { id: "counterexamples", name: "Counterexamples", holds: "Waves that looked right and failed." },
  { id: "rejected_setups", name: "Rejected setups", holds: "Setups that were turned down, and why." },
  { id: "model_errors", name: "Model errors", holds: "Times a language model was wrong or broke the rules for its answer." },
  { id: "hypotheses", name: "Hypotheses", holds: "Ideas that nobody has tested. They never count as evidence or as rules." },
  { id: "course_evidence", name: "Course evidence", holds: "Passages from imported documents." },
  { id: "approved_rules", name: "Approved rules", holds: "Rules a person approved in the library." },
];
/** Banks that nobody writes by hand. */
export const FILLED_FOR_YOU: readonly Bank[] = ["paper_trades", "course_evidence", "approved_rules"];
export const bankName = (b: Bank): string => BANKS.find((x) => x.id === b)?.name ?? b;

const SESSION: Record<SessionName, string> = {
  asia: "Asia",
  london: "London",
  new_york: "New York",
  london_new_york: "London and New York",
  off_hours: "Off hours",
  closed: "Market closed",
};
const REGIME: Record<VolRegime, string | null> = { quiet: "quiet", normal: "normal volatility", elevated: "elevated volatility", extreme: "extreme volatility", unknown: null };

/** A note an outside program sent. It must not pass for the trader's own words, whatever it says. */
export const fromTool = (i: MemoryItem) => i.tags.includes("written by a tool");

/** Where and when an item applies, in a few words. */
export function context(i: MemoryItem, symbol: (id: string) => string): string[] {
  return [i.instrument_id && symbol(i.instrument_id), i.direction, i.market_session && SESSION[i.market_session], i.regime && REGIME[i.regime], i.tf].filter((x): x is string => Boolean(x));
}

const STATUS: Record<string, string> = { open: "Open question", supported: "Supported", refuted: "Refuted", approved: "Approved", rejected: "Rejected" };
export const statusWord = (s: string | null | undefined): string => STATUS[s ?? "open"] ?? String(s);

export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
