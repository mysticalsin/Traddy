import { useQuery } from "@/api";
import { errorText, SkeletonLines, Timeline } from "@/kit";
import { formatDateTime } from "@/lib/format";
import s from "./accounts.module.css";

/** Every save and signature of one set of rules, from the review log. */
export function Versions({ policyId, zone }: { policyId: string; zone: string }) {
  const log = useQuery("system.audit", { kind: "policy", text: policyId, limit: 200 });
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
  const events = log.data.events.filter((e) => e.subject === policyId);
  if (events.length === 0) return <p className={s.quiet}>These rules came with Traddy, with every number empty. Your first save starts the history.</p>;
  return <Timeline label="History of these rules" entries={events.map((e, i) => ({ id: e.seq, time: formatDateTime(e.at, zone), title: e.summary, current: i === 0 }))} />;
}
