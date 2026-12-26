import type { SessionName } from "@/api/types/SessionName";
import type { SessionSpan } from "@/api/types/SessionSpan";
import { zonedParts, zonedToMs } from "@/lib/format";

export interface CitySpan {
  name: string;
  start: number;
  end: number;
}

const CITIES: ReadonlyArray<{ name: string; zone: string; parts: readonly SessionName[] }> = [
  { name: "Asia", zone: "Asia/Tokyo", parts: ["asia"] },
  { name: "London", zone: "Europe/London", parts: ["london", "london_new_york"] },
  { name: "New York", zone: "America/New_York", parts: ["london_new_york", "new_york"] },
];
const DAY = 86_400_000;
const pad = (n: number) => String(n).padStart(2, "0");

/**
 * The engine only reports sessions that already happened, and the dial also needs the next ones. Each city's
 * last whole session is read off the engine's spans and repeated on its own clock, so the hours stay the
 * engine's and a clock change moves them as it should.
 */
export function sessionsAround(past: readonly SessionSpan[], now: number): CitySpan[] {
  return CITIES.flatMap(({ name, zone, parts }) => {
    const joined: Array<{ from: number; to: number }> = [];
    for (const s of past) {
      if (!parts.includes(s.name)) continue;
      const last = joined.at(-1);
      if (last && last.to === s.from) last.to = s.to;
      else joined.push({ from: s.from, to: s.to });
    }
    // The first may be cut by the start of the request and the last by the clock, so the longest is whole.
    const whole = joined.reduce<{ from: number; to: number } | null>((a, b) => (!a || b.to - b.from > a.to - a.from ? b : a), null);
    if (!whole) return [];
    const clock = (ms: number) => {
      const p = zonedParts(ms, zone);
      return `${pad(p.hour)}:${pad(p.minute)}`;
    };
    const [opens, closes] = [clock(whole.from), clock(whole.to)];
    const today = zonedParts(now, zone);
    const noon = Date.UTC(today.year, today.month - 1, today.day, 12);
    return [-1, 0, 1, 2, 3, 4].flatMap((n) => {
      const d = new Date(noon + n * DAY);
      if (d.getUTCDay() === 0 || d.getUTCDay() === 6) return [];
      const date = d.toISOString().slice(0, 10);
      const start = zonedToMs(`${date}T${opens}`, zone);
      const end = zonedToMs(`${date}T${closes}`, zone);
      return start !== null && end !== null && end > start ? [{ name, start, end }] : [];
    });
  });
}

/** What is open at `now`, and what changes next. */
export function sessionLine(spans: readonly CitySpan[], now: number): { word: string; line: string } {
  const open = spans.filter((s) => s.start <= now && now < s.end).sort((a, b) => b.start - a.start);
  const next = spans.filter((s) => s.start > now).sort((a, b) => a.start - b.start)[0];
  const span = (ms: number) => {
    const m = Math.max(1, Math.round(ms / 60_000));
    const text = m < 60 ? `${m} min` : m < 2880 ? `${Math.floor(m / 60)} h ${pad(m % 60)} min` : `${Math.floor(m / 1440)} days`;
    return text.replaceAll(" ", "\u00a0");
  };
  const opens = next ? `${next.name} opens in ${span(next.start - now)}.` : "";
  const [newest, older] = open;
  if (!newest) return { word: next && next.start - now > DAY ? "Closed" : "Quiet", line: opens };
  if (older) return { word: newest.name, line: `${older.name} closes in ${span(older.end - now)}.` };
  return { word: newest.name, line: opens && next!.start < newest.end ? opens : `Closes in ${span(newest.end - now)}.` };
}
