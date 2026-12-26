import { Check } from "@phosphor-icons/react/Check";
import { ClockCountdown } from "@phosphor-icons/react/ClockCountdown";
import { Question } from "@phosphor-icons/react/Question";
import type { PolicyStatus } from "@/api/types/PolicyStatus";
import { errorText } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./accounts.module.css";
import { STATUS_WORD } from "./model";

export function Failure({ error }: { error: unknown }) {
  if (!error) return null;
  return (
    <p className={s.failure} role="alert">
      {errorText(error)}
    </p>
  );
}

const MARK: Record<PolicyStatus, typeof Check> = { verified: Check, unverified: Question, stale: ClockCountdown };

export function RuleStatus({ status }: { status: PolicyStatus }) {
  const Mark = MARK[status];
  return (
    <span className={cx(s.ruleStatus, status !== "verified" && s.warn)}>
      <Mark weight="light" size={14} aria-hidden />
      {STATUS_WORD[status]}
    </span>
  );
}
