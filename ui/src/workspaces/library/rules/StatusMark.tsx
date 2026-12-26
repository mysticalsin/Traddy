import type { CardStatus } from "@/api";
import { cx } from "@/lib/cx";
import { STATUS } from "../model";
import s from "./rules.module.css";

/** A small dial that fills as a rule moves towards approval. */
export function StatusMark({ status }: { status: CardStatus }) {
  return (
    <svg className={s.mark} width="14" height="14" viewBox="0 0 14 14" aria-hidden>
      <circle cx="7" cy="7" r="6" className={status === "approved" ? s.markFull : s.markRing} strokeDasharray={status === "superseded" ? "2 2.5" : undefined} />
      {status === "in_review" && <path d="M7 1a6 6 0 0 1 0 12z" className={s.markFull} />}
      {status === "approved" && <path d="M4.2 7.2l2 2 3.6-4.2" className={s.markTick} />}
      {status === "rejected" && <path d="M4.5 4.5l5 5M9.5 4.5l-5 5" className={s.markCross} />}
    </svg>
  );
}

export function StatusLabel({ status, large }: { status: CardStatus; large?: boolean }) {
  return (
    <span className={cx(s.status, status === "approved" && s.statusOn, status === "rejected" && s.statusOff, large && s.statusLarge)}>
      <StatusMark status={status} />
      {STATUS[status]}
    </span>
  );
}
