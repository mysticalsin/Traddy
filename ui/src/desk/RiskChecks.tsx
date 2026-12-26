import { Check } from "@phosphor-icons/react/Check";
import { Question } from "@phosphor-icons/react/Question";
import { X } from "@phosphor-icons/react/X";
import type { CheckStatus, RiskDecision } from "@/api";
import { cx } from "@/lib/cx";
import s from "./RiskChecks.module.css";
import { fixFor } from "./words";

const WORD: Record<CheckStatus, string> = { pass: "Passed", fail: "Failed", missing: "Missing" };
const RANK: Record<CheckStatus, number> = { fail: 0, missing: 1, pass: 2 };
const ICON = { pass: Check, fail: X, missing: Question };

/** Every risk check with its sentence, what stops the order first. `onlyProblems` leaves the passed ones out. */
export function RiskChecks({ decision, onlyProblems }: { decision: RiskDecision; onlyProblems?: boolean }) {
  const count = (k: CheckStatus) => decision.checks.filter((c) => c.status === k).length;
  const rows = decision.checks.filter((c) => !onlyProblems || c.status !== "pass").sort((a, b) => RANK[a.status] - RANK[b.status]);
  return (
    <div className={s.root}>
      <p className={cx(s.sum, "num")}>
        <b>Risk checks</b> {count("pass")} passed, <span className={count("fail") ? s.fail : undefined}>{count("fail")} failed</span>,{" "}
        <span className={count("missing") ? s.missing : undefined}>{count("missing")} missing</span>
      </p>
      <ul className={s.list}>
        {rows.map((c) => {
          const Icon = ICON[c.status];
          const fix = c.status === "pass" ? null : fixFor(c);
          return (
            <li key={c.id} className={cx(s.row, s[c.status])}>
              <Icon weight={c.status === "pass" ? "light" : "bold"} size={12} aria-hidden />
              <span>
                <span className="visually-hidden">{WORD[c.status]}: </span>
                {c.status !== "pass" && <b>{c.label}. </b>}
                {c.message}
                {fix && (
                  <button type="button" className={s.fix} onClick={fix.open}>
                    {fix.label}
                  </button>
                )}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
