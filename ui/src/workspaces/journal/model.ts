import type { Direction } from "@/api/types/Direction";
import type { Outcome } from "@/api/types/Outcome";
import type { SessionName } from "@/api/types/SessionName";
import type { TradeFilter } from "@/api/types/TradeFilter";
import type { TradeSource } from "@/api/types/TradeSource";
import { zonedParts, zonedToMs } from "@/lib/format";

/** The engine's filter value for "nothing recorded", also the key of that breakdown row. */
export const NONE = "none";

export type Preset = "all" | "today" | "week" | "month" | "last_month" | "quarter" | "year";
/** Trading dates as YYYY-MM-DD, both included. */
export type Period = Preset | { from: string | null; to: string | null };

/** What the filter bar holds. Kept between visits, so relative periods stay relative. */
export interface View {
  period: Period;
  instruments: string[];
  direction: Direction | null;
  setups: string[];
  sessions: SessionName[];
  sources: TradeSource[];
  tags: string[];
  mistakes: string[];
  playbooks: string[];
  outcome: Outcome | null;
  account: string | null;
  review: "open" | "done" | null;
  text: string;
}

export const EVERYTHING: View = {
  period: "all",
  instruments: [],
  direction: null,
  setups: [],
  sessions: [],
  sources: [],
  tags: [],
  mistakes: [],
  playbooks: [],
  outcome: null,
  account: null,
  review: null,
  text: "",
};

const NEW_YORK = "America/New_York";
const iso = (d: Date) => d.toISOString().slice(0, 10);
export const addDays = (date: string, n: number) => iso(new Date(Date.parse(date) + n * 86_400_000));
const addMonths = (month: string, n: number) => {
  const [y, m] = month.split("-").map(Number) as [number, number];
  return iso(new Date(Date.UTC(y, m - 1 + n, 1))).slice(0, 7);
};
export { addMonths };

/** The trading date of an instant: a day runs from 17:00 to 17:00 in New York and is named after its end. */
export function tradingDate(ms: number): string {
  const p = zonedParts(ms, NEW_YORK);
  const day = iso(new Date(Date.UTC(p.year, p.month - 1, p.day)));
  return p.hour >= 17 ? addDays(day, 1) : day;
}

/** From the first instant of one trading date up to the end of another. */
export const span = (from: string | null, to: string | null) => ({
  from: from ? (zonedToMs(`${addDays(from, -1)}T17:00`, NEW_YORK) ?? undefined) : undefined,
  to: to ? (zonedToMs(`${to}T17:00`, NEW_YORK) ?? undefined) : undefined,
});

/** First and last trading date of a period, null where it is open. */
export function dates(period: Period, today: string): { from: string | null; to: string | null } {
  if (typeof period === "object") return period;
  const month = today.slice(0, 7);
  switch (period) {
    case "all":
      return { from: null, to: null };
    case "today":
      return { from: today, to: today };
    case "week":
      return { from: addDays(today, -((new Date(today).getUTCDay() + 6) % 7)), to: null };
    case "month":
      return { from: `${month}-01`, to: null };
    case "last_month":
      return { from: `${addMonths(month, -1)}-01`, to: addDays(`${month}-01`, -1) };
    case "quarter":
      return { from: addDays(today, -89), to: null };
    case "year":
      return { from: `${today.slice(0, 4)}-01-01`, to: null };
  }
}

const list = <T>(v: T[]) => (v.length > 0 ? v : undefined);

export function toFilter(v: View, today: string): TradeFilter {
  const range = dates(v.period, today);
  return {
    ...span(range.from, range.to),
    instruments: list(v.instruments),
    direction: v.direction ?? undefined,
    setups: list(v.setups),
    market_sessions: list(v.sessions),
    sources: list(v.sources),
    tags: list(v.tags),
    mistakes: list(v.mistakes),
    playbooks: list(v.playbooks),
    outcome: v.outcome ?? undefined,
    account_id: v.account ?? undefined,
    unreviewed: v.review ? v.review === "open" : undefined,
    text: v.text.trim() || undefined,
  } as TradeFilter;
}

export const isFiltered = (v: View) => JSON.stringify({ ...EVERYTHING, ...v }) !== JSON.stringify(EVERYTHING);
