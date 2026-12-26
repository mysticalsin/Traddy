import type { Instrument, SessionMeta, SwarmReview } from "@/api";
import { useQuery } from "@/api";
import { WAVE_LABELS } from "@/charts";
import { Button, KeyValue, Panel, panelState, ProvenanceTag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatPrice } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { isBlind, OUTCOME, plural } from "./labels";
import s from "./swarm.module.css";

const WORD = { wait: "Wait", watch: "Watch", candidate: "Candidate", blocked: "Blocked" } as const;

export const openSession = (m: SessionMeta) => (m.kind === "replay" ? openWith("replay", { sessionId: m.id }) : openWith("terminal", { sessionId: m.id }));

/** What a review would judge if it were asked for now. */
export function OnTheTable({ session, zone }: { session: SessionMeta | undefined; zone: string }) {
  const view = useQuery("session.get", { id: session?.id ?? "" }, { enabled: Boolean(session) });
  if (!session)
    return (
      <Panel
        title="On the table"
        state={{ kind: "empty", title: "No session", reason: "The reviewers judge the setup in a paper session.", action: <Button onClick={() => openWith("replay", { action: "new" })}>Start a replay</Button> }}
      />
    );
  const v = view.data;
  const blind = isBlind(session);
  const pending = v?.proposals.filter((p) => p.status === "pending").length ?? 0;
  return (
    <Panel
      title="On the table"
      tag={<ProvenanceTag kind={session.provenance} />}
      actions={
        <Button size="sm" variant="quiet" onClick={() => openSession(session)}>
          Open session
        </Button>
      }
      state={panelState(view, { failed: "The session could not be read", lines: 5 })}
    >
      {v && (
        <>
          <p className={s.tableHeadline}>{v.market.decision.headline || WORD[v.market.decision.word]}</p>
          <KeyValue
            items={[
              { label: "Market", value: blind ? "Hidden, blind session" : v.instrument.symbol },
              { label: "Clock", value: blind ? "Hidden, blind session" : formatDateTime(session.clock, zone) },
              { label: "Price", value: blind ? "Hidden" : formatPrice(v.market.price, v.instrument.price_decimals) },
              { label: "Wave", value: WAVE_LABELS[v.market.wave.state] },
              { label: "Direction", value: v.market.wave.direction ? (v.market.wave.direction === "long" ? "Up" : "Down") : "None" },
              { label: "Desk says", value: WORD[v.market.decision.word] },
              { label: "Proposals waiting", value: String(pending) },
            ]}
          />
        </>
      )}
    </Panel>
  );
}

/** Earlier hearings, newest first. */
export function PastHearings({
  limit,
  reviews,
  current,
  onPick,
  sessions,
  instruments,
  zone,
}: {
  limit: number;
  reviews: readonly SwarmReview[];
  current: string | null;
  onPick: (id: string) => void;
  sessions: readonly SessionMeta[];
  instruments: readonly Instrument[];
  zone: string;
}) {
  return (
    <Panel title={reviews.length < limit ? "Past reviews" : "Newest reviews"} count={reviews.length} flush>
      <ol className={s.docket}>
        {reviews.map((r) => {
          const blind = isBlind(sessions.find((x) => x.id === r.session_id));
          const market = instruments.find((i) => i.id === r.instrument_id)?.symbol ?? r.instrument_id;
          return (
            <li key={r.id}>
              <button type="button" className={s.docketRow} aria-current={r.id === current || undefined} onClick={() => onPick(r.id)}>
                <span className={s.docketWord}>{OUTCOME[r.verdict.outcome]}</span>
                <span>
                  {blind ? "Blind session" : market}
                  {r.direction ? `, ${r.direction}` : ""}
                </span>
                <span className={cx(s.docketNote, "num")}>
                  {blind ? "Time hidden" : formatDateTime(r.at, zone)}
                  <br />
                  {r.verdict.supporting} for, {r.verdict.opposing} against
                  {r.verdict.vetoes > 0 && `, ${plural(r.verdict.vetoes, "veto", "vetoes")}`}
                  {!r.commitments_ok && ", seals not verified"}
                </span>
              </button>
            </li>
          );
        })}
      </ol>
    </Panel>
  );
}
