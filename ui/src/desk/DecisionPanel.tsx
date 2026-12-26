import { memo, useMemo } from "react";
import { type CircuitBreaker, type MarketState, type Reconciliation, type SessionMeta, useQuery } from "@/api";
import { WaveRail, type WaveState } from "@/charts";
import { SkeletonLines } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDuration, formatRelative, formatTime, zoneName } from "@/lib/format";
import { isHidden } from "@/lib/session";
import { go, type Place } from "@/shell/router";
import { calm } from "./calm";
import s from "./DecisionPanel.module.css";
import { EvidenceLedger } from "./EvidenceLedger";
import type { Desk } from "./types";
import { afterWord, capital, REGIME, SESSION } from "./words";

/** What the desk says to do and why: the decision, the wave, the evidence, the case against, and how fresh it all is.
 *  A narrow screen shows it in two parts, "head" above the chart and "rest" below it. */
export const DecisionPanel = calm(function DecisionPanel({ desk, part }: { desk: Desk; part?: "head" | "rest" }) {
  const { view } = desk;
  const { zone } = desk;
  if (!view)
    return (
      <div className={s.root} aria-busy="true">
        <SkeletonLines lines={6} />
      </div>
    );
  return (
    <div className={s.root}>
      {part !== "rest" && (
        <Decision market={view.market} blockers={view.blockers} breaker={view.breaker} reconciliation={view.reconciliation} over={desk.readOnly ? view.meta.status : null} />
      )}
      {part !== "head" && (
        <>
          <Wave market={view.market} zone={zone} name={isHidden(view.meta) ? "Hidden market" : view.instrument.symbol} />
          <Evidence evidence={view.market.evidence} />
          <Fresh market={view.market} zone={zone} blind={isHidden(view.meta)} />
        </>
      )}
    </div>
  );
});

const Decision = memo(function Decision({
  market,
  blockers,
  breaker,
  reconciliation,
  over,
}: {
  market: MarketState;
  blockers: string[];
  breaker: CircuitBreaker;
  reconciliation: Reconciliation;
  over: SessionMeta["status"] | null;
}) {
  const { decision, wave } = market;
  const sentence = afterWord(decision);
  const said = `${decision.headline} ${sentence}`;
  const change = [wave.next, ...decision.reasons].filter((r, i, all) => r && !said.includes(r) && !blockers.includes(r) && all.indexOf(r) === i).slice(0, 3);
  const stops = [...blockers.filter((b) => !said.includes(b)), ...reconciliation.issues, ...(breaker.tripped && breaker.reason && blockers.length === 0 ? [breaker.reason] : [])];
  return (
    <section className={s.decision} aria-label="Decision">
      {over && <p className={s.over}>{over === "halted" ? "Halted session, read only. This is where it stopped." : "Finished session, read only. This is where it ended."}</p>}
      <p className={s.word} data-word={decision.word}>
        {capital(decision.word)}
      </p>
      <p className={s.sentence}>{sentence}</p>
      {change.length > 0 && (
        <ul className={s.change} aria-label="What would change it">
          {change.map((r) => (
            <li key={r}>{r}</li>
          ))}
        </ul>
      )}
      {!over && stops.length > 0 && <Blockers stops={stops} />}
    </section>
  );
});

/** So many stops are read at once; the rest are one press away. */
const FEW = 3;

/** Why no order would be accepted, with a way to each thing that is not set up yet. */
function Blockers({ stops }: { stops: string[] }) {
  const status = useQuery("system.status", {});
  const todo = (status.data?.readiness ?? []).filter((r) => r.required && !r.done);
  return (
    <div className={s.blockers}>
      <h2>No order would be accepted now</h2>
      <ul>
        {stops.slice(0, FEW).map((b) => (
          <li key={b}>{b}</li>
        ))}
      </ul>
      {stops.length > FEW && (
        <details className={s.details}>
          <summary>{stops.length - FEW} more</summary>
          <ul>
            {stops.slice(FEW).map((b) => (
              <li key={b}>{b}</li>
            ))}
          </ul>
        </details>
      )}
      {todo.length > 0 && (
        <p>
          {todo.map((r) => (
            <button key={r.id} type="button" className={s.link} title={r.detail} onClick={() => go(r.route as Place)}>
              {r.action}
            </button>
          ))}
        </p>
      )}
    </div>
  );
}

