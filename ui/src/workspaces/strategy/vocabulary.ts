/** Names, choices and starting values for everything a strategy can say. The meaning of a rule comes from the
 *  engine's own sentence; what is here only names the parts so they can be found and edited. */
import type { Condition } from "@/api/types/Condition";
import type { LevelKind } from "@/api/types/LevelKind";
import type { Rule } from "@/api/types/Rule";
import type { SessionName } from "@/api/types/SessionName";
import type { StrategyStatus } from "@/api/types/StrategyStatus";
import type { Tf } from "@/api/types/Tf";
import type { TouchKind } from "@/api/types/TouchKind";
import type { WaveState } from "@/api/types/WaveState";
import { WAVE_LABELS } from "@/charts";
import type { Op } from "./tree";

export interface Choice<K extends string = string> {
  value: K;
  /** In the list. */
  label: string;
  /** As the engine writes it inside a sentence, when that differs. */
  phrase?: string;
}

export type FieldKind = "whole" | "real" | "percent" | "choice" | "several";

export interface FieldDef {
  key: string;
  name: string;
  kind: FieldKind;
  choices?: readonly Choice[];
  step?: number;
  /** Written after the number where the sentence has no unit. */
  unit?: string;
}

export const TF_LABEL: Record<Tf, string> = { M1: "1 min", M5: "5 min", M15: "15 min", M30: "30 min", H1: "1 hour", H4: "4 hours", D1: "1 day" };
export const TFS = Object.keys(TF_LABEL) as Tf[];
export const TF_MS: Record<Tf, number> = { M1: 6e4, M5: 3e5, M15: 9e5, M30: 18e5, H1: 36e5, H4: 144e5, D1: 864e5 };
export const TF_CHOICES: Choice<Tf>[] = TFS.map((value) => ({ value, label: TF_LABEL[value] }));

const WAVE_STEPS: WaveState[] = ["INDICATION_CANDIDATE", "INDICATION_CONFIRMED", "CORRECTION_PENDING", "CORRECTION_OBSERVED", "CONTINUATION_PENDING", "WAVE_CONFIRMED"];
const LEVELS: Record<LevelKind, string> = {
  prior_day_high: "previous day's high",
  prior_day_low: "previous day's low",
  prior_week_high: "previous week's high",
  prior_week_low: "previous week's low",
  session_high: "session high",
  session_low: "session low",
  swing_high: "swing high",
  swing_low: "swing low",
  day_open: "day's open",
  round_number: "round number",
  manual: "hand-drawn level",
};
const TOUCHES: Record<TouchKind, string> = {
  approach: "an approach",
  rejection: "a rejection",
  acceptance: "acceptance",
  break: "a break",
  retest: "a retest",
  wick_only: "a wick through",
};
const SESSIONS: Record<Exclude<SessionName, "closed">, string> = {
  asia: "Asia",
  london: "London before New York opens",
  london_new_york: "the London and New York overlap",
  new_york: "New York after London closes",
  off_hours: "the hours between sessions",
};
const list = (names: Record<string, string>): Choice[] => Object.entries(names).map(([value, label]) => ({ value, label }));

const tf: FieldDef = { key: "tf", name: "Bar length", kind: "choice", choices: TF_CHOICES };
const average: FieldDef = {
  key: "kind",
  name: "Kind of average",
  kind: "choice",
  choices: [
    { value: "ema", label: "EMA, weights recent bars more", phrase: "EMA" },
    { value: "sma", label: "SMA, weights all bars alike", phrase: "SMA" },
  ],
};
const whole = (key: string, name: string): FieldDef => ({ key, name, kind: "whole", step: 1 });

type Leaf = Exclude<Condition["type"], "all" | "any" | "not">;
export type Family = "Waves and structure" | "Trend" | "Momentum and candles" | "Time and news" | "Kind of market" | "Groups";

export interface KindDef {
  name: string;
  family: Family;
  /** What it is good for, in the picker. */
  about: string;
  /** More words the search finds. */
  words: string;
  /** In the order the engine's sentence uses them. A key may repeat. */
  fields: readonly FieldDef[];
  make: (base: Tf) => Condition;
}

