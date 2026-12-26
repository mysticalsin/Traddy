import { memo, useState } from "react";
import type { Instrument, JudgeOutcome, Proposal, SessionMeta } from "@/api";
import { Button, errorText, Field, Tag, TextInput } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDuration, formatMoney, formatPrice, formatQuantity, formatR, formatTime, zoneName } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { calm } from "./calm";
import s from "./Proposals.module.css";
import { RiskChecks } from "./RiskChecks";
import type { Desk } from "./types";
import { marketZone, openCard, PROPOSAL } from "./words";

const VERDICT: Record<JudgeOutcome, string> = { proceed: "Proceed", wait: "Wait", reject: "Reject" };

/** Paper proposals: what waits for a decision first, and what became of the earlier ones. */
export const Proposals = calm(function Proposals({ desk }: { desk: Desk }) {
  const { view } = desk;
  if (!view) return null;
  const waiting = view.proposals.filter((p) => p.status === "pending");
  const newestFirst = [...view.proposals].sort((a, b) => b.created_at - a.created_at);
  // A blocked proposal stays in full while it is the latest word, because it says what to fix.
  const blocked = waiting.length === 0 && newestFirst[0]?.status === "blocked" ? newestFirst[0] : undefined;
  const earlier = newestFirst.filter((p) => p.status !== "pending" && p !== blocked);
  const shared = { desk, instrument: view.instrument, currency: view.account.currency, meta: view.meta };
  return (
    <div className={s.root}>
      {waiting.map((p) => (
        <Card key={p.id} p={p} {...shared} />
      ))}
      {blocked && <Card p={blocked} {...shared} />}
      {waiting.length === 0 && !blocked && (
        <p className={s.none}>No proposal is waiting. One appears when a wave is confirmed and nothing mandatory speaks against it.</p>
      )}
      {earlier.length > 0 && <Earlier list={earlier} instrument={view.instrument} />}
    </div>
  );
});

function Card({ p, desk, instrument: i, currency, meta }: { p: Proposal; desk: Desk; instrument: Instrument; currency: string; meta: SessionMeta }) {
  const [reason, setReason] = useState("");
  const [needsReason, setNeedsReason] = useState(false);
  const [sent, setSent] = useState<"approve" | "reject" | null>(null);
  const money = (v: number) => formatMoney(v, { currency });
  const price = (v: number) => formatPrice(v, i.price_decimals);
  const zone = marketZone(i);
  const open = p.status === "pending" && !desk.readOnly;
  const decide = async (approve: boolean) => {
    if (!approve && reason.trim() === "") return setNeedsReason(true);
    setSent(approve ? "approve" : "reject");
    await desk.decide(p.id, approve, reason);
    setSent(null);
  };
  const long = p.direction === "long";
  const unapproved = desk.view?.market.wave.unapproved_rules ?? [];

  return (
    <article className={s.card} aria-label={`Paper proposal, ${long ? "buy" : "sell"} ${i.symbol}`}>
      <header className={s.head}>
        <h2>
          {long ? "Buy" : "Sell"} {formatQuantity(p.qty, 4)} {i.qty_label}
        </h2>
        <Tag tone={p.status === "blocked" ? "danger" : "strong"}>{PROPOSAL[p.status]}</Tag>
      </header>
      {p.status === "pending" && (
        <p className={cx(s.expiry, "num")}>
          Expires {formatTime(p.expires_at, zone)} {zoneName(zone, p.expires_at)}, in {formatDuration(Math.max(0, p.expires_at - meta.clock)).replace(" 00s", "")} on the session clock
        </p>
      )}
      <Ladder p={p} price={price} />
      <dl className={cx(s.facts, "num")}>
        <div>
          <dt>Risk</dt>
          <dd>
            {money(p.risk_micros)} <small>1R</small>
          </dd>
        </div>
        <div>
          <dt>Reward</dt>
          <dd>{formatR(p.reward_r, 1)}</dd>
        </div>
        <div>
          <dt>Costs</dt>
          <dd>{money(p.est_cost_micros)}</dd>
        </div>
      </dl>
      {p.review && (
        <section className={s.swarm}>
          <p>
            <b>Swarm: {VERDICT[p.review.verdict.outcome].toLowerCase()}.</b>{" "}
            <span className="num">
              {p.review.verdict.supporting} for, {p.review.verdict.opposing} against, {p.review.verdict.abstaining} abstained
              {p.review.verdict.vetoes > 0 ? `, ${p.review.verdict.vetoes} veto${p.review.verdict.vetoes === 1 ? "" : "es"}` : ""}.
            </span>{" "}
            <button type="button" className={s.link} onClick={() => openWith("swarm", { reviewId: p.review?.id, sessionId: meta.id })}>
              Read the review
            </button>
          </p>
          <p className={s.dissent}>{p.review.verdict.dissent ? `Strongest objection: ${p.review.verdict.dissent}` : "No reviewer objected."}</p>
        </section>
      )}
      {p.status === "blocked" && p.risk.reasons.length === 0 && <p className={s.bad}>{p.reason ?? "The engine blocked this proposal."}</p>}
      <details className={s.checks} open={p.status === "blocked"}>
        <summary>
          {p.risk.allowed ? `All ${p.risk.checks.length} risk checks passed` : `${p.risk.checks.filter((c) => c.status !== "pass").length} of ${p.risk.checks.length} risk checks stop this`}
        </summary>
        <RiskChecks decision={p.risk} onlyProblems={p.status === "blocked"} />
      </details>
      {p.status === "blocked" && unapproved.length > 0 && (
        <ul className={s.rules}>
          {unapproved.map((r) => (
            <li key={r}>
              Rule card <code>{r}</code> is not approved.{" "}
              <button type="button" className={s.link} onClick={openCard(r).open}>
                Read the rule
              </button>
            </li>
          ))}
        </ul>
      )}
      {open && (
        <>
          <Field label="Reason" error={needsReason && reason.trim() === "" ? "Write why you reject it. One line is enough." : null} hint="Kept with the proposal. Needed to reject.">
            <TextInput value={reason} onChange={setReason} maxLength={300} />
          </Field>
          {desk.actionError && (
            <p className={s.bad} role="alert">
              {errorText(desk.actionError)}
            </p>
          )}
          <div className={s.acts}>
            <Button variant="primary" busy={sent === "approve"} disabled={desk.busy && sent !== "approve"} onClick={() => void decide(true)}>
              Approve, risk {money(p.risk_micros)}
            </Button>
            <Button busy={sent === "reject"} disabled={desk.busy && sent !== "reject"} onClick={() => void decide(false)}>
              Reject
            </Button>
          </div>
        </>
      )}
    </article>
  );
}

