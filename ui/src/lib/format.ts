/** Number and time formatting. Every figure on screen goes through here, so signs, grouping and missing values
 *  look the same everywhere. A missing value is always an en dash, never zero. */

export const MISSING = "–";
const MINUS = "\u2212";

export type Num = number | null | undefined;

const ok = (v: Num): v is number => typeof v === "number" && Number.isFinite(v);

const numberFormats = new Map<string, Intl.NumberFormat>();
function fixed(v: number, min: number, max = min): string {
  const key = `${min}:${max}`;
  let f = numberFormats.get(key);
  if (!f) {
    f = new Intl.NumberFormat("en-US", { minimumFractionDigits: min, maximumFractionDigits: max });
    numberFormats.set(key, f);
  }
  return f.format(v);
}

/** Puts the sign in front of already formatted digits. A value that rounds to zero carries no sign. */
function signed(v: number, digits: string, plus: boolean, prefix = ""): string {
  const isZero = !/[1-9]/.test(digits);
  const sign = isZero ? "" : v < 0 ? MINUS : plus ? "+" : "";
  return `${sign}${prefix}${digits}`;
}

/** 1.08432 with the instrument's own decimals. */
export function formatPrice(v: Num, decimals = 5): string {
  return ok(v) ? signed(v, fixed(Math.abs(v), decimals), false) : MISSING;
}

const CURRENCY_MARK: Record<string, string> = { USD: "$", EUR: "€", GBP: "£", JPY: "¥" };

/** Money held as integer micros (1,000,000 = one unit). `plus` shows a plus sign on gains. */
export function formatMoney(
  micros: number | bigint | null | undefined,
  opts: { currency?: string; decimals?: number; plus?: boolean } = {},
): string {
  if (micros === null || micros === undefined) return MISSING;
  const v = Number(micros) / 1_000_000;
  if (!Number.isFinite(v)) return MISSING;
  const currency = opts.currency ?? "USD";
  const digits = fixed(Math.abs(v), opts.decimals ?? (currency === "JPY" ? 0 : 2));
  return signed(v, digits, opts.plus ?? false, CURRENCY_MARK[currency] ?? `${currency}\u00a0`);
}

/** R multiple, always signed: +1.8R, −1.0R. */
export function formatR(v: Num, decimals = 2): string {
  return ok(v) ? `${signed(v, fixed(Math.abs(v), decimals), true)}R` : MISSING;
}

/** Takes a fraction: 0.123 becomes 12.3%. */
export function formatPercent(fraction: Num, decimals = 1, plus = false): string {
  return ok(fraction) ? `${signed(fraction, fixed(Math.abs(fraction) * 100, decimals), plus)}%` : MISSING;
}

/** Plain quantity with grouping and no trailing zeros. */
export function formatQuantity(v: Num, maxDecimals = 2): string {
  return ok(v) ? signed(v, fixed(Math.abs(v), 0, maxDecimals), false) : MISSING;
}

