import { Check } from "@phosphor-icons/react/Check";
import { Minus } from "@phosphor-icons/react/Minus";
import { X } from "@phosphor-icons/react/X";
import type { GateCheck } from "@/api";
import { cx } from "@/lib/cx";
import s from "./Report.module.css";

const STATE = {
  passed: { word: "Passed", Icon: Check },
  failed: { word: "Failed", Icon: X },
  open: { word: "Not measured", Icon: Minus },
};
const stateOf = (c: GateCheck) => (c.pass === true ? "passed" : c.pass === false ? "failed" : "open");

/** The engine's promotion checks in its own order and words. */
export function Checks({ checks }: { checks: readonly GateCheck[] }) {
  return (
    <ul className={s.checks} aria-label="Promotion checks">
      {checks.map((c) => {
        const state = stateOf(c);
        const { word, Icon } = STATE[state];
        return (
          <li key={c.id} className={cx(s.check, s[state])}>
            <span className={s.mark}>
              <Icon weight="bold" size={11} aria-hidden />
            </span>
            <div>
              <p>
                <b>{c.label}</b>
                <span className={s.state}>{word}</span>
              </p>
              <p className={cx(s.detail, "num")}>{c.detail}</p>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
