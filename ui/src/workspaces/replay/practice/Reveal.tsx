import { ArrowRight } from "@phosphor-icons/react/ArrowRight";
import type { Ref } from "react";
import type { Instrument } from "@/api";
import { Button } from "@/kit";
import { formatDateTime, formatDuration } from "@/lib/format";
import { useDisplayZone } from "@/shell/status";
import { ANSWER_WORDS, waveWord } from "../words";
import { type Answered, isRight } from "./kinds";
import s from "./Question.module.css";

/** The move after the moment, in words. */
export function moveWords(atr: number): string {
  const size = Math.abs(atr).toFixed(1);
  return size === "0.0" ? "Ended where it was" : `${atr > 0 ? "Rose" : "Fell"} ${size} average ranges`;
}

/** Whether the rules' own trade worked. Waiting has no trade to judge. */
function tradeWords(item: Answered): string | null {
  const { right_answer, reached_target } = item.reveal;
  if (right_answer === "wait") return null;
  const trade = right_answer === "long" ? "The buy" : "The sell";
  if (reached_target == null) return `${trade} reached neither its target nor its stop in the bars shown.`;
  return reached_target ? `${trade} reached its target before its stop.` : `${trade} was stopped out before its target.`;
}

/** The two things a trader mixes up most, kept apart: whether the decision was right, and whether it paid. */
function lesson(item: Answered): string | null {
  const { right_answer, reached_target, outcome_atr } = item.reveal;
  if (right_answer !== "wait") return isRight(item) && reached_target === false ? "A right decision can lose. The rules are judged over many trades, not on this one." : null;
  if (item.answer === "wait") return Math.abs(outcome_atr) >= 1 ? "Price moved without you. Waiting was still right, because the rules were not met." : null;
  const paid = item.answer === "long" ? outcome_atr > 0 : outcome_atr < 0;
  return paid ? "Price went your way this time. The setup was still not there." : null;
}

function verdict(item: Answered): string {
  const said = item.answer;
  if (isRight(item)) return said === "wait" ? "You waited, and that was right." : `You chose ${ANSWER_WORDS[said]}, and that was right.`;
  return said === "wait" ? "You waited. That cost the chance, not money." : `You chose ${ANSWER_WORDS[said]}.`;
}

export function Reveal({ item, market, last, nextRef, onNext }: { item: Answered; market: Instrument | undefined; last: boolean; nextRef: Ref<HTMLButtonElement>; onNext: () => void }) {
  const zone = useDisplayZone();
  const { reveal } = item;
  const trade = tradeWords(item);
  const note = lesson(item);
  return (
    <>
      <div role="status" className={s.statements}>
        <section className={s.statement}>
          <h2 className={s.what}>What the rules said</h2>
          <strong className={s.ruled}>{ANSWER_WORDS[reveal.right_answer]}</strong>
          <p className={s.verdict}>{verdict(item)}</p>
          <p className={s.why}>{reveal.why}</p>
          <p className={s.fact}>Wave state: {waveWord(reveal.wave_state)}</p>
        </section>
        <section className={s.statement}>
          <h2 className={s.what}>What price did next</h2>
          <strong className={s.moved}>{moveWords(reveal.outcome_atr)}</strong>
          {trade && <p className={s.why}>{trade}</p>}
          {note && <p className={s.why}>{note}</p>}
          <p className={s.fact}>
            {market ? `${market.name}, ${market.symbol}` : reveal.instrument_id}, {formatDateTime(reveal.at, zone)}.{" "}
            {item.answered_ms != null && `Answered in ${formatDuration(item.answered_ms)}.`}
          </p>
        </section>
      </div>
      <div className={s.next}>
        <Button ref={nextRef} variant="primary" size="lg" onClick={onNext}>
          {last ? "See the result" : "Next question"}
          <ArrowRight />
        </Button>
      </div>
    </>
  );
}
