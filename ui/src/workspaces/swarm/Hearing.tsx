import type { Instrument, SessionMeta, SwarmReview } from "@/api";
import { Button, ProvenanceTag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatDuration } from "@/lib/format";
import { Advice } from "./Advice";
import { Bench, Seats } from "./Bench";
import { openSession } from "./Docket";
import { isBlind } from "./labels";
import { Seals, Verdict } from "./Verdict";
import s from "./swarm.module.css";

/** One review, read top to bottom: the ruling, the dissent, the seals, the two sides, then any advice. */
export function Hearing({ review, session, instruments, zone }: { review: SwarmReview; session: SessionMeta | undefined; instruments: readonly Instrument[]; zone: string }) {
  const votes = review.opinions.filter((o) => !o.advisory);
  const instrument = instruments.find((i) => i.id === review.instrument_id);
  const blind = isBlind(session);
  const moved = session ? session.clock - review.at : 0;
  return (
    <article className={s.hearing} aria-label="Review">
      <header className={cx(s.caseLine, "num")}>
        <h2>
          {blind ? "Blind session" : (instrument?.name ?? review.instrument_id)}
          {review.direction ? `, ${review.direction}` : ", no direction"}
        </h2>
        <span>{blind ? "Market and time stay hidden until the session ends" : `As of ${formatDateTime(review.at, zone)}`}</span>
        {session ? (
          <>
            <ProvenanceTag kind={session.provenance} />
            <Button size="sm" variant="quiet" onClick={() => openSession(session)}>
              {session.name}
            </Button>
          </>
        ) : (
          <span>Its session was deleted</span>
        )}
        {moved > 0 && <span className={s.moved}>The session has moved on {formatDuration(moved)} since. This verdict is about the earlier moment.</span>}
      </header>
      <Verdict review={review} />
      <Seats opinions={votes} />
      <Seals review={review} />
      <Bench opinions={votes} />
      <Advice review={review} />
    </article>
  );
}
