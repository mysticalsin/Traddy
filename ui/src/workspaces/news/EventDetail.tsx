import { ChartBar } from "@phosphor-icons/react/ChartBar";
import type { NewsEvent } from "@/api/types/NewsEvent";
import { Button, KeyValue, ProvenanceTag } from "@/kit";
import { formatDateTime, formatDuration, formatQuantity } from "@/lib/format";
import { formatValue, IMPACT_WORD, SURPRISE_WORD } from "./model";
import s from "./news.module.css";
import { ImpactMark } from "./parts";

const FIELD: Record<string, string> = { actual: "Result", forecast: "Forecast", previous: "Previous" };

/** One release in full: the numbers as first published, and every later change with the day it became known. */
export function EventDetail({ event: e, zone, now, onStudy }: { event: NewsEvent; zone: string; now: number; onStudy: () => void }) {
  const ahead = e.at - now;
  const size = e.surprise_z == null ? "" : `, ${formatQuantity(Math.abs(e.surprise_z), 1)} times its usual size`;
  return (
    <article className={s.detail}>
      <header>
        <h3>{e.title}</h3>
        <p>
          <span>{e.currency}</span>
          <ImpactMark impact={e.impact} />
          <span>{e.impact === "none" ? IMPACT_WORD.none : `${IMPACT_WORD[e.impact]} impact`}</span>
          <ProvenanceTag kind={e.provenance} />
        </p>
        <p className="num">
          {formatDateTime(e.at, zone)}
          <br />
          {ahead > 0 ? `In ${formatDuration(ahead)}` : `${formatDuration(-ahead)} ago`}
        </p>
      </header>

      {e.is_speech && e.actual == null && e.forecast == null ? (
        <p className={s.quiet}>A statement or speech. It has no number, so nothing here is called better or worse.</p>
      ) : (
        <dl className={s.numbers}>
          <div>
            <dt>Previous</dt>
            <dd className="num">{formatValue(e.previous, e.unit)}</dd>
          </div>
          <div>
            <dt>Forecast</dt>
            <dd className="num">{formatValue(e.forecast, e.unit)}</dd>
          </div>
          <div>
            <dt>First published</dt>
            <dd className="num">{e.actual == null ? (ahead > 0 ? "Not yet" : "–") : formatValue(e.actual, e.unit)}</dd>
          </div>
        </dl>
      )}

      {e.surprise !== "unknown" && (
        <p className={s.reading}>
          <b>{SURPRISE_WORD[e.surprise]}</b> {e.surprise === "in_line" ? "with the forecast" : "than forecast"}
          {e.surprise === "in_line" ? "" : size}. That is about the economy, not about which way price went.
        </p>
      )}

      {e.revisions.length > 0 && (
        <section>
          <h4>Changes since</h4>
          <ol className={s.revisions}>
            {e.revisions.map((r, i) => (
              <li key={i} className="num">
                <span>
                  {FIELD[r.field] ?? r.field} {r.before == null ? "arrived as" : `${formatValue(r.before, e.unit)} became`} <b>{formatValue(r.after, e.unit)}</b>
                </span>
                <span>Known since {formatDateTime(r.at, zone)}</span>
              </li>
            ))}
          </ol>
        </section>
      )}

      <KeyValue
        items={[
          { label: "Source", value: e.source },
          ...(e.provider_color ? [{ label: "Provider's colour", value: e.provider_color === "green" ? "Green" : e.provider_color === "red" ? "Red" : e.provider_color }] : []),
          ...(e.source_url && /^https?:\/\//.test(e.source_url)
            ? [{ label: "Page", value: <a href={e.source_url} target="_blank" rel="noreferrer">Open the source</a> }]
            : []),
        ]}
      />
      <Button icon={<ChartBar weight="light" size={16} />} onClick={onStudy}>
        Measure what price did
      </Button>
    </article>
  );
}