export const KINDS: Record<Leaf, KindDef> = {
  wave: {
    name: "Wave state",
    family: "Waves and structure",
    about: "The wave engine has come at least this far in the trade's direction",
    words: "indication correction continuation",
    fields: [{ key: "state", name: "Wave state", kind: "choice", choices: WAVE_STEPS.map((value) => ({ value, label: WAVE_LABELS[value] })) }],
    make: () => ({ type: "wave", state: "WAVE_CONFIRMED" }),
  },
  break_of_structure: {
    name: "Break of structure",
    family: "Waves and structure",
    about: "A bar closed beyond the last confirmed swing",
    words: "bos swing breakout",
    fields: [tf, whole("within_bars", "Bars back")],
    make: (base) => ({ type: "break_of_structure", tf: base, within_bars: 3 }),
  },
  retrace: {
    name: "Pullback depth",
    family: "Waves and structure",
    about: "Price has given back part of the last leg",
    words: "retracement correction fibonacci",
    fields: [
      { key: "min_frac", name: "Smallest pullback", kind: "percent", step: 5 },
      { key: "max_frac", name: "Largest pullback", kind: "percent", step: 5 },
      tf,
    ],
    make: (base) => ({ type: "retrace", tf: base, min_frac: 0.3, max_frac: 0.7 }),
  },
  level_reaction: {
    name: "Reaction at a level",
    family: "Waves and structure",
    about: "Price rejected, broke or retested a known level",
    words: "support resistance prior previous day week high low round number rejection",
    fields: [
      { key: "reactions", name: "Reactions", kind: "several", choices: list(TOUCHES) },
      { key: "kinds", name: "Levels", kind: "several", choices: list(LEVELS) },
      whole("within_bars", "Bars back"),
    ],
    make: () => ({ type: "level_reaction", kinds: ["prior_day_low"], reactions: ["rejection"], within_bars: 2 }),
  },
  ma_side: {
    name: "Side of an average",
    family: "Trend",
    about: "The close is on the trade's side of a moving average",
    words: "ema sma moving average above below",
    fields: [whole("length", "Average length"), average, tf],
    make: (base) => ({ type: "ma_side", tf: base, kind: "ema", length: 50 }),
  },
  ma_cross: {
    name: "Averages cross",
    family: "Trend",
    about: "A fast average has just crossed a slow one",
    words: "ema sma moving average crossover golden",
    fields: [whole("fast", "Fast length"), average, whole("slow", "Slow length"), average, tf],
    make: (base) => ({ type: "ma_cross", tf: base, kind: "ema", fast: 20, slow: 50 }),
  },
  channel: {
    name: "Channel breakout",
    family: "Trend",
    about: "The close is beyond the extreme of the bars before it",
    words: "donchian range highest high lowest low",
    fields: [whole("length", "Channel length"), tf],
    make: (base) => ({ type: "channel", tf: base, length: 20 }),
  },
  vwap_side: {
    name: "Side of the day's VWAP",
    family: "Trend",
    about: "The close is on the trade's side of the volume-weighted average",
    words: "vwap volume average price",
    fields: [],
    make: () => ({ type: "vwap_side" }),
  },
  rsi: {
    name: "RSI",
    family: "Momentum and candles",
    about: "Momentum is stretched or strong",
    words: "relative strength overbought oversold",
    fields: [
      whole("length", "RSI length"),
      { key: "is", name: "Above or below", kind: "choice", choices: [{ value: "above", label: "above" }, { value: "below", label: "below" }] },
      { key: "value", name: "RSI value", kind: "real", step: 1 },
      tf,
    ],
    make: (base) => ({ type: "rsi", tf: base, length: 14, is: "below", value: 30 }),
  },
  candle: {
    name: "Candle shape",
    family: "Momentum and candles",
    about: "Strong body, engulfing bar, rejection wick or inside bar",
    words: "pattern engulfing pin bar wick inside body",
    fields: [
      {
        key: "pattern",
        name: "Candle shape",
        kind: "choice",
        choices: [
          { value: "strong_body", label: "Strong body", phrase: "A strong up bar" },
          { value: "engulfing", label: "Engulfing bar", phrase: "A up bar" },
          { value: "rejection_wick", label: "Rejection wick", phrase: "A long wick" },
          { value: "inside_bar", label: "Inside bar", phrase: "The bar" },
        ],
      },
      tf,
    ],
    make: (base) => ({ type: "candle", tf: base, pattern: "strong_body" }),
  },
  session_in: {
    name: "Session",
    family: "Time and news",
    about: "Only at certain hours of the trading day",
    words: "asia london new york overlap time hours",
    fields: [{ key: "sessions", name: "Sessions", kind: "several", choices: list(SESSIONS) }],
    make: () => ({ type: "session_in", sessions: ["london", "london_new_york"] }),
  },
  news_clear: {
    name: "Away from news",
    family: "Time and news",
    about: "No release shortly before or after",
    words: "calendar release blackout event",
    fields: [
      {
        key: "min_impact",
        name: "News strength",
        kind: "choice",
        choices: [
          { value: "high", label: "High impact only", phrase: "high-impact" },
          { value: "medium", label: "Medium impact or stronger", phrase: "medium-impact or stronger" },
          { value: "low", label: "Low impact or stronger", phrase: "low-impact or stronger" },
          { value: "none", label: "Every release", phrase: "any" },
        ],
      },
      whole("minutes_before", "Minutes before a release"),
      whole("minutes_after", "Minutes after a release"),
    ],
    make: () => ({ type: "news_clear", minutes_before: 30, minutes_after: 30, min_impact: "high" }),
  },
  atr_rank: {
    name: "Volatility rank",
    family: "Kind of market",
    about: "The market is as quiet or as lively as you want it",
    words: "atr volatility percentile range",
    fields: [tf, { key: "min_pct", name: "Lowest rank", kind: "real", step: 5 }, { key: "max_pct", name: "Highest rank", kind: "real", step: 5 }],
    make: (base) => ({ type: "atr_rank", tf: base, min_pct: 20, max_pct: 90 }),
  },
  efficiency: {
    name: "Directness of movement",
    family: "Kind of market",
    about: "Price travels in a line instead of back and forth",
    words: "efficiency ratio trending sideways chop",
    fields: [whole("length", "Bars measured"), tf, { key: "min", name: "Smallest directness", kind: "real", step: 0.05 }],
    make: (base) => ({ type: "efficiency", tf: base, length: 20, min: 0.3 }),
  },
};

