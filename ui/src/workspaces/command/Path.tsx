import type { ReadinessItem } from "@/api/types/ReadinessItem";
import { Button } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./command.module.css";
import { openStep } from "./steps";

/** From a new installation to the first session, as a graduated scale with the hand on the step that is next. */
export function Path({ items, current }: { items: readonly ReadinessItem[]; current?: ReadinessItem }) {
  // What blocks comes first and in order; what merely helps follows.
  const steps = [...items.filter((i) => i.required || i.id === "session"), ...items.filter((i) => !i.required && i.id !== "session")];
  const counted = steps.filter((i) => i.required || i.id === "session");
  const done = counted.filter((i) => i.done).length;
  return (
    <section className={s.path} aria-labelledby="path-title">
      <header className={s.pathHead}>
        <h2 id="path-title">Before the first session</h2>
        <span className="num">
          {done} of {counted.length} done
        </span>
      </header>
      <ol className={s.scale}>
        {steps.map((i) => {
          const now = i.id === current?.id;
          const helps = !i.required && i.id !== "session";
          return (
            <li key={i.id} className={cx(s.step, i.done && s.stepDone, now && s.stepNow, helps && s.stepHelps)} aria-current={now ? "step" : undefined}>
              <span className={s.stepState}>{i.done ? "Done" : now ? "Next" : helps ? "Optional" : "Then"}</span>
              <span className={s.stepName}>{i.label}</span>
              {/* The current step has its reason in large type above, and later steps can wait with theirs. */}
              {(i.done || helps) && <p className={s.stepDetail}>{i.detail}</p>}
              {helps && !i.done && (
                <Button size="sm" variant="quiet" onClick={() => openStep(i)}>
                  {i.action}
                </Button>
              )}
            </li>
          );
        })}
      </ol>
    </section>
  );
}
