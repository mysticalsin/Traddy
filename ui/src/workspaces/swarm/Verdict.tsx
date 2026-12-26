import { SealCheck } from "@phosphor-icons/react/SealCheck";
import { SealWarning } from "@phosphor-icons/react/SealWarning";
import { useState } from "react";
import type { SwarmReview } from "@/api";
import { Button, CopyButton, StatusWord } from "@/kit";
import { cx } from "@/lib/cx";
import { OUTCOME, plural, ROLE } from "./labels";
import s from "./swarm.module.css";

/** The one word, why, and the best argument against it. */
export function Verdict({ review }: { review: SwarmReview }) {
  const { verdict: v } = review;
  return (
    <div className={s.verdict}>
      <div className={s.ruling}>
        <StatusWord size="lg" word={OUTCOME[v.outcome]} tone={v.vetoes > 0 || !review.commitments_ok ? "danger" : undefined} />
        <ul className={cx(s.reasons, "num")} aria-label="Why">
          {v.reasons.map((r, i) => (
            <li key={i}>{r}</li>
          ))}
        </ul>
        {/* A setup that may proceed already has these numbers in its reason. */}
        {v.outcome !== "proceed" && (
          <p className={cx(s.tally, "num")}>
            {v.supporting} for, {v.opposing} against, {plural(v.abstaining, "abstention")}, {plural(v.vetoes, "veto", "vetoes")}
          </p>
        )}
      </div>
      <div className={s.dissent}>
        <h3>Strongest dissent</h3>
        {v.dissent ? <p className="num">{v.dissent}</p> : <p className={s.quietText}>No reviewer gave a case against. With nothing to judge, that says little.</p>}
      </div>
    </div>
  );
}

/** Proof that nobody voted after seeing the others. */
export function Seals({ review }: { review: SwarmReview }) {
  const [open, setOpen] = useState(false);
  const votes = review.opinions.filter((o) => !o.advisory);
  return (
    <div className={s.seals}>
      <div className={s.sealLine}>
        {review.commitments_ok ? <SealCheck weight="light" size={20} aria-hidden /> : <SealWarning weight="light" size={20} className={s.vetoMark} aria-hidden />}
        <p>
          {review.commitments_ok ? (
            <>
              <strong>Verified.</strong> Each vote was sealed before anyone saw another. All {votes.length} match their seals.
            </>
          ) : (
            <>
              <strong className={s.vetoWord}>Not verified.</strong> At least one vote does not match the seal made when it was given. Do not rely on this review.
            </>
          )}
        </p>
        <Button size="sm" variant="quiet" aria-expanded={open} aria-controls="swarm-seals" onClick={() => setOpen(!open)}>
          {open ? "Hide seals" : "Show seals"}
        </Button>
      </div>
      {open && (
        <div id="swarm-seals">
          <p className={s.quietText}>A seal is the SHA-256 of the reviewer's role, vote, confidence and evidence. Changing any of them changes it.</p>
          <ul className={s.sealList}>
            {votes.map((o) => (
              <li key={o.role}>
                <span>{ROLE[o.role].name}</span>
                <code className="num" title={o.commitment}>
                  {o.commitment.slice(0, 16)}
                </code>
                <CopyButton text={o.commitment} label={`Copy the ${ROLE[o.role].name} seal`} />
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}
