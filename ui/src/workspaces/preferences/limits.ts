import type { Instrument, RiskLimits } from "@/api";
import { formatMoney, formatPercent, formatPrice, formatQuantity, formatTime, zonedToMs } from "@/lib/format";
import type { Change } from "./parts";

export type LimitKey = Exclude<keyof RiskLimits, "allowed_instruments" | "updated_at">;

export interface Trader {
  /** Starting balance of a new paper session, in micros. */
  balance: number;
  /** A market the trader allows, used in the examples. */
  market: Instrument | undefined;
  /** Every market the trader allows. */
  allowed: readonly Instrument[];
  limits: RiskLimits;
}

export interface LimitSpec {
  key: LimitKey;
  label: string;
  what: string;
  unit: string;
  /** How many stored units make one typed unit. */
  scale: number;
  step: number;
  min: number;
  max: number;
  /** Fractions make sense only for size and leverage. */
  fractional?: boolean;
  /** The value in words, for the list of changes. */
  show: (v: number) => string;
  /** What the value amounts to for this trader. */
  example: (v: number, t: Trader) => string;
}

export const money = (micros: number) => formatMoney(micros, { decimals: micros % 1_000_000 === 0 ? 0 : 2 });
export const share = (v: number, of: number) => formatPercent(v / of, 2).replace(/\.?0+%$/, "%");
const plural = (n: number, one: string, many = `${one}s`) => `${formatQuantity(n)} ${n === 1 ? one : many}`;
const ticks = (v: number, m: Instrument | undefined) =>
  m ? `On ${m.symbol} ${plural(v, "tick")} ${v === 1 ? "is" : "are"} ${formatPrice(v * m.tick_size, m.price_decimals)} in price` : `${plural(v, "tick")}, counted in the market's smallest price step`;

/** The market examples are written with: gold when it may be traded, since most people know its prices. */
export function exampleMarket(known: readonly Instrument[] | undefined, allowed: readonly string[]): Instrument | undefined {
  const own = known?.filter((i) => allowed.includes(i.id)) ?? [];
  const from = own.length > 0 ? own : (known ?? []);
  return from.find((i) => i.id === "XAUUSD") ?? from[0];
}

/** How a spread limit compares with what the allowed markets usually have. One number serves all of them. */
function usualSpreads(limit: number, { allowed, market }: Trader): string {
  const tight = allowed.filter((i) => i.typical_spread_ticks > limit).map((i) => i.symbol);
  if (tight.length > 0) return `The usual spread of ${tight.join(", ")} is wider, so ${tight.length === 1 ? "it" : "they"} would rarely trade.`;
  if (allowed.length < 2) return market ? `Its typical spread is ${plural(market.typical_spread_ticks, "tick")}.` : "";
  const by = [...allowed].sort((a, b) => a.typical_spread_ticks - b.typical_spread_ticks);
  const [low, high] = [by[0]!, by.at(-1)!];
  return `Your markets usually have ${low.typical_spread_ticks} (${low.symbol}) to ${high.typical_spread_ticks} (${high.symbol}).`;
}

/** An 08:30 release in New York with a quiet window around it, as clock times. */
function newsWindow(minutes: number): [string, string] {
  const zone = "America/New_York";
  const release = zonedToMs("2026-01-09T08:30", zone) ?? 0;
  return [formatTime(release - minutes * 60_000, zone), formatTime(release + minutes * 60_000, zone)];
}

