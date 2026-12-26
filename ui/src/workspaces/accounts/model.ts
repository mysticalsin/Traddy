/** Words and small shapes the Funded accounts screens share. Every rule is judged by the engine. */
import type { Capability } from "@/api/types/Capability";
import type { DrawdownKind } from "@/api/types/DrawdownKind";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { FundedAccount } from "@/api/types/FundedAccount";
import type { Permission } from "@/api/types/Permission";
import type { PolicyStatus } from "@/api/types/PolicyStatus";
import type { Zone } from "@/api/types/Zone";
import { formatMoney } from "@/lib/format";

export const MICROS = 1_000_000;
export const DAY = 86_400_000;

/** Whole amounts lose their cents, so large figures stay short. */
export const money = (micros: number | null | undefined) => formatMoney(micros, micros != null && micros % MICROS === 0 ? { decimals: 0 } : {});

export const policyName = (p: Pick<FirmPolicy, "firm" | "program" | "stage">) => [p.firm, p.program, p.stage].filter(Boolean).join(", ") || "Unnamed rules";

export const STATUS_WORD: Record<PolicyStatus, string> = { verified: "Checked", unverified: "Not checked", stale: "Check out of date" };

export const KIND_WORD: Record<DrawdownKind, string> = { static: "Stays put", trailing_end_of_day: "Follows each day's close", trailing_intraday: "Follows every new high" };

export const PERMISSIONS: ReadonlyArray<{ value: Permission; label: string }> = [
  { value: "unknown", label: "Not known" },
  { value: "allowed", label: "Allowed" },
  { value: "local_only", label: "Only on my own device" },
  { value: "forbidden", label: "Forbidden" },
];
/** Holding a position has no device, so that answer is left out there. */
export const HOLDING = PERMISSIONS.filter((p) => p.value !== "local_only");

export const RESET_ZONES: ReadonlyArray<{ value: Zone; label: string }> = [
  { value: "utc", label: "UTC" },
  { value: "new_york", label: "New York" },
  { value: "chicago", label: "Chicago" },
  { value: "london", label: "London" },
  { value: "tokyo", label: "Tokyo" },
  { value: "sydney", label: "Sydney" },
  { value: "broker_ny_close", label: "MetaTrader server (New York plus 7 hours)" },
];

export const RULE_WORD: Record<string, string> = {
  daily_loss: "Daily loss",
  max_loss: "Overall loss",
  consistency: "Consistency",
  max_qty: "Largest size",
  news: "News window",
  overnight: "Held overnight",
  weekend: "Held over the weekend",
};
const CAPABILITY_WORD: Record<string, string> = {
  paper_trading: "Paper trading",
  proposals: "Trade proposals",
  automation: "Automation",
  remote_orders: "Remote orders",
  copy_trading: "Copy trading",
  trading_during_news: "Trading during news",
  overnight: "Holding overnight",
  weekend: "Holding over the weekend",
};
export const capabilityWord = (c: Capability) => CAPABILITY_WORD[c.name] ?? c.name;

/** The figures a trader copies from the firm's page. What is missing here is what the engine cannot protect. */
const FIGURES: ReadonlyArray<readonly [keyof FirmPolicy, string]> = [
  ["account_size_micros", "account size"],
  ["daily_loss_micros", "daily loss limit"],
  ["max_loss_micros", "overall loss limit"],
  ["drawdown_kind", "kind of drawdown"],
  ["profit_target_micros", "profit target"],
  ["min_days", "minimum trading days"],
  ["consistency_pct", "consistency rule"],
  ["max_qty", "largest size"],
  ["news_window_min", "news window"],
];
export const missingFigures = (p: FirmPolicy) => FIGURES.filter(([key]) => p[key] == null).map(([, name]) => name);
export const FIGURE_COUNT = FIGURES.length;

export const blankPolicy = (): FirmPolicy => ({
  id: "",
  firm: "",
  program: "",
  stage: "",
  terminal: "",
  policy_url: "",
  verified_at: null,
  verified_by: null,
  stale_after_days: 30,
  account_size_micros: null,
  daily_loss_micros: null,
  max_loss_micros: null,
  drawdown_kind: null,
  trail_stops_at_start: null,
  profit_target_micros: null,
  min_days: null,
  consistency_pct: null,
  max_qty: null,
  news_window_min: null,
  overnight: "unknown",
  weekend: "unknown",
  automation: "unknown",
  remote_orders: "unknown",
  copy_trading: "unknown",
  reset_zone: "utc",
  reset_min: 0,
  restrictions: [],
  notes: "",
  updated_at: 0,
});

export const blankAccount = (policy: FirmPolicy | undefined): FundedAccount => ({
  id: "",
  alias: "",
  policy_id: policy?.id ?? "",
  started_at: 0,
  starting_balance_micros: policy?.account_size_micros ?? 0,
  note: "",
});

/** How the engine will read a signature today. Shown before any account uses the rules; the engine still decides. */
export function signatureState(p: FirmPolicy, now = Date.now()): PolicyStatus {
  if (p.verified_at == null) return "unverified";
  return now - p.verified_at > p.stale_after_days * DAY ? "stale" : "verified";
}
