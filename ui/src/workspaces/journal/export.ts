import type { Playbook } from "@/api/types/Playbook";
import type { Trade } from "@/api/types/Trade";
import { toCsv } from "@/lib/exportText";

const money = (micros: number | null | undefined) => (micros === null || micros === undefined ? null : micros / 1_000_000);
const time = (ms: number) => new Date(ms).toISOString();

/** The same trades as rows of text: times in UTC, money in account currency, lists joined with a bar. */
export function tradesCsv(trades: readonly Trade[], playbooks: readonly Playbook[]): string {
  const cols: [string, (t: Trade) => string | number | null | undefined][] = [
    ["id", (t) => t.id],
    ["source", (t) => t.source],
    ["provenance", (t) => t.provenance],
    ["instrument", (t) => t.instrument_id],
    ["side", (t) => t.direction],
    ["quantity", (t) => t.qty],
    ["entry_time_utc", (t) => time(t.entry_at)],
    ["entry_price", (t) => t.entry_price],
    ["exit_time_utc", (t) => time(t.exit_at)],
    ["exit_price", (t) => t.exit_price],
    ["stop", (t) => t.stop_loss],
    ["target", (t) => t.take_profit],
    ["exit_reason", (t) => t.exit_reason],
    ["gross", (t) => money(t.gross_micros)],
    ["commission", (t) => money(t.commission_micros)],
    ["net", (t) => money(t.net_micros)],
    ["risk", (t) => money(t.risk_micros)],
    ["r", (t) => t.r],
    ["mae_r", (t) => t.mae_r],
    ["mfe_r", (t) => t.mfe_r],
    ["session", (t) => t.market_session],
    ["volatility", (t) => t.regime],
    ["setup", (t) => t.setup],
    ["wave_state", (t) => t.wave_state],
    ["evidence_score", (t) => t.evidence_score],
    ["minutes_to_news", (t) => t.news_minutes],
    ["planned_entry", (t) => t.plan?.entry],
    ["planned_stop", (t) => t.plan?.stop],
    ["planned_target", (t) => t.plan?.target],
    ["planned_quantity", (t) => t.plan?.qty],
    ["plan_reason", (t) => t.plan?.reason],
    ["rating", (t) => t.rating],
    ["playbook", (t) => playbooks.find((p) => p.id === t.playbook_id)?.name],
    ["tags", (t) => t.tags.join(" | ")],
    ["mistakes", (t) => t.mistakes.join(" | ")],
    ["note", (t) => t.note],
    ["reviewed_utc", (t) => (t.reviewed_at ? time(t.reviewed_at) : null)],
  ];
  return toCsv([cols.map((c) => c[0]), ...trades.map((t) => cols.map((c) => c[1](t) ?? null))]);
}