export const LIMITS: ReadonlyArray<{ group: string; limits: readonly LimitSpec[] }> = [
  {
    group: "Money you can lose",
    limits: [
      {
        key: "max_trade_loss_micros",
        label: "Loss on one trade",
        what: "The most a trade may lose if its stop is hit, costs included.",
        unit: "USD",
        scale: 1_000_000,
        step: 50,
        min: 0.01,
        max: 1e9,
        show: money,
        example: (v, t) => `${share(v, t.balance)} of ${money(t.balance)} is ${money(v)} per trade. Ten losses in a row would cost ${money(v * 10)}.`,
      },
      {
        key: "max_daily_loss_micros",
        label: "Loss in one day",
        what: "The day's loss if every open stop were hit, the new trade's included. An order that would push it past this is rejected.",
        unit: "USD",
        scale: 1_000_000,
        step: 100,
        min: 0.01,
        max: 1e9,
        show: money,
        example: (v, t) => {
          const one = t.limits.max_trade_loss_micros;
          const head = `${share(v, t.balance)} of ${money(t.balance)} is ${money(v)} per day`;
          return one ? `${head}, room for ${plural(Math.floor(v / one), "full loss", "full losses")} of ${money(one)}.` : `${head}.`;
        },
      },
      {
        key: "max_drawdown_micros",
        label: "Fall from the highest point",
        what: "How far equity may drop below its best level, counting every open stop as hit.",
        unit: "USD",
        scale: 1_000_000,
        step: 100,
        min: 0.01,
        max: 1e9,
        show: money,
        example: (v, t) => `From a high of ${money(t.balance)}, no order may risk equity falling below ${money(t.balance - v)}.`,
      },
    ],
  },
  {
    group: "Size and number of trades",
    limits: [
      {
        key: "max_position_qty",
        label: "Size of one position",
        what: "Lots, contracts or shares, whichever the market uses.",
        unit: "units",
        fractional: true,
        scale: 1,
        step: 1,
        min: 0.01,
        max: 1e6,
        show: (v) => formatQuantity(v),
        example: (v, t) =>
          t.market ? `On ${t.market.symbol}, at most ${formatQuantity(v)} ${t.market.qty_label}. The same number holds for every market you allow.` : `At most ${formatQuantity(v)} in any market you allow.`,
      },
      {
        key: "max_leverage",
        label: "Leverage",
        what: "Value of all open positions divided by equity.",
        unit: "times",
        fractional: true,
        scale: 1,
        step: 1,
        min: 0.1,
        max: 1000,
        show: (v) => `${formatQuantity(v)} times`,
        example: (v, t) => `${formatQuantity(v)} times ${money(t.balance)} allows positions worth ${money(v * t.balance)} in all.`,
      },
      {
        key: "max_open_positions",
        label: "Positions open at once",
        what: "Waiting entry orders count too, because all of them may fill.",
        unit: "open",
        scale: 1,
        step: 1,
        min: 1,
        max: 1000,
        show: (v) => plural(v, "position"),
        example: (v, t) => {
          const one = t.limits.max_trade_loss_micros;
          return one ? `${plural(v, "position")} losing at once would cost up to ${money(v * one)}.` : `Up to ${plural(v, "position")} at the same time.`;
        },
      },
      {
        key: "max_trades_per_day",
        label: "Trades in one day",
        what: "Counts entries, filled or waiting. Closing a position is always allowed.",
        unit: "a day",
        scale: 1,
        step: 1,
        min: 1,
        max: 10_000,
        show: (v) => `${formatQuantity(v)} a day`,
        example: (v) => `Entry number ${formatQuantity(v + 1)} of the day is rejected.`,
      },
    ],
  },
  {
    group: "Fills, data and news",
    limits: [
      {
        key: "max_spread_ticks",
        label: "Spread",
        what: "No entry while the gap between buy and sell price is wider than this.",
        unit: "ticks",
        scale: 1,
        step: 1,
        min: 1,
        max: 1e6,
        show: (v) => plural(v, "tick"),
        example: (v, t) => `${ticks(v, t.market)}. ${usualSpreads(v, t)}`.trim(),
      },
      {
        key: "max_slippage_ticks",
        label: "Slippage",
        what: "No entry when the expected slip on a market or stop fill is larger than this.",
        unit: "ticks",
        scale: 1,
        step: 1,
        min: 0,
        max: 1e6,
        show: (v) => plural(v, "tick"),
        example: (v, t) => `${ticks(v, t.market)}.`,
      },
      {
        key: "max_quote_age_ms",
        label: "Age of the last price",
        what: "A price older than this counts as stale, and nothing is opened on it.",
        unit: "seconds",
        scale: 1000,
        step: 10,
        min: 1,
        max: 86_400,
        show: (v) => plural(v / 1000, "second"),
        example: (v) => `At 14:00:00, a price from before ${formatTime(14 * 3_600_000 - v, "UTC", true)} is too old.`,
      },
      {
        key: "news_blackout_min",
        label: "Quiet time around news",
        what: "Minutes before and after a high-impact release with no new entry. 0 turns this check off on purpose.",
        unit: "minutes",
        scale: 1,
        step: 5,
        min: 0,
        max: 1440,
        show: (v) => (v === 0 ? "off" : plural(v, "minute")),
        example: (v) => {
          if (v === 0) return "Off: entries stay possible during releases.";
          const [from, to] = newsWindow(v);
          return `Around an 08:30 release, no entry from ${from} to ${to}.`;
        },
      },
    ],
  },
];

