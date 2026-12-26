import { Check } from "@phosphor-icons/react/Check";
import { Equals } from "@phosphor-icons/react/Equals";
import { Hourglass } from "@phosphor-icons/react/Hourglass";
import { Minus } from "@phosphor-icons/react/Minus";
import { X } from "@phosphor-icons/react/X";
import type { HypothesisVerdict } from "@/api/types/HypothesisVerdict";
import type { NewsHypothesis } from "@/api/types/NewsHypothesis";
import { Button } from "@/kit";
import { VERDICT_WORD } from "./model";
import s from "./news.module.css";
import { Move } from "./parts";

const MARK: Record<HypothesisVerdict, typeof Check> = { agrees: Check, disagrees: X, no_clear_effect: Equals, too_few_events: Hourglass, not_tested: Minus };

/** What was said on the left, what the data says on the right. */
export function BeliefRow({ belief: b, market, onStudy }: { belief: NewsHypothesis; market: string; onStudy?: () => void }) {
  const Mark = MARK[b.verdict];
  const evidence = b.evidence && b.evidence.charAt(0).toUpperCase() + b.evidence.slice(1);
  return (
    <li className={s.belief}>
      <div className={s.said}>
        <h3>
          {b.event} <span>on {market}</span>
        </h3>
        <p>
          {b.if_better || b.if_worse ? (
            <>
              {b.if_better && (
                <span>
                  Better: price <Move move={b.if_better} />
                </span>
              )}
              {b.if_worse && (
                <span>
                  Worse: price <Move move={b.if_worse} />
                </span>
              )}
            </>
          ) : (
            <span>Names the release without a direction</span>
          )}
          {b.weight > 0 && <span className="num">Marked {b.weight} of 4</span>}
        </p>
        <blockquote>“{b.original}”</blockquote>
        <p className={s.from}>From {b.namespace}</p>
      </div>
      <div className={s.shown}>
        <p className={s.verdictWord}>
          <Mark weight="light" size={16} aria-hidden />
          {VERDICT_WORD[b.verdict]}
        </p>
        <p>{evidence ?? (onStudy ? "Not measured yet." : "There are no prices on file for this market.")}</p>
        {onStudy && (
          <Button size="sm" onClick={onStudy}>
            Open the study
          </Button>
        )}
      </div>
    </li>
  );
}