const Wave = memo(function Wave({ market, zone, name }: { market: MarketState; zone: string; name: string }) {
  const { wave } = market;
  const reached = useMemo(() => {
    const at: Partial<Record<WaveState, number>> = {};
    for (const t of wave.transitions) at[t.to] = t.at;
    at[wave.state] ??= wave.since;
    return at;
  }, [wave.transitions, wave.state, wave.since]);
  const rail = { state: wave.state, direction: wave.direction, reached, timezone: zone, reason: wave.abstain_reasons[0] };
  return (
    <section className={s.block} aria-label="Wave">
      <WaveRail label={`${name}, 15-minute wave`} size="compact" {...rail} />
      {wave.state === "ABSTAIN" && wave.abstain_reasons[0] && <p className={s.quiet}>{wave.abstain_reasons[0]}</p>}
      <details className={s.details}>
        <summary>Every step and when it was reached</summary>
        <WaveRail label={`${name}, every wave state`} size="full" {...rail} />
        {wave.rejected.length > 0 && (
          <>
            <h2 className={s.small}>Turned down before</h2>
            <ul className={s.plain}>
              {wave.rejected.slice(0, 3).map((r) => (
                <li key={`${r.at}${r.kind}`}>
                  <span className="num">{formatTime(r.at, zone)}</span> {r.reason}
                </li>
              ))}
            </ul>
          </>
        )}
      </details>
    </section>
  );
});

const Evidence = memo(function Evidence({ evidence }: { evidence: MarketState["evidence"] }) {
  const against = [...new Set([...evidence.vetoes, ...evidence.contrary])];
  return (
    <section className={s.block} aria-label="Evidence">
      <EvidenceLedger evidence={evidence} />
      <h2 className={s.small}>Best arguments against</h2>
      {against.length === 0 ? (
        <p className={s.quiet}>{evidence.direction ? "None found. That is worth doubting." : "No direction is being argued, so there is nothing to argue against."}</p>
      ) : (
        <ul className={s.plain}>
          {against.slice(0, 4).map((a) => (
            <li key={a}>
              {evidence.vetoes.includes(a) && <b>Rules it out. </b>}
              {a}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
});

const Fresh = memo(function Fresh({ market, zone, blind }: { market: MarketState; zone: string; blind: boolean }) {
  const { quality, session, volatility, liquidity, news, uncertainty, event_time } = market;
  const stale = quality.status !== "fresh";
  const next = news.next;
  const facts: [string, string, boolean?][] = [
    ["Data", stale ? quality.note : quality.age_ms ? `Fresh, ${formatDuration(quality.age_ms)} old` : "Fresh", stale],
    ["Session", session.ends_at ? `${SESSION[session.name]}, until ${formatTime(session.ends_at, zone)}` : SESSION[session.name]],
    ["Volatility", volatility.rank_pct == null ? REGIME[volatility.regime] : `${REGIME[volatility.regime]}, rank ${Math.round(volatility.rank_pct)} of 100`],
    ["Spread", liquidity.spread_ticks == null ? "Unknown" : `${liquidity.spread_ticks} ticks${liquidity.spread_ratio != null ? `, ${liquidity.spread_ratio.toFixed(1)} times usual` : ""}`],
    ["News", next ? `${next.title}, ${next.currency}, ${formatRelative(next.at, event_time)}` : news.note, news.blackout || !news.calendar_covers],
  ];
  return (
    <section className={s.block} aria-label="Freshness">
      <h2 className={s.small}>
        As of <span className="num">{formatTime(event_time, zone)}</span> {blind ? "" : zoneName(zone, event_time)}
      </h2>
      <dl className={s.facts}>
        {facts.map(([k, v, warn]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd className={cx("num", warn && s.warn)}>{v}</dd>
          </div>
        ))}
      </dl>
      {uncertainty.length > 0 && (
        <details className={s.details}>
          <summary>
            Not certain about {uncertainty.length} {uncertainty.length === 1 ? "thing" : "things"}
          </summary>
          <ul className={s.plain}>
            {uncertainty.map((u) => (
              <li key={u}>{u}</li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
});
