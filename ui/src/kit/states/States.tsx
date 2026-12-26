import { ClockCountdown } from "@phosphor-icons/react/ClockCountdown";
import { WarningOctagon } from "@phosphor-icons/react/WarningOctagon";
import type { ReactNode } from "react";
import { formatRelative } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { Button } from "../forms/Button";
import s from "./States.module.css";

/** Says what belongs here, why it is empty, and offers one way forward. */
export function EmptyState({ title, reason, action }: { title: string; reason: ReactNode; action?: ReactNode }) {
  return (
    <div className={s.state}>
      <h3 className={s.title}>{title}</h3>
      <p className={s.text}>{reason}</p>
      {action && <div className={s.action}>{action}</div>}
    </div>
  );
}

/** Part of the engine's refusal while a blind session runs (`nothing_blind` in crates/app/src/market.rs). */
export const COVERED = "stay covered while a blind session runs";

/** Says what failed and what to do about it. */
export function ErrorState({ title, detail, onRetry, action }: { title: string; detail?: ReactNode; onRetry?: () => void; action?: ReactNode }) {
  // Nothing failed: this is what a blind session is for.
  if (typeof detail === "string" && detail.includes(COVERED)) return <EmptyState title="Covered for now" reason={detail} />;
  return (
    <div className={s.state} role="alert">
      <h3 className={`${s.title} ${s.failed}`}>
        <WarningOctagon weight="light" size={20} aria-hidden />
        {title}
      </h3>
      {detail && <p className={s.text}>{detail}</p>}
      {(onRetry || action) && (
        <div className={s.action}>
          {onRetry && <Button onClick={onRetry}>Try again</Button>}
          {action}
        </div>
      )}
    </div>
  );
}

/** An amber line that gives the age of what is on screen. */
export function StaleNote({ asOf, reason }: { asOf: number; reason?: string }) {
  const now = useNow(10_000);
  return (
    <p className={s.stale} role="note">
      <ClockCountdown weight="light" size={16} aria-hidden />
      <span>
        Stale. Last updated {formatRelative(asOf, now)}.{reason ? ` ${reason}` : ""}
      </span>
    </p>
  );
}
