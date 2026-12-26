import type { NewsEvent } from "@/api/types/NewsEvent";
import { cx } from "@/lib/cx";
import { zonedParts } from "@/lib/format";
import { dayKey, dayStart, IMPACT_LEVEL } from "./model";
import s from "./news.module.css";

/** Seven days of 24 hours on one scale. Each release is a tick, taller with impact, and one hand marks the time. */
export function WeekRuler({
  from,
  zone,
  now,
  events,
  day,
  onDay,
}: {
  from: number;
  zone: string;
  now: number;
  events: readonly NewsEvent[];
  /** The day on screen in day view. */
  day: string | null;
  onDay: (at: number) => void;
}) {
  return (
    <div className={s.ruler} role="group" aria-label="Days of this week">
      {Array.from({ length: 7 }, (_, i) => {
        const start = dayStart(from, zone, i);
        const end = dayStart(from, zone, i + 1);
        const at = (t: number) => `${((t - start) / (end - start)) * 100}%`;
        const mine = events.filter((e) => e.at >= start && e.at < end);
        const high = mine.filter((e) => e.impact === "high").length;
        const name = zonedParts(start, zone);
        const current = now >= start && now < end;
        return (
          <button
            key={start}
            type="button"
            className={cx(s.rulerDay, day === dayKey(start, zone) && s.rulerOn)}
            aria-pressed={day === dayKey(start, zone)}
            aria-current={current ? "date" : undefined}
            aria-label={`${name.weekday} ${name.day}${current ? " today" : ""}: ${mine.length === 1 ? "1 release" : `${mine.length} releases`}, ${high} high impact. Show this day.`}
            onClick={() => onDay(start + (end - start) / 2)}
          >
            <span className={s.rulerName}>
              {name.weekday} <b className="num">{name.day}</b>
              {current && <i> today</i>}
            </span>
            <span className={s.lane}>
              {mine.map((e, k) => {
                // Releases of the same minute stand side by side.
                const nth = mine.slice(0, k).filter((o) => o.at === e.at).length;
                return <i key={e.id} className={s.tick} data-level={IMPACT_LEVEL[e.impact]} data-past={e.at <= now || undefined} style={{ left: `calc(${at(e.at)} + ${nth * 5}px)` }} />;
              })}
              {current && <i className={s.hand} style={{ left: at(now) }} />}
            </span>
          </button>
        );
      })}
    </div>
  );
}