export const ALL_LIMITS: readonly LimitSpec[] = LIMITS.flatMap((g) => g.limits);
/** Every limit plus the list of allowed markets. */
export const LIMIT_COUNT = ALL_LIMITS.length + 1;

export function missingLimits(l: RiskLimits): string[] {
  return [...ALL_LIMITS.filter((x) => l[x.key] == null).map((x) => x.label), ...(l.allowed_instruments.length === 0 ? ["Allowed markets"] : [])];
}

const markets = (ids: readonly string[]) => (ids.length === 0 ? "none" : ids.join(", "));

export function limitChanges(before: RiskLimits, after: RiskLimits): Change[] {
  const out: Change[] = [];
  for (const x of ALL_LIMITS) {
    const [from, to] = [before[x.key] ?? null, after[x.key] ?? null];
    if (from === to) continue;
    out.push({ label: x.label, from: from === null ? "not set" : x.show(from), to: to === null ? "not set" : x.show(to), warning: to === null ? "rejects every order" : undefined });
  }
  if (markets(before.allowed_instruments) !== markets(after.allowed_instruments))
    out.push({
      label: "Allowed markets",
      from: markets(before.allowed_instruments),
      to: markets(after.allowed_instruments),
      warning: after.allowed_instruments.length === 0 ? "rejects every order" : undefined,
    });
  return out;
}

export interface StartingPoint {
  name: string;
  summary: string;
  /** Shares are of the starting balance. */
  trade: number;
  day: number;
  fall: number;
  rest: Pick<RiskLimits, "max_position_qty" | "max_leverage" | "max_open_positions" | "max_trades_per_day" | "max_spread_ticks" | "max_slippage_ticks" | "max_quote_age_ms" | "news_blackout_min">;
}

export const STARTING_POINTS: readonly StartingPoint[] = [
  {
    name: "Cautious",
    summary: "One position at a time and a wide berth around news.",
    trade: 0.0025,
    day: 0.01,
    fall: 0.03,
    rest: { max_position_qty: 10, max_leverage: 5, max_open_positions: 1, max_trades_per_day: 3, max_spread_ticks: 40, max_slippage_ticks: 5, max_quote_age_ms: 120_000, news_blackout_min: 30 },
  },
  {
    name: "Moderate",
    summary: "Twice the risk per trade and up to three positions.",
    trade: 0.005,
    day: 0.02,
    fall: 0.06,
    rest: { max_position_qty: 25, max_leverage: 10, max_open_positions: 3, max_trades_per_day: 6, max_spread_ticks: 60, max_slippage_ticks: 10, max_quote_age_ms: 300_000, news_blackout_min: 15 },
  },
];

/** The form values of a starting point. The allowed markets stay the trader's own choice. */
export function fillFrom(p: StartingPoint, balance: number): Partial<RiskLimits> {
  const part = (f: number) => Math.round((balance * f) / 1_000_000) * 1_000_000;
  return { max_trade_loss_micros: part(p.trade), max_daily_loss_micros: part(p.day), max_drawdown_micros: part(p.fall), ...p.rest };
}