/** Target, entry and stop at their true distances, highest price on top. */
function Ladder({ p, price }: { p: Proposal; price: (v: number) => string }) {
  const rows = [
    { k: "Target", v: p.target },
    { k: `Entry, ${p.kind}`, v: p.entry },
    { k: "Stop", v: p.stop },
  ].sort((a, b) => b.v - a.v);
  const top = rows[0]!.v;
  const span = top - rows[2]!.v || 1;
  // Drawn to scale, except that the entry keeps enough room for its label.
  const middle = Math.min(77, Math.max(23, ((top - rows[1]!.v) / span) * 100));
  const at = [0, middle, 100];
  return (
    <div className={cx(s.ladder, "num")}>
      <svg viewBox="0 0 9 100" preserveAspectRatio="none" aria-hidden>
        <path d={`M4.5 0V100M0 0H9M0 ${middle}H9M0 100H9`} vectorEffect="non-scaling-stroke" />
      </svg>
      <dl>
        {rows.map((r, n) => (
          <div key={r.k} style={{ top: `${at[n]}%` }}>
            <dt>{r.k}</dt>
            <dd>{price(r.v)}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

const Earlier = memo(function Earlier({ list, instrument }: { list: Proposal[]; instrument: Instrument }) {
  const zone = marketZone(instrument);
  return (
    <details className={s.earlier}>
      <summary>
        {list.length} earlier {list.length === 1 ? "proposal" : "proposals"}
      </summary>
      <ul>
        {list.map((p) => (
          <li key={p.id}>
            <span className="num">{formatTime(p.created_at, zone)}</span>
            <span>
              {p.direction === "long" ? "Buy" : "Sell"} at <span className="num">{formatPrice(p.entry, instrument.price_decimals)}</span>. {PROPOSAL[p.status]}
              {p.reason ? `: ${p.reason}` : ""}
            </span>
          </li>
        ))}
      </ul>
    </details>
  );
});