export const kindOf = (c: Condition): KindDef | undefined => (c.type in KINDS ? KINDS[c.type as Leaf] : undefined);

/** Conditions that ask about the moment, not about the setup. They get their own place in the document. */
const FILTERS = new Set<string>(["session_in", "news_clear", "atr_rank", "efficiency"]);
export function isFilter(r: Rule): boolean {
  const w = r.when;
  if (w.type === "all" || w.type === "any") return w.rules.length > 0 && w.rules.every(isFilter);
  return w.type === "not" ? isFilter(w.rule) : FILTERS.has(w.type);
}
export const FILTER_FAMILIES: Family[] = ["Time and news", "Kind of market"];

export const OP_CHOICES: Choice<Op>[] = [
  { value: "all", label: "All of these hold" },
  { value: "any", label: "At least one of these holds" },
  { value: "none", label: "None of these holds" },
];

export const STATUS: Record<StrategyStatus, { word: string; about: string }> = {
  draft: { word: "Draft", about: "Still being written" },
  frozen: { word: "Frozen", about: "This version can no longer change" },
  champion: { word: "Champion", about: "The version others are measured against" },
  challenger: { word: "Challenger", about: "Running against the champion" },
  retired: { word: "Retired", about: "No longer in use, kept for the record" },
};

/** Shortest exact form, the way the engine writes numbers. */
export const plain = (v: number): string => String(Number(v.toFixed(6)));
export const percentOf = (frac: number): string => String(Math.round(frac * 1e6) / 1e4);

/** "a, b or c", the way the engine joins alternatives. */
export function anyOf(items: readonly string[]): string {
  return items.length === 0 ? "nothing" : items.length === 1 ? items[0]! : `${items.slice(0, -1).join(", ")} or ${items[items.length - 1]}`;
}