/** The two largest units: "2d 4h", "3h 05m", "4m 09s", "12s", "340ms". */
export function formatDuration(ms: Num): string {
  if (!ok(ms)) return MISSING;
  const sign = ms < 0 ? MINUS : "";
  const abs = Math.abs(ms);
  if (abs < 1000) return `${sign}${Math.round(abs)}ms`;
  const s = Math.floor(abs / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  if (s < 60) return `${sign}${s}s`;
  if (s < 3600) return `${sign}${Math.floor(s / 60)}m ${two(s % 60)}s`;
  if (s < 86400) return `${sign}${Math.floor(s / 3600)}h ${two(Math.floor((s % 3600) / 60))}m`;
  return `${sign}${Math.floor(s / 86400)}d ${Math.floor((s % 86400) / 3600)}h`;
}

/** "just now", "4m ago", "in 2h". One unit, for ages at a glance. */
export function formatRelative(at: Num, now: number = Date.now()): string {
  if (!ok(at)) return MISSING;
  const diff = now - at;
  const s = Math.floor(Math.abs(diff) / 1000);
  if (s < 5) return "just now";
  const text =
    s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m` : s < 86400 ? `${Math.floor(s / 3600)}h` : `${Math.floor(s / 86400)}d`;
  return diff >= 0 ? `${text} ago` : `in ${text}`;
}

const zoneFormats = new Map<string, Intl.DateTimeFormat>();
function zoneFormat(zone: string): Intl.DateTimeFormat {
  let f = zoneFormats.get(zone);
  if (!f) {
    f = new Intl.DateTimeFormat("en-GB", {
      timeZone: zone,
      hourCycle: "h23",
      weekday: "short",
      year: "numeric",
      month: "short",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
    zoneFormats.set(zone, f);
  }
  return f;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** Wall-clock parts of an instant in an IANA zone. `month` is 1 to 12, `weekday` is "Mon". */
export function zonedParts(ms: number, zone = "UTC") {
  const p: Record<string, string> = {};
  for (const part of zoneFormat(zone).formatToParts(ms)) p[part.type] = part.value;
  return {
    year: Number(p.year),
    month: MONTHS.indexOf((p.month ?? "").slice(0, 3)) + 1,
    day: Number(p.day),
    hour: Number(p.hour),
    minute: Number(p.minute),
    second: Number(p.second),
    weekday: p.weekday ?? "",
  };
}

const pad = (n: number, w = 2) => String(n).padStart(w, "0");

/** "04 Mar 2026" in the chosen zone. */
export function formatDate(ms: Num, zone = "UTC"): string {
  if (!ok(ms)) return MISSING;
  const p = zonedParts(ms, zone);
  return `${pad(p.day)} ${MONTHS[p.month - 1]} ${p.year}`;
}

/** "14:05" or "14:05:09" in the chosen zone, always 24-hour. */
export function formatTime(ms: Num, zone = "UTC", seconds = false): string {
  if (!ok(ms)) return MISSING;
  const p = zonedParts(ms, zone);
  return `${pad(p.hour)}:${pad(p.minute)}${seconds ? `:${pad(p.second)}` : ""}`;
}

/** "04 Mar 2026 14:05 UTC". The zone is always named. */
export function formatDateTime(ms: Num, zone = "UTC", seconds = false): string {
  return ok(ms) ? `${formatDate(ms, zone)} ${formatTime(ms, zone, seconds)} ${zoneName(zone, ms)}` : MISSING;
}

const zoneNames = new Map<string, Intl.DateTimeFormat>();

/** Short zone name at an instant: "UTC", "GMT+1", "EST". */
export function zoneName(zone: string, ms: number = Date.now()): string {
  if (zone === "UTC") return "UTC";
  let f = zoneNames.get(zone);
  if (!f) {
    f = new Intl.DateTimeFormat("en-US", { timeZone: zone, timeZoneName: "short" });
    zoneNames.set(zone, f);
  }
  return f.formatToParts(ms).find((p) => p.type === "timeZoneName")?.value ?? zone;
}

/** Turns "2026-03-04T14:05" read as wall time in `zone` into an instant. Null when it is not a date.
 *  In the skipped hour of a clock change the result moves forward; in the repeated hour it is the first one. */
export function zonedToMs(local: string, zone = "UTC"): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?/.exec(local);
  if (!m) return null;
  const wall = Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]), Number(m[4]), Number(m[5]), Number(m[6] ?? 0));
  if (Number.isNaN(wall)) return null;
  const offset = (t: number) => {
    const p = zonedParts(t, zone);
    return Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second) - t;
  };
  const before = offset(wall - 86_400_000);
  const after = offset(wall + 86_400_000);
  for (const o of [before, after]) if (offset(wall - o) === o) return wall - o;
  return wall - before;
}

/** The inverse of zonedToMs, in the shape a datetime-local input wants. */
export function msToZonedInput(ms: number, zone = "UTC"): string {
  const p = zonedParts(ms, zone);
  return `${pad(p.year, 4)}-${pad(p.month)}-${pad(p.day)}T${pad(p.hour)}:${pad(p.minute)}`;
}

/** "1.4 MB" for file sizes. */
export function formatBytes(n: Num): string {
  if (!ok(n)) return MISSING;
  if (n < 1000) return `${n} B`;
  if (n < 1e6) return `${fixed(n / 1e3, 0, 1)} kB`;
  return `${fixed(n / 1e6, 0, 1)} MB`;
}
