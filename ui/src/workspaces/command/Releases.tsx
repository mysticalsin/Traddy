import type { Query } from "@/api";
import type { Impact } from "@/api/types/Impact";
import type { NewsCalendar } from "@/api/types/NewsCalendar";
import type { NewsEvent } from "@/api/types/NewsEvent";
import { Button, Panel, panelState, ProvenanceTag } from "@/kit";
import { formatDate, formatQuantity, formatRelative, formatTime, zonedParts } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import s from "./command.module.css";

/** The same marks as on the dial: a filled wedge for high impact, an outline for medium, a small one for low. */
export function ImpactMark({ impact }: { impact: Impact }) {
  const [w, h] = impact === "high" ? [5, 10] : impact === "medium" ? [4, 8] : [2, 5];
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden>
      <path d={`M${6 - w} 1H${6 + w}L6 ${1 + h}Z`} fill={impact === "high" ? "var(--ink)" : "none"} stroke="var(--ink)" strokeWidth="1.1" strokeLinejoin="round" />
    </svg>
  );
}

const figure = (v: number | null | undefined, unit?: string | null) => (v == null ? null : `${formatQuantity(v, 3)}${unit ?? ""}`);

function Release({ event: e, now, zone, mixed }: { event: NewsEvent; now: number; zone: string; mixed: boolean }) {
  const day = `${zonedParts(e.at, zone).weekday} ${formatDate(e.at, zone).slice(0, 6)}`;
  const expected = figure(e.forecast, e.unit);
  const before = figure(e.previous, e.unit);
  return (
    <li>
      <button type="button" className={s.release} onClick={() => openWith("news", { tab: "impact", eventName: e.title })} title="See what this release did to prices before">
        <ImpactMark impact={e.impact} />
        <span className={`${s.releaseWhen} num`}>
          <span>{formatTime(e.at, zone)}</span>
          <span className={s.dim}>{day}</span>
        </span>
        <span className={s.releaseWhat}>
          <span className={s.releaseTitle}>{e.title}</span>
          <span className={`${s.dim} num`}>
            {[mixed && e.provenance === "synthetic" && "Synthetic", e.currency, expected && `expected ${expected}`, before && `before ${before}`].filter(Boolean).join(", ")}
          </span>
        </span>
        <span className={`${s.releaseIn} num`}>
          <span>{formatRelative(e.at, now)}</span>
          <span>
            {e.impact}
            <span className="visually-hidden"> impact</span>
          </span>
        </span>
      </button>
    </li>
  );
}

/** The next scheduled releases after market time. Published values stay out: they are not known yet. */
export function Releases({ query, events, now, zone }: { query: Query<NewsCalendar>; events: readonly NewsEvent[]; now: number; zone: string }) {
  const next = events.filter((e) => e.at > now && e.impact !== "none").slice(0, 5);
  const known = query.data?.covers_to;
  const kinds = new Set(next.map((e) => e.provenance));
  return (
    <Panel
      title="Next releases"
      tag={kinds.size === 1 ? <ProvenanceTag kind={next[0]!.provenance} /> : undefined}
      actions={
        <Button size="sm" variant="quiet" onClick={() => openWith("news", { tab: "calendar" })}>
          Calendar
        </Button>
      }
      state={panelState(query, {
        failed: "The calendar could not be read",
        lines: 5,
        isEmpty: () => next.length === 0,
        empty: {
          title: query.data?.sources.length ? "Nothing scheduled" : "No calendar",
          reason: !query.data?.sources.length
            ? "Without a calendar Traddy cannot keep you out of the minutes around a release."
            : known != null && known < now
              ? `The calendar ends on ${formatDate(known, zone)}, before market time.`
              : "The calendar lists no release in the next two weeks.",
          action: <Button onClick={() => openWith("news", { tab: "calendar", action: "import" })}>Import a calendar</Button>,
        },
      })}
    >
      <ol className={s.releases}>
        {next.map((e) => (
          <Release key={e.id} event={e} now={now} zone={zone} mixed={kinds.size > 1} />
        ))}
      </ol>
    </Panel>
  );
}
