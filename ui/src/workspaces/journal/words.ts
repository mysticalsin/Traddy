import type { Direction } from "@/api/types/Direction";
import type { ExitReason } from "@/api/types/ExitReason";
import type { Outcome } from "@/api/types/Outcome";
import type { SessionName } from "@/api/types/SessionName";
import type { TradeSource } from "@/api/types/TradeSource";
import type { VolRegime } from "@/api/types/VolRegime";
import type { Preset } from "./model";

export const SESSION: Record<SessionName, string> = {
  asia: "Asia",
  london: "London",
  london_new_york: "London and New York",
  new_york: "New York",
  off_hours: "Outside sessions",
  closed: "Market closed",
};
export const SOURCE: Record<TradeSource, string> = { paper: "Paper", replay: "Replay", backtest: "Backtest", reported: "Reported" };
export const SOURCE_MEANS: Record<TradeSource, string> = {
  paper: "Simulated fills in a paper session.",
  replay: "Simulated fills in a replay of past data.",
  backtest: "Made by a strategy test, not by you.",
  reported: "Read from a broker statement, not checked here.",
};
export const SIDE: Record<Direction, string> = { long: "Long", short: "Short" };
export const OUTCOME: Record<Outcome, string> = { win: "Win", loss: "Loss", flat: "Flat" };
export const EXIT: Record<ExitReason, string> = {
  stop: "Stop",
  target: "Target",
  manual: "By hand",
  time_stop: "Time limit",
  trail: "Trailing stop",
  kill_switch: "Kill switch",
  session_end: "Session end",
  reported: "Not stated",
};
export const REGIME: Record<VolRegime, string> = { quiet: "Quiet", normal: "Normal", elevated: "Elevated", extreme: "Extreme", unknown: "Unknown" };
export const PERIOD: Record<Preset, string> = {
  all: "All time",
  today: "Today",
  week: "This week",
  month: "This month",
  last_month: "Last month",
  quarter: "Last 90 days",
  year: "This year",
};

/** Offered before the trader has named mistakes of their own. */
export const MISTAKES = ["Entered early", "No plan", "Chased price", "Moved the stop", "Too large", "Closed too soon", "Traded into news", "After a loss"];

export const whole = (n: number) => n.toLocaleString("en-US");
export const trades = (n: number) => `${n.toLocaleString("en-US")} ${n === 1 ? "trade" : "trades"}`;

const dayFormat = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });
const shortFormat = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
const monthFormat = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric", timeZone: "UTC" });
/** "Thursday 5 March" for a trading date. */
export const longDay = (date: string) => dayFormat.format(Date.parse(date)).replace(",", "");
const inMonthFormat = new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", timeZone: "UTC" });
/** "Thu 5" */
export const dayInMonth = (date: string) => inMonthFormat.format(Date.parse(date)).replace(",", "");
/** "14 Sep 2026", with the three-letter months used on every screen. */
export const shortDay = (date: string) => shortFormat.format(Date.parse(date)).replace("Sept", "Sep");
export const monthName = (month: string) => monthFormat.format(Date.parse(`${month}-01`));

/** "Rate news in 40 minutes" from signed minutes: positive is still to come. */
export function newsWords(min: number | null | undefined): string {
  if (min === null || min === undefined) return "None within a day, or not recorded";
  const abs = Math.abs(min);
  const text = abs < 90 ? `${abs} min` : `${Math.floor(abs / 60)} h ${abs % 60} min`;
  return min === 0 ? "At the moment of entry" : `${text} ${min > 0 ? "after entry" : "before entry"}`;
}
