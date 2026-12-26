import type { Estimate, Experiment, ExperimentSummary, GateCheck, PerfStats, Reproduction } from "@/api";
import { formatDuration, formatR, MISSING } from "@/lib/format";

/* The sentences of the lab. They put the engine's own numbers and checks into words and decide nothing themselves. */

export type Tone = "warn" | "danger" | undefined;

export const TF_MS = { M1: 60_000, M5: 300_000, M15: 900_000, M30: 1_800_000, H1: 3_600_000, H4: 14_400_000, D1: 86_400_000 } as const;
export const TF_WORD = { M1: "1-minute", M5: "5-minute", M15: "15-minute", M30: "30-minute", H1: "1-hour", H4: "4-hour", D1: "daily" } as const;

export const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

/** "−0.21R to +0.05R" */
export const span = (e: Estimate) => `${formatR(e.low)} to ${formatR(e.high)}`;
export const spansZero = (e: Pick<Estimate, "low" | "high">) => e.low <= 0 && e.high >= 0;

export const checkOf = (e: Experiment, id: string): GateCheck | undefined => e.gate.checks.find((c) => c.id === id);
export const tally = (checks: readonly GateCheck[]) => ({
  passed: checks.filter((c) => c.pass === true).length,
  failed: checks.filter((c) => c.pass === false).length,
  open: checks.filter((c) => c.pass !== true && c.pass !== false).length,
});

/** The result the promotion checks judge: all walk-forward tests joined, or validation where there were none. */
export function outOfSample(e: Experiment): { stats: PerfStats; source: string } | null {
  if (e.report?.walk_forward_total) return { stats: e.report.walk_forward_total, source: "walk-forward tests, joined" };
  const v = e.report?.segments.find((s) => s.name === "validation");
  return v ? { stats: v.stats, source: "validation" } : null;
}

export interface Verdict {
  word: string;
  sentence: string;
  tone: Tone;
}

export function verdictOf(e: Experiment): Verdict {
  if (e.status === "failed") return { word: "Failed", sentence: "The run failed, so it proves nothing.", tone: "danger" };
  if (e.status === "canceled") return { word: "Cancelled", sentence: "Cancelled before it finished. It stays on record.", tone: undefined };
  if (e.status !== "done") return { word: "Running", sentence: "Still running.", tone: undefined };
  if (e.gate.status === "promoted") return { word: "Promoted", sentence: "Promoted. Every check passed and a person approved it.", tone: undefined };
  if (e.gate.status === "eligible") return { word: "Ready", sentence: "Every check passes. A person can now approve it.", tone: undefined };
  if (e.provenance === "synthetic") return { word: "Not evidence", sentence: "This can never count as evidence. The data is synthetic.", tone: "warn" };
  const oos = outOfSample(e);
  if (!oos || oos.stats.n === 0) return { word: "No trades", sentence: "It never traded out of sample, so there is nothing to judge.", tone: undefined };
  if (e.holdout.result && checkOf(e, "holdout")?.pass === false) return { word: "Not proven", sentence: "Not proven. It did not hold up on the sealed holdout.", tone: "danger" };
  const r = oos.stats.expectancy_r;
  if (r && r.high < 0) return { word: "Loses", sentence: "It loses money after costs.", tone: "danger" };
  if (checkOf(e, "oos_trades")?.pass === false) return { word: "Too few trades", sentence: "Too few trades to tell. This is not proof of anything yet.", tone: undefined };
  if (!r || spansZero(r)) return { word: "Not proven", sentence: "Not proven. The average trade could still be zero or worse.", tone: undefined };
  const t = tally(e.gate.checks);
  return {
    word: "Not proven",
    sentence: t.failed ? `Promising, but not proven. ${count(t.failed, "check")} ${t.failed === 1 ? "fails" : "fail"}.` : `Promising, but not proven. ${count(t.open, "check")} ${t.open === 1 ? "is" : "are"} still open.`,
    tone: undefined,
  };
}

/** The short form for the registry, from the few figures a summary row holds. */
export function rowVerdict(x: ExperimentSummary): Verdict {
  const v = (word: string, sentence: string, tone?: Tone): Verdict => ({ word, sentence, tone });
  if (x.status === "failed") return v("Failed", "The run stopped with an error", "danger");
  if (x.status === "canceled") return v("Cancelled", "Stopped by hand");
  if (x.status === "queued") return v("Waiting", "Registered, not started");
  if (x.status === "running") return v("Running", "Not finished");
  if (x.gate === "promoted") return v("Promoted", "Approved by a person");
  if (x.gate === "eligible") return v("Ready to promote", "Every check passes");
  if (x.provenance === "synthetic") return v("Not evidence", "Synthetic data can never count", "warn");
  if (x.n === 0 || !x.expectancy_r) return v("No trades", "Nothing to judge");
  if (x.expectancy_r.high < 0) return v("Loses", "The whole interval is below zero", "danger");
  return v("Not proven", spansZero(x.expectancy_r) ? "The interval includes zero" : "Checks are still missing");
}

/** Runs of the same strategy on the same data belong to one family: each one is another try. */
export const familyOf = (x: Pick<ExperimentSummary, "strategy_name" | "dataset_id">) => `${x.strategy_name}|${x.dataset_id}`;

/** Every try charged against this experiment: earlier ones on the same data, plus its own. */
export const trialsOf = (e: Experiment): number => e.report?.sweep?.trials ?? (e.prior_trials ?? 0) + e.config.sweep.reduce((n, a) => n * a.values.length, 1);

/** Chance that at least one of `n` worthless tries clears the usual one-in-twenty bar. */
export const luck = (n: number) => 1 - 0.95 ** n;

export const pct = (v: number | null | undefined, decimals = 0) => (v === null || v === undefined || !Number.isFinite(v) ? MISSING : `${v < 0 ? "\u2212" : ""}${Math.abs(v).toFixed(decimals)}%`);

export const barsAsTime = (bars: number, tf: keyof typeof TF_MS) => formatDuration(bars * TF_MS[tf]);

/** What repeating a run showed. The engine also hashes the stored report again, so equal hashes alone are not a match. */
export function reproductionOf(r: Reproduction): string {
  if (r.equal) return "Reproduced: the second run gave the same hash";
  return r.first_hash === r.second_hash ? "The second run gave the same hash, but the stored report no longer matches it" : "Not reproduced: the second run gave a different hash";
}

export const shortHash = (h: string | null | undefined) => (h ? h.slice(0, 12) : MISSING);

const EXIT_WORD: Record<string, string> = {
  stop: "Stop",
  target: "Target",
  manual: "By hand",
  time_stop: "Time stop",
  trail: "Trailing stop",
  kill_switch: "Kill switch",
  session_end: "End of range",
  reported: "Reported",
};
export const exitWord = (r: string) => EXIT_WORD[r] ?? r;
const PART_WORD: Record<string, string> = { train: "Training", validation: "Validation", holdout: "Holdout" };
export const partWord = (p: string) => PART_WORD[p] ?? p;
/** The engine puts the part in front of each trade id: "train-12". */
export const partOf = (tradeId: string) => tradeId.split("-")[0] ?? "";
