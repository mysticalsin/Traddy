import type { EvidenceGroup, ExitReason, Instrument, LevelKind, MarketState, OrderRole, OrderState, ProposalStatus, RiskCheck, SessionName, Tf, VolRegime, Zone } from "@/api";
import { openWith } from "@/lib/handoff";

/** The engine's ids in the words the desk uses. */
export const TF_ORDER: Tf[] = ["M1", "M5", "M15", "M30", "H1", "H4", "D1"];
export const TF_MIN: Record<Tf, number> = { M1: 1, M5: 5, M15: 15, M30: 30, H1: 60, H4: 240, D1: 1440 };
export const TF_SHORT: Record<Tf, string> = { M1: "1m", M5: "5m", M15: "15m", M30: "30m", H1: "1h", H4: "4h", D1: "1d" };
export const TF_LONG: Record<Tf, string> = {
  M1: "1 minute",
  M5: "5 minutes",
  M15: "15 minutes",
  M30: "30 minutes",
  H1: "1 hour",
  H4: "4 hours",
  D1: "1 day",
};

export const SESSION: Record<SessionName, string> = {
  asia: "Asia",
  london: "London",
  new_york: "New York",
  london_new_york: "London and New York",
  off_hours: "Between sessions",
  closed: "Closed",
};

export const REGIME: Record<VolRegime, string> = { quiet: "Quiet", normal: "Normal", elevated: "Elevated", extreme: "Extreme", unknown: "Not known yet" };

export const GROUP: Record<EvidenceGroup, string> = {
  structure: "Structure",
  level_reaction: "Levels",
  wave: "Wave",
  session_liquidity: "Session",
  news_regime: "News",
  data_quality: "Data",
};

export const LEVEL: Record<LevelKind, string> = {
  prior_day_high: "Prior day high",
  prior_day_low: "Prior day low",
  prior_week_high: "Prior week high",
  prior_week_low: "Prior week low",
  session_high: "Session high",
  session_low: "Session low",
  swing_high: "Swing high",
  swing_low: "Swing low",
  day_open: "Day open",
  round_number: "Round number",
  manual: "Marked by hand",
};

export const ORDER_STATE: Record<OrderState, string> = {
  proposed: "Proposed",
  validated: "Checked",
  accepted: "Waiting",
  partial: "Partly filled",
  filled: "Filled",
  canceled: "Cancelled",
  expired: "Expired",
  rejected: "Rejected",
  unknown: "Unknown",
};

export const ROLE: Record<OrderRole, string> = { entry: "Entry", stop_loss: "Stop", take_profit: "Target", close: "Close" };

export const EXIT: Record<ExitReason, string> = {
  stop: "Stop",
  target: "Target",
  manual: "Closed by hand",
  time_stop: "Time stop",
  trail: "Trailing stop",
  kill_switch: "Kill switch",
  session_end: "Session end",
  reported: "Reported",
};

export const PROPOSAL: Record<ProposalStatus, string> = {
  pending: "Waiting for you",
  approved: "Approved",
  executed: "Sent",
  rejected: "Rejected",
  expired: "Expired",
  blocked: "Blocked",
};

/** What decided a suggested size, to follow "limited by". */
export const LIMITED_BY: Record<string, string> = {
  risk_budget: "the risk you chose",
  trade_loss: "the loss limit per trade",
  daily_loss: "the daily loss limit",
  drawdown: "the drawdown limit",
  leverage: "the leverage limit",
  size: "the position size limit",
  trades_day: "the limit on trades per day",
  instrument_max: "the largest order this instrument allows",
  min_qty: "the smallest order this instrument allows",
  instrument: "the list of allowed instruments",
};

const IANA: Record<Zone, string> = {
  utc: "UTC",
  new_york: "America/New_York",
  chicago: "America/Chicago",
  london: "Europe/London",
  tokyo: "Asia/Tokyo",
  sydney: "Australia/Sydney",
  // Broker server time is New York time plus seven hours; New York is the clock people know.
  broker_ny_close: "America/New_York",
};
export const marketZone = (i: Instrument) => IANA[i.hours.zone];

export const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** The engine starts its sentence with the decision word, which the desk already shows large. */
export function afterWord(d: MarketState["decision"]): string {
  const rest = d.headline.replace(new RegExp(`^${d.word}[.:]?\\s*`, "i"), "");
  return rest ? capital(rest) : d.headline;
}

/** Nearest price on the instrument's grid. */
export function snap(i: Instrument, price: number): number {
  return Number((Math.round(price / i.tick_size) * i.tick_size).toFixed(i.price_decimals));
}

export interface Fix {
  label: string;
  open: () => void;
}

export const limits: Fix = { label: "Open limits", open: () => openWith("preferences", { section: "limits" }) };

/** Where a failed or missing risk check is put right. None when the order itself has to change. */
export function fixFor(check: RiskCheck): Fix | null {
  switch (check.id) {
    case "spec":
      return { label: "Check the instrument", open: () => openWith("market", { tab: "instruments" }) };
    case "feed":
    case "quote_age":
      return check.status === "missing" ? limits : { label: "Open the feed", open: () => openWith("market", { tab: "feed" }) };
    case "policy":
      return { label: "Open the account", open: () => openWith("accounts", {}) };
    case "instrument":
    case "news":
    case "positions":
    case "trades_day":
    case "spread":
    case "slippage":
      return limits;
    case "kill":
    case "breaker":
    case "stop":
    case "reconcile":
      return null;
    default:
      return check.status === "missing" ? limits : null;
  }
}

export const openCard = (rule: string): Fix => ({ label: "Read the rule", open: () => openWith("library", { tab: "cards", cardId: rule.split("@")[0] }) });
