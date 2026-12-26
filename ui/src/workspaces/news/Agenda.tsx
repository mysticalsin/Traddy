import { type KeyboardEvent, useMemo } from "react";
import type { NewsEvent } from "@/api/types/NewsEvent";
import { ProvenanceTag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatRelative, formatTime } from "@/lib/format";
import { dayKey, formatValue, revised, shortDay, SURPRISE_WORD } from "./model";
import s from "./news.module.css";
import { ImpactMark } from "./parts";

function move(e: KeyboardEvent<HTMLTableElement>) {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
  const all = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("button")];
  const at = all.indexOf(document.activeElement as HTMLButtonElement);
  if (at === -1) return;
  e.preventDefault();
  all[e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : Math.min(all.length - 1, Math.max(0, at + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
}

/** Releases in time order under their day. Arrow keys move between them. */
export function Agenda({
  events,
  zone,
  now,
  selected,
  onSelect,
}: {
  events: readonly NewsEvent[];
  zone: string;
  now: number;
  selected: string | null;
  onSelect: (e: NewsEvent) => void;
}) {
  const days = useMemo(() => {
    const out = new Map<string, NewsEvent[]>();
    for (const e of events) {
      const key = dayKey(e.at, zone);
      out.set(key, [...(out.get(key) ?? []), e]);
    }
    return [...out.values()];
  }, [events, zone]);
  const next = events.find((e) => e.at > now)?.id;
  // When every release was made up, the title of the list says so once.
  const mixed = events.some((e) => e.provenance === "synthetic") && events.some((e) => e.provenance !== "synthetic");
  const entry = events.some((e) => e.id === selected) ? selected : (next ?? events[0]?.id);

  return (
    <div className={s.agendaBox}>
      <table className={s.agenda} onKeyDown={move}>
        <thead>
          <tr>
            <th scope="col">Time</th>
            <th scope="col">Impact</th>
            <th scope="col">Release</th>
            <th scope="col" className={s.right}>Previous</th>
            <th scope="col" className={s.right}>Forecast</th>
            <th scope="col" className={s.right}>First published</th>
            <th scope="col">Against forecast</th>
          </tr>
        </thead>
        {days.map((list) => (
          <tbody key={list[0]?.id}>
            <tr>
              <th scope="rowgroup" colSpan={7} className={s.dayHead}>
                {shortDay(list[0]?.at ?? 0, zone)}
              </th>
            </tr>
            {list.map((e) => {
              const now_ = revised(e, "actual");
              return (
                <tr key={e.id} className={cx(s.event, e.id === selected && s.eventOn, e.at <= now && s.past)} onClick={() => onSelect(e)}>
                  <td className="num">
                    {formatTime(e.at, zone)}
                    {e.id === next && <span className={s.soon}>{formatRelative(e.at, now)}</span>}
                  </td>
                  <td>
                    <ImpactMark impact={e.impact} word />
                  </td>
                  <td className={s.what}>
                    <button type="button" tabIndex={e.id === entry ? 0 : -1} aria-pressed={e.id === selected} onClick={(ev) => { ev.stopPropagation(); onSelect(e); }}>
                      <span className={s.ccy}>{e.currency}</span> {e.title}
                      {mixed && e.provenance === "synthetic" && (
                        <span className={s.made}>
                          <ProvenanceTag kind="synthetic" />
                        </span>
                      )}
                    </button>
                  </td>
                  <td className={cx(s.right, "num")} data-label="Previous">{formatValue(e.previous, e.unit)}</td>
                  <td className={cx(s.right, "num")} data-label="Forecast">{formatValue(e.forecast, e.unit)}</td>
                  <td className={cx(s.right, s.actual, "num")} data-label="First published">
                    {formatValue(e.actual, e.unit)}
                    {now_ != null && <span className={s.rev}>now {formatValue(now_, e.unit)}</span>}
                  </td>
                  <td className={s.surprise}>{e.surprise === "unknown" ? "" : SURPRISE_WORD[e.surprise]}</td>
                </tr>
              );
            })}
          </tbody>
        ))}
      </table>
    </div>
  );
}
