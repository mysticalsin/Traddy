import { type RuleCard, useQuery } from "@/api";
import { Button, StatusWord } from "@/kit";
import { openWith } from "@/lib/handoff";
import { go, type Place } from "@/shell/router";
import { ROUTES } from "@/routes";
import { WavePlate } from "../drawings/WavePlate";
import { group, isApproved } from "../model";
import s from "./rules.module.css";

/** Shown once, right after the approval that opened the gate: what has changed and what is still missing. */
export function Unlocked({ cards, onMirror, onBack }: { cards: readonly RuleCard[]; onMirror: (id: string) => void; onBack: () => void }) {
  const status = useQuery("system.status", {});
  const g = group(cards);
  const both = isApproved(g.mirror);
  const open = status.data?.readiness.filter((r) => r.required && !r.done && r.route !== "library") ?? [];
  return (
    <div className={s.unlocked}>
      <StatusWord
        size="lg"
        word="Unlocked"
        reason={
          both
            ? "Every definition is approved. A confirmed wave in either direction may now lead to a paper proposal. You still decide on each one."
            : `All ${g.required.length} definitions are approved. A confirmed rising wave may now lead to a paper proposal. You still decide on each one.`
        }
      />
      <WavePlate rules={g.required} active={null} height={240} />
      {open.length > 0 && (
        <section aria-label="Still needed">
          <h3 className={s.subhead}>Still needed before the first proposal</h3>
          <ul className={s.needs}>
            {open.map((r) => (
              <li key={r.id}>
                <span>
                  <strong>{r.label}</strong> <span className={s.muted}>{r.detail}</span>
                </span>
                {ROUTES.some((x) => x.id === r.route) && (
                  <Button size="sm" onClick={() => go(r.route as Place)}>
                    {r.action}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      <div className={s.openingActions}>
        <Button variant="primary" onClick={() => openWith("terminal", {})}>
          Open the terminal
        </Button>
        {g.mirror && !both && <Button onClick={() => onMirror(g.mirror!.id)}>Review the mirror rule for falling waves</Button>}
        <Button variant="quiet" onClick={onBack}>
          Back to the rules
        </Button>
      </div>
    </div>
  );
}
