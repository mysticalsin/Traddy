import type { Opinion } from "@/api";
import { cx } from "@/lib/cx";
import { formatPercent } from "@/lib/format";
import { ROLE, ROLES, VOTE } from "./labels";
import s from "./swarm.module.css";
import { VoteMark } from "./VoteMark";

const seatId = (o: Opinion) => `seat-${o.role}`;

/** The eight seats in fixed order. Each one jumps to what that reviewer said. */
export function Seats({ opinions }: { opinions: readonly Opinion[] }) {
  return (
    <ul className={s.seats} aria-label="How each reviewer voted">
      {ROLES.map((role) => {
        const o = opinions.find((x) => x.role === role);
        if (!o)
          return (
            <li key={role} className={s.seat}>
              <span className={s.seatName}>{ROLE[role].name}</span>
              <span className={s.seatVote}>No vote</span>
            </li>
          );
        return (
          <li key={role}>
            <button
              type="button"
              className={cx(s.seat, s.seatButton, o.vote === "veto" && s.vetoed)}
              onClick={() => {
                const el = document.getElementById(seatId(o));
                el?.scrollIntoView({ block: "center" });
                el?.focus({ preventScroll: true });
              }}
            >
              <span className={s.seatName}>{ROLE[role].name}</span>
              <span className={s.seatVote}>
                <VoteMark vote={o.vote} />
                {VOTE[o.vote]}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** What one reviewer said. The confidence line grows away from the centre, so the two columns read as a balance. */
export function Argument({ o, side, name, id }: { o: Opinion; side: "for" | "against" | "none"; name?: string; id?: string }) {
  const title = name ?? ROLE[o.role].name;
  return (
    <article className={cx(s.argument, s[side])} id={id} tabIndex={id ? -1 : undefined} aria-label={`${title}, ${VOTE[o.vote]}`}>
      <header className={s.argHead}>
        <VoteMark vote={o.vote} />
        <h4 className={s.argName}>{title}</h4>
        {o.vote === "veto" && <span className={s.vetoWord}>Veto</span>}
        {!name && <span className={s.argBrief}>{ROLE[o.role].brief}</span>}
        <span className={cx(s.confidence, "num")}>
          <span className="visually-hidden">Confidence </span>
          {formatPercent(o.confidence, 0)}
        </span>
      </header>
      <div className={s.beam} aria-hidden>
        <span style={{ transform: `scaleX(${Math.min(1, Math.max(0, o.confidence))})` }} />
      </div>
      <p className={s.headline}>{o.headline}</p>
      {o.evidence.length > 0 && (
        <ul className={cx(s.points, "num")} aria-label="Evidence">
          {o.evidence.map((e, i) => (
            <li key={i}>{e}</li>
          ))}
        </ul>
      )}
      {o.counterexamples.length > 0 && (
        <div className={s.counter}>
          <h5>But</h5>
          <ul className="num" aria-label="Counterexamples this reviewer gave against its own vote">
            {o.counterexamples.map((e, i) => (
              <li key={i}>{e}</li>
            ))}
          </ul>
        </div>
      )}
    </article>
  );
}

function Column({ title, empty, side, opinions }: { title: string; empty: string; side: "for" | "against"; opinions: readonly Opinion[] }) {
  return (
    <section className={cx(s.column, side === "against" && s.columnAgainst)} aria-label={`${title}, ${opinions.length}`}>
      <h3 className={s.columnHead}>
        {title}
        <span className="num">{opinions.length}</span>
      </h3>
      {opinions.length === 0 ? <p className={s.nobody}>{empty}</p> : opinions.map((o) => <Argument key={o.role} o={o} side={side} id={seatId(o)} />)}
    </section>
  );
}

/** Two facing columns, strongest first, with everyone who could not judge below them. */
export function Bench({ opinions }: { opinions: readonly Opinion[] }) {
  const rank = (o: Opinion) => (o.vote === "veto" ? 2 : 0) + o.confidence;
  const pick = (...votes: Opinion["vote"][]) => opinions.filter((o) => votes.includes(o.vote)).sort((a, b) => rank(b) - rank(a));
  const abstained = pick("abstain");
  return (
    <>
      <div className={s.facing}>
        <Column title="For" side="for" opinions={pick("support")} empty="No reviewer argued for this setup." />
        <Column title="Against" side="against" opinions={pick("veto", "oppose")} empty="No reviewer argued against it. That is not proof that it is good." />
      </div>
      {abstained.length > 0 && (
        <section className={s.abstained} aria-label={`Abstained, ${abstained.length}`}>
          <h3 className={s.columnHead}>
            Abstained
            <span className="num">{abstained.length}</span>
          </h3>
          <div className={s.abstainedGrid}>
            {abstained.map((o) => (
              <Argument key={o.role} o={o} side="none" id={seatId(o)} />
            ))}
          </div>
        </section>
      )}
    </>
  );
}
