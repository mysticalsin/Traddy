import { useState } from "react";
import { useQuery } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import { Button, DiffView, Dialog, errorText, SkeletonLines, Timeline } from "@/kit";
import { formatDateTime } from "@/lib/format";
import s from "./accounts.module.css";
import { KIND_WORD, money, PERMISSIONS, RESET_ZONES } from "./model";

/** The rules in plain words, one per line, so that two versions can be read side by side. */
function inWords(p: FirmPolicy): string {
  const amount = (v: number | null | undefined) => (v == null ? "Not known" : v === 0 ? "No such rule" : money(v));
  const allowed = (v: string) => PERMISSIONS.find((x) => x.value === v)?.label ?? v;
  const known = (v: number | null | undefined, unit = "") => (v == null ? "Not known" : `${v}${unit}`);
  const reset = `${String(Math.floor(p.reset_min / 60)).padStart(2, "0")}:${String(p.reset_min % 60).padStart(2, "0")}`;
  return [
    `Firm: ${p.firm}`,
    `Programme: ${p.program || "Not named"}`,
    `Stage: ${p.stage || "Not named"}`,
    `Platform: ${p.terminal || "Not named"}`,
    `Official page: ${p.policy_url || "None"}`,
    `Account size: ${amount(p.account_size_micros)}`,
    `Daily loss limit: ${amount(p.daily_loss_micros)}`,
    `Overall loss limit: ${amount(p.max_loss_micros)}`,
    `Overall floor: ${p.drawdown_kind ? KIND_WORD[p.drawdown_kind] : "Not known"}`,
    `Floor stops at the starting balance: ${p.trail_stops_at_start == null ? "Not known" : p.trail_stops_at_start ? "Yes" : "No"}`,
    `Day resets at: ${reset}, ${RESET_ZONES.find((z) => z.value === p.reset_zone)?.label ?? p.reset_zone}`,
    `Profit target: ${amount(p.profit_target_micros)}`,
    `Minimum trading days: ${known(p.min_days)}`,
    `Best day, at most: ${known(p.consistency_pct, "%")}`,
    `Largest size: ${p.max_qty === 0 ? "No such rule" : known(p.max_qty)}`,
    `Quiet window around news: ${p.news_window_min === 0 ? "No such rule" : known(p.news_window_min, " minutes")}`,
    `Holding overnight: ${allowed(p.overnight)}`,
    `Holding over the weekend: ${allowed(p.weekend)}`,
    `Automation: ${allowed(p.automation)}`,
    `Orders from a remote server: ${allowed(p.remote_orders)}`,
    `Copying trades: ${allowed(p.copy_trading)}`,
    `A check counts for: ${p.stale_after_days} days`,
    ...p.restrictions.map((r) => `Restriction: ${r}`),
    ...p.notes.split("\n").filter(Boolean).map((n) => `Note: ${n}`),
  ].join("\n");
}

function recorded(data: string | null | undefined): FirmPolicy | null {
  if (!data) return null;
  try {
    const p = JSON.parse(data) as FirmPolicy;
    return typeof p.firm === "string" && Array.isArray(p.restrictions) ? p : null;
  } catch {
    return null;
  }
}

/** Every save and signature of one set of rules, from the review log, and what each save changed. */
export function Versions({ policyId, zone }: { policyId: string; zone: string }) {
  const log = useQuery("system.audit", { kind: "policy", text: policyId, limit: 200 });
  const [pair, setPair] = useState<{ before: FirmPolicy; after: FirmPolicy } | null>(null);
  if (log.error)
    return (
      <p className={s.failure} role="alert">
        The history could not be read. {errorText(log.error)}{" "}
        <button type="button" className={s.link} onClick={log.refetch}>
          Try again
        </button>
      </p>
    );
  if (!log.data) return <SkeletonLines lines={2} />;
  // The text filter also finds longer ids that contain this one.
  const events = log.data.events.filter((e) => e.subject === policyId).map((e) => ({ ...e, policy: recorded(e.data) }));
  if (events.length === 0) return <p className={s.quiet}>These rules came with Traddy, with every number empty. Your first save starts the history.</p>;
  return (
    <>
      <Timeline
        label="History of these rules"
        entries={events.map((e, i) => {
          const after = e.policy;
          // Newest first, so the version before is further down. A signature repeats the version it signs.
          const before = after && events.slice(i + 1).find((x) => x.policy && x.policy.version !== after.version)?.policy;
          const isSave = after !== null && after.verified_at == null;
          return {
            id: e.seq,
            time: formatDateTime(e.at, zone),
            title: e.summary,
            current: i === 0,
            detail: isSave && before && (
              <Button size="sm" onClick={() => setPair({ before, after })}>
                Show what changed
              </Button>
            ),
          };
        })}
      />
      <Dialog open={pair !== null} onClose={() => setPair(null)} title={`From version ${pair?.before.version ?? ""} to version ${pair?.after.version ?? ""}`} width={680}>
        {pair && <DiffView before={inWords(pair.before)} after={inWords(pair.after)} beforeLabel={`Version ${pair.before.version ?? ""}`} afterLabel={`Version ${pair.after.version ?? ""}`} />}
      </Dialog>
    </>
  );
}
