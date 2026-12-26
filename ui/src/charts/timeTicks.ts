import { fmtDay, fmtMonth, fmtTime, fmtYear } from "./format.ts";

const H = 3_600_000;
const D = 24 * H;

/** Round time marks between two instants. Steps of a day or more are placed at UTC midnight. */
export function timeTicks(from: number, to: number, count: number, tz: string): { v: number; text: string }[] {
  const n = Math.max(2, count);
  const span = to - from;
  if (span <= 0) return [{ v: from, text: fmtDay(from, tz) }];
  const raw = span / n;
  const out: { v: number; text: string }[] = [];
  if (raw > 20 * D) {
    // Whole months, so the marks fall on month starts.
    const months = [1, 2, 3, 6, 12, 24, 60].find((m) => m * 30.4 * D >= raw) ?? 120;
    const s = new Date(from);
    let m = s.getUTCFullYear() * 12 + s.getUTCMonth();
    m = Math.ceil(m / months) * months;
    for (; ; m += months) {
      const v = Date.UTC(Math.floor(m / 12), m % 12, 1);
      if (v > to) break;
      if (v >= from) out.push({ v, text: m % 12 === 0 ? fmtYear(v) : fmtMonth(v) });
    }
    return out;
  }
  const step = [H / 12, H / 4, H / 2, H, 2 * H, 4 * H, 6 * H, 12 * H, D, 2 * D, 5 * D, 10 * D, 20 * D].find((s) => s >= raw) ?? 20 * D;
  for (let v = Math.ceil(from / step) * step; v <= to; v += step) out.push({ v, text: step >= D ? fmtDay(v) : fmtTime(v, tz) });
  return out;
}
