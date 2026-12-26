/** Dates, words and readings the News screens share. Everything that is a rule lives in the engine. */
import type { HypothesisVerdict } from "@/api/types/HypothesisVerdict";
import type { Impact } from "@/api/types/Impact";
import type { ImpactStudy } from "@/api/types/ImpactStudy";
import type { ImpactWindow } from "@/api/types/ImpactWindow";
import type { NewsEvent } from "@/api/types/NewsEvent";
import type { PriceMove } from "@/api/types/PriceMove";
import type { Surprise } from "@/api/types/Surprise";
import type { Tf } from "@/api/types/Tf";
import type { Zone } from "@/api/types/Zone";
import { formatQuantity, formatTime, MISSING, zonedParts, zonedToMs } from "@/lib/format";

const pad = (n: number) => String(n).padStart(2, "0");
const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** "2026-03-04" on the trader's calendar. */
export function dayKey(ms: number, zone: string): string {
  const p = zonedParts(ms, zone);
  return `${p.year}-${pad(p.month)}-${pad(p.day)}`;
}
/** Midnight `days` after the day that holds `ms`. Goes through the calendar, so clock changes do not shift it. */
export function dayStart(ms: number, zone: string, days = 0): number {
  const p = zonedParts(ms, zone);
  const iso = new Date(Date.UTC(p.year, p.month - 1, p.day + days)).toISOString().slice(0, 10);
  return zonedToMs(`${iso}T00:00`, zone) ?? ms;
}
export function weekStart(ms: number, zone: string, weeks = 0): number {
  return dayStart(ms, zone, weeks * 7 - Math.max(0, WEEKDAYS.indexOf(zonedParts(ms, zone).weekday)));
}
/** "Wed 04 Mar 14:30" without the year, for lines where the year is plain from context. */
export function shortWhen(ms: number, zone: string): string {
  return `${shortDay(ms, zone)}, ${formatTime(ms, zone)}`;
}
export function shortDay(ms: number, zone: string): string {
  const p = zonedParts(ms, zone);
  const month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][p.month - 1];
  return `${p.weekday} ${pad(p.day)} ${month}`;
}

export const IMPACT_WORD: Record<Impact, string> = { high: "High", medium: "Medium", low: "Low", none: "No rating" };
export const IMPACT_LEVEL: Record<Impact, number> = { none: 0, low: 1, medium: 2, high: 3 };
export const SURPRISE_WORD: Record<Surprise, string> = { better: "Better", worse: "Worse", in_line: "In line", unknown: "Not judged" };
export const MOVE_WORD: Record<PriceMove, string> = { up: "up", down: "down" };
export const VERDICT_WORD: Record<HypothesisVerdict, string> = {
  agrees: "Agrees",
  disagrees: "Disagrees",
  no_clear_effect: "No clear effect",
  too_few_events: "Too few events",
  not_tested: "Not tested",
};
export const TF_WORD: Record<Tf, string> = { M1: "1 min", M5: "5 min", M15: "15 min", M30: "30 min", H1: "1 hour", H4: "4 hours", D1: "1 day" };

/** "0.3%", "165K", "49.5". */
export function formatValue(v: number | null | undefined, unit: string | null | undefined): string {
  const text = formatQuantity(v, 3);
  if (text === MISSING || !unit) return text;
  return /^(%|[KMBT])$/.test(unit) ? `${text}${unit}` : `${text} ${unit}`;
}

/** Latest revised value of a field, or undefined when it was never revised after a first value. */
export function revised(e: NewsEvent, field: "actual" | "forecast" | "previous"): number | null | undefined {
  return e.revisions.findLast((r) => r.field === field && r.before !== null && r.before !== undefined)?.after;
}

export const ZONES: ReadonlyArray<{ value: Zone; label: string }> = [
  { value: "new_york", label: "New York" },
  { value: "utc", label: "UTC" },
  { value: "broker_ny_close", label: "MetaTrader server (New York plus 7 hours)" },
  { value: "chicago", label: "Chicago" },
  { value: "london", label: "London" },
  { value: "tokyo", label: "Tokyo" },
  { value: "sydney", label: "Sydney" },
];
const IANA: Record<Exclude<Zone, "broker_ny_close">, string> = {
  new_york: "America/New_York",
  utc: "UTC",
  chicago: "America/Chicago",
  london: "Europe/London",
  tokyo: "Asia/Tokyo",
  sydney: "Australia/Sydney",
};
/** The instant that 08:30 on the day of `now` means on that clock. Only for the worked example in the import. */
export function exampleInstant(now: number, zone: Zone, offsetMin: number | null): number | null {
  const wall = (z: string) => zonedToMs(`${dayKey(now, z)}T08:30`, z);
  if (offsetMin !== null) {
    const utc = wall("UTC");
    return utc === null ? null : utc - offsetMin * 60_000;
  }
  if (zone !== "broker_ny_close") return wall(IANA[zone]);
  const ny = wall(IANA.new_york);
  return ny === null ? null : ny - 7 * 3_600_000;
}

export const windowLabel = (minutes: number) => (minutes === 0 ? "Session end" : minutes < 120 ? `${minutes} min` : `${minutes / 60} hours`);

/** The engine never settles a belief on fewer releases than this, so neither does the sentence above a study. */
const ENOUGH = 12;
type Est = NonNullable<ImpactWindow["all"]>;

export interface Reading {
  word: string;
  text: string;
}

/** Puts the hour after the release into one sentence. It reads the engine's intervals and adds no statistics. */
export function readStudy(study: ImpactStudy): Reading {
  const hour = study.windows.find((w) => w.minutes === 60);
  const made = study.provenance === "synthetic" ? "On synthetic prices: " : "";
  const say = (word: string, text: string): Reading => ({ word, text: made ? made + text.charAt(0).toLowerCase() + text.slice(1) : text });
  if (!hour?.all || study.events_used < ENOUGH)
    return say("Not enough data", `Only ${study.events_used} of ${study.events_found} releases could be measured. Fewer than ${ENOUGH} cannot tell an effect from luck.`);

  // Clear of zero and clear of what the same clock time does on quiet days.
  const clear = (e: Est | null | undefined): Est | null => {
    if (!e || e.n < ENOUGH || (e.low <= 0 && e.high >= 0)) return null;
    const m = hour.matched;
    return !m || e.low > m.high || e.high < m.low ? e : null;
  };
  const move = (e: Est) => `${e.value > 0 ? "rose" : "fell"} ${Math.abs(e.value).toFixed(1)} average ranges within the hour (${e.n} releases)`;
  const [any, better, worse] = [clear(hour.all), clear(hour.better), clear(hour.worse)];
  const sides = [...(better ? [`after a better number price ${move(better)}`] : []), ...(worse ? [`after a worse number price ${move(worse)}`] : [])];
  const size = hour.size_ratio;
  const far = size === null || size === undefined ? "" : ` It moved ${size.toFixed(1)} times as far as on quiet days.`;
  if (sides.length > 0) {
    const text = sides.join(", and ");
    return say("An effect worth knowing", `${text.charAt(0).toUpperCase()}${text.slice(1)}.${far}`);
  }
  if (any) return say("An effect worth knowing", `Price ${move(any)}, whatever the number said.${far}`);
  if (size !== null && size !== undefined && size >= 1.5)
    return say("Bigger moves, no direction", `Within the hour price moved ${size.toFixed(1)} times as far as on quiet days, but up and down about equally over ${hour.all.n} releases.`);
  return say("No effect worth knowing", `Over ${hour.all.n} releases the hour after looks like the same hour on quiet days.`);
}
