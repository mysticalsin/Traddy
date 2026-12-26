import { WAVE_LABELS } from "@/charts";
import type { Drill, DrillItem, DrillReveal, WaveState } from "@/api";
import { count } from "../words";

/** The practices the engine can build, in its own words, with what each one trains. */
export const KINDS = [
  { id: "mixed", title: "Mixed decisions", trains: "Breaks, corrections, ranges and failures in any order." },
  { id: "confirmation", title: "Waiting for confirmation", trains: "Waves that are still building. When is there enough to act on?" },
  { id: "wick_breaks", title: "Real breaks and wicks", trains: "A wick through a level against a candle that closes beyond it." },
  { id: "corrections", title: "Judging the correction", trains: "Pullbacks that stop too early, go too deep or are about right." },
  { id: "patience", title: "Standing aside", trains: "Ranges and failed setups, where the answer is to do nothing." },
  { id: "news_windows", title: "Around the news", trains: "Moments close to a release. Needs a news calendar for the same dates." },
] as const;
export type KindId = (typeof KINDS)[number]["id"];

export const LENGTHS = [5, 10, 20] as const;

export const kindOf = (id: string | undefined) => KINDS.find((k) => k.id === id);

export type Answered = DrillItem & { answer: NonNullable<DrillItem["answer"]>; reveal: DrillReveal };
export const answeredOf = (d: Drill): Answered[] => d.items.filter((i): i is Answered => Boolean(i.answer && i.reveal));

/** Moments where the rules said to wait, and how many of them the trader waited through. */
export function waitsOf(drills: readonly Drill[]): { right: number; of: number } {
  const moments = drills.flatMap(answeredOf).filter((i) => i.reveal.right_answer === "wait");
  return { right: moments.filter((i) => i.answer === "wait").length, of: moments.length };
}

export const isRight = (i: Answered) => i.answer === i.reveal.right_answer;

/** Mistakes grouped by where the wave stood, most frequent first. */
export function missesOf(d: Drill): { state: WaveState; missed: number; of: number; traded: number }[] {
  const by = new Map<WaveState, { state: WaveState; missed: number; of: number; traded: number }>();
  for (const i of answeredOf(d)) {
    const row = by.get(i.reveal.wave_state) ?? { state: i.reveal.wave_state, missed: 0, of: 0, traded: 0 };
    row.of += 1;
    if (!isRight(i)) {
      row.missed += 1;
      if (i.reveal.right_answer === "wait") row.traded += 1;
    }
    by.set(i.reveal.wave_state, row);
  }
  return [...by.values()].filter((r) => r.missed > 0).sort((a, b) => b.missed - a.missed);
}

const TRAINS: Partial<Record<WaveState, KindId>> = {
  UNKNOWN: "patience",
  RANGE_OR_NOISE: "patience",
  ABSTAIN: "patience",
  INDICATION_CANDIDATE: "wick_breaks",
  INDICATION_CONFIRMED: "confirmation",
  CORRECTION_PENDING: "corrections",
  CORRECTION_OBSERVED: "corrections",
  CONTINUATION_PENDING: "confirmation",
};

/** One set to do next, and why it was picked. It answers the most frequent mistake of this set. */
export function nextSet(d: Drill): { kind: KindId; why: string } {
  const misses = missesOf(d);
  if (misses.length === 0) return { kind: "mixed", why: "Nothing was missed here, so mix the situations again." };
  const early = misses.reduce((n, m) => n + m.traded, 0);
  const late = misses.reduce((n, m) => n + m.missed - m.traded, 0);
  if (late > early) return { kind: "mixed", why: `You missed ${count(late, "confirmed wave")}. A mixed set hides more of them between the waits.` };
  const worst = [...misses].sort((a, b) => b.traded - a.traded)[0]!;
  if (worst.state === "WAVE_CONFIRMED")
    return { kind: d.kind === "news_windows" ? "news_windows" : "mixed", why: `You traded ${early === 1 ? "once" : count(early, "time")} where the rules said to wait. The wave was confirmed, but another rule came first.` };
  return { kind: TRAINS[worst.state] ?? "mixed", why: `You traded ${early === 1 ? "once" : count(early, "time")} where the rules said to wait, most often at "${WAVE_LABELS[worst.state].toLowerCase()}".` };
}
