import type { RecallResult } from "@/api";
import { formatDate, formatDateTime } from "@/lib/format";
import { plural } from "./labels";
import s from "./memory.module.css";

/** Where the results lie in time. Everything right of the hand is hidden, and only its count is known.
 *  The sentence above the strip says the same, so it is hidden from screen readers. */
export function TimeStrip({ result, zone }: { result: RecallResult; zone: string }) {
  const times = result.hits.map((h) => h.item.known_at);
  const from = Math.min(...times, result.as_of);
  const span = Math.max(1, result.as_of - from);
  return (
    <div className={`${s.strip} num`} aria-hidden>
      <div className={s.known}>
        {result.hits.map((h) => (
          <i key={h.item.id} style={{ left: `${((h.item.known_at - from) / span) * 100}%`, height: `${30 + 60 * Math.min(1, h.score)}%` }} />
        ))}
        <span className={s.stripFrom}>{times.length > 0 && from < result.as_of ? formatDate(from, zone) : ""}</span>
        <span className={s.stripAsOf}>{formatDateTime(result.as_of, zone)}</span>
      </div>
      <div className={s.curtain}>
        <span>{result.withheld_future > 0 ? `${plural(result.withheld_future, "match", "matches")} hidden` : "Nothing hidden"}</span>
      </div>
    </div>
  );
}
