const MINUS = "\u2212";
const cache = new Map<string, Intl.DateTimeFormat>();
const names = new Map<string, string>();

function dtf(tz: string, key: string, opts: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  const k = `${tz}|${key}`;
  let f = cache.get(k);
  if (!f) {
    try {
      f = new Intl.DateTimeFormat("en-GB", { ...opts, timeZone: tz, hourCycle: "h23" });
    } catch {
      // An unknown zone name must not take the chart down. UTC is shown and named as such by zoneName().
      f = new Intl.DateTimeFormat("en-GB", { ...opts, timeZone: "UTC", hourCycle: "h23" });
    }
    cache.set(k, f);
  }
  return f;
}

/** Browsers write "Sept" in British English. Every other month has three letters, and so does the rest of Traddy. */
const sep = (text: string) => text.replace("Sept", "Sep");

export const fmtTime = (ms: number, tz = "UTC") => dtf(tz, "t", { hour: "2-digit", minute: "2-digit" }).format(ms);
export const fmtDay = (ms: number, tz = "UTC") => sep(dtf(tz, "d", { day: "numeric", month: "short" }).format(ms));
export const fmtMonth = (ms: number, tz = "UTC") => sep(dtf(tz, "m", { month: "short" }).format(ms));
export const fmtYear = (ms: number, tz = "UTC") => dtf(tz, "y", { year: "numeric" }).format(ms);
export const fmtDate = (ms: number, tz = "UTC") =>
  sep(dtf(tz, "dy", { day: "numeric", month: "short", year: "numeric" }).format(ms));
export const fmtDateTime = (ms: number, tz = "UTC") =>
  sep(
    dtf(tz, "f", { weekday: "short", day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" })
      .format(ms)
      .replace(/,/g, ""),
  );

/** Last part of an IANA name, or "UTC" when the name is not one this browser knows. */
export function zoneName(tz: string): string {
  let name = names.get(tz);
  if (name === undefined) {
    try {
      new Intl.DateTimeFormat("en-GB", { timeZone: tz });
      name = tz.split("/").pop()!.replace(/_/g, " ");
    } catch {
      name = "UTC";
    }
    names.set(tz, name);
  }
  return name;
}

/** Minutes since local midnight, with fractions. */
export function minuteOfDay(ms: number, tz: string): number {
  const p = dtf(tz, "hms", { hour: "2-digit", minute: "2-digit", second: "2-digit" }).formatToParts(ms);
  const g = (t: string) => Number(p.find((x) => x.type === t)?.value ?? 0);
  return g("hour") * 60 + g("minute") + g("second") / 60;
}

/** Plain number with a true minus sign. */
export function fmtNum(v: number, digits = 2): string {
  if (!Number.isFinite(v)) return "\u2013";
  const s = Math.abs(v).toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits });
  return v < 0 && Number(Math.abs(v).toFixed(digits)) !== 0 ? MINUS + s : s;
}

const prices = new Map<number, Intl.NumberFormat>();
/** A price as every other screen writes it: 4,108.05. The format is kept, because a moving chart asks for it on every frame. */
export function fmtPrice(v: number, digits: number): string {
  let f = prices.get(digits);
  if (!f) prices.set(digits, (f = new Intl.NumberFormat("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits })));
  return v < 0 ? MINUS + f.format(-v) : f.format(v);
}

export const fmtSigned = (v: number, digits = 2) => (v > 0 ? "+" : "") + fmtNum(v, digits);

/** 1,284 then 12.9K then 4.2M. */
export function fmtCompact(v: number): string {
  if (!Number.isFinite(v)) return "\u2013";
  if (Math.abs(v) < 10_000) return fmtNum(v, Number.isInteger(v) ? 0 : 2);
  return (v < 0 ? MINUS : "") + Math.abs(v).toLocaleString("en-US", { notation: "compact", maximumFractionDigits: 1 });
}

/** Local time minus UTC, in ms, at an instant. */
export function zoneOffset(ms: number, tz: string): number {
  const p = dtf(tz, "all", { year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" }).formatToParts(ms);
  const g = (t: string) => Number(p.find((x) => x.type === t)?.value ?? 0);
  return Date.UTC(g("year"), g("month") - 1, g("day"), g("hour"), g("minute"), g("second")) - Math.floor(ms / 1000) * 1000;
}

/**
 * Fills `out` with local wall-clock seconds for each time. The chart library places its day and month
 * marks at UTC midnight, so it is given local time and the real time is looked up for every label.
 * The result always rises: the hour that repeats when clocks go back is squeezed to one second a bar.
 */
export function wallClock(t: ArrayLike<number>, out: Float64Array, from: number, to: number, tz: string): void {
  const HOUR = 3_600_000;
  const cache = new Map<number, number>();
  const at = (ms: number) => {
    let o = cache.get(ms);
    if (o === undefined) cache.set(ms, (o = zoneOffset(ms, tz)));
    return o;
  };
  for (let i = from; i < to; i++) {
    const day = Math.floor(t[i]! / (24 * HOUR)) * 24 * HOUR;
    const a = at(day);
    const o = a === at(day + 24 * HOUR) ? a : at(Math.floor(t[i]! / HOUR) * HOUR);
    const s = (t[i]! + o) / 1000;
    out[i] = i > 0 && s <= out[i - 1]! ? out[i - 1]! + 1 : s;
  }
}
