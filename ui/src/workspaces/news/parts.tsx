import { ArrowDown } from "@phosphor-icons/react/ArrowDown";
import { ArrowUp } from "@phosphor-icons/react/ArrowUp";
import { X } from "@phosphor-icons/react/X";
import type { ReactNode } from "react";
import { useAction } from "@/api";
import type { ImportSummary } from "@/api/types/ImportSummary";
import type { Impact } from "@/api/types/Impact";
import type { PriceMove } from "@/api/types/PriceMove";
import { Button, errorText, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { IMPACT_LEVEL, IMPACT_WORD } from "./model";
import s from "./news.module.css";

/** Three graduated ticks, filled up to the level. The word stands beside it or is its name. */
export function ImpactMark({ impact, word = false }: { impact: Impact; word?: boolean }) {
  const level = IMPACT_LEVEL[impact];
  return (
    <span className={s.impact}>
      <svg width="13" height="12" viewBox="0 0 13 12" role={word ? undefined : "img"} aria-hidden={word || undefined} aria-label={word ? undefined : `${IMPACT_WORD[impact]} impact`}>
        {[1, 2, 3].map((i) => (
          <rect key={i} x={(i - 1) * 5} y={12 - i * 4} width="3" height={i * 4} fill={i <= level ? "var(--ink)" : "var(--line-strong)"} />
        ))}
      </svg>
      {word && <span>{IMPACT_WORD[impact]}</span>}
    </span>
  );
}

/** "up" or "down" with its arrow. */
export function Move({ move }: { move: PriceMove }) {
  const Arrow = move === "up" ? ArrowUp : ArrowDown;
  return (
    <span className={s.move}>
      <Arrow weight="light" size={14} aria-hidden />
      {move}
    </span>
  );
}

/** What went wrong with an action, in place. */
export function Failure({ error }: { error: unknown }) {
  if (!error) return null;
  return (
    <p className={s.failure} role="alert">
      {errorText(error)}
    </p>
  );
}

/** What an import did, row by row where it matters. */
export function ImportResult({ summary, noun }: { summary: ImportSummary; noun: string }) {
  const fact = (n: number, text: string) => (
    <div className={s.tally}>
      <dt>{text}</dt>
      <dd className="num">{n.toLocaleString("en-US")}</dd>
    </div>
  );
  return (
    <div className={s.result}>
      <dl className={s.tallies}>
        {fact(summary.imported, `${noun} added`)}
        {fact(summary.duplicates, "Already known")}
        {fact(summary.skipped, "Left out")}
      </dl>
      {summary.notes.length > 0 && (
        <ul className={s.notes}>
          {summary.notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
      {summary.errors.length > 0 && (
        <div className={s.rowErrors} tabIndex={0} role="region" aria-label="Rows with problems">
          <table>
            <thead>
              <tr>
                <th scope="col">Line</th>
                <th scope="col">What is wrong</th>
              </tr>
            </thead>
            <tbody>
              {summary.errors.map((e, i) => (
                <tr key={i}>
                  <td className="num">{e.line}</td>
                  <td>{e.message}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

/** Loads the labelled synthetic markets and calendar, for trying things out. */
export function LoadSample({ variant = "secondary" }: { variant?: "primary" | "secondary" }) {
  const sample = useAction("system.load_sample");
  const load = async () => {
    const done = await sample.run({});
    if (done) toast(`Sample loaded: ${done.datasets.length} synthetic markets and ${done.events.toLocaleString("en-US")} synthetic releases`, "done");
  };
  return (
    <>
      <Button variant={variant} busy={sample.busy} onClick={load}>
        {sample.busy ? "Generating the sample" : "Load synthetic sample"}
      </Button>
      <Failure error={sample.error} />
    </>
  );
}

/** A slim line above the content with one way out of the state it describes. */
export function Notice({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className={s.notice} role="status">
      <span>{children}</span>
      {action}
    </div>
  );
}

export function StepRail({ steps, at }: { steps: readonly string[]; at: number }) {
  return (
    <ol className={s.steps} aria-label="Steps">
      {steps.map((name, i) => (
        <li key={name} className={cx(i === at && s.stepOn, i < at && s.stepDone)} aria-current={i === at ? "step" : undefined}>
          {name}
        </li>
      ))}
    </ol>
  );
}

export const closeIcon = <X weight="light" size={14} />;
