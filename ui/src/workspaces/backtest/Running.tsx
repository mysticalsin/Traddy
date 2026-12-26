import { useState } from "react";
import { type Experiment, useAction } from "@/api";
import { Button, ConfirmDialog, errorText, StatusWord, Tag } from "@/kit";
import { useHotkeys } from "@/lib/hotkeys";
import { useNow } from "@/lib/hooks";
import { cx } from "@/lib/cx";
import { formatDateTime, formatDuration } from "@/lib/format";
import { useDisplayZone } from "@/shell/status";
import { drive, type Run } from "./runner";
import s from "./Running.module.css";

/** Progress as a graduated scale: one tick per unit of work, and a hand at the unit being done now. */
function Scale({ done, total }: { done: number; total: number }) {
  const at = total > 0 ? done / total : 0;
  return (
    <div className={s.scale} role="progressbar" aria-label="Units of work done" aria-valuemin={0} aria-valuemax={total} aria-valuenow={done} aria-valuetext={`${done} of ${total} units`}>
      {Array.from({ length: Math.min(total, 240) }, (_, i) => (
        <i key={i} className={cx(i / Math.min(total, 240) < at && s.past)} />
      ))}
      <span className={s.hand} style={{ left: `${at * 100}%` }} />
    </div>
  );
}

/** A run that has not ended: what it does now, what it did, and a way to stop it. */
export function Running({ e, run }: { e: Experiment; run: Run | undefined }) {
  const zone = useDisplayZone();
  const now = useNow(1000);
  const cancel = useAction("research.cancel");
  const [asking, setAsking] = useState(false);
  const driving = run?.driving ?? false;
  useHotkeys([
    { combo: "x", label: "Cancel this run", group: "Run", run: () => setAsking(true) },
    ...(driving ? [] : [{ combo: "enter", label: "Continue this run", group: "Run", run: () => void drive(e.id, e.config.name) }]),
  ]);
  const { done, total, label } = e.progress;
  const started = run?.steps[0]?.at;
  return (
    <div className={s.root}>
      <section className={s.now} aria-live="polite">
        <StatusWord
          size="md"
          word={driving ? label : e.status === "queued" ? "Registered, not started" : "Paused"}
          reason={
            driving
              ? "You can work elsewhere in Traddy. The run goes on, and you are told when it ends."
              : run?.error
                ? undefined
                : "Nothing is working on this run right now. It goes on from where it stopped."
          }
        />
        {run?.error && (
          <p className={s.error} role="alert">
            The run stopped. {errorText(run.error)}
          </p>
        )}
      </section>
      <Scale done={done} total={total} />
      <div className={cx(s.line, "num")}>
        <span>
          <b>{done}</b> of {total} units
        </span>
        <span>
          <b>{e.bars_processed.toLocaleString("en-US")}</b> bars read
        </span>
        {driving && started && (
          <span>
            <b>{formatDuration(Math.max(0, now - started))}</b> so far
          </span>
        )}
        <span className={s.buttons}>
          {!driving && (
            <Button variant="primary" onClick={() => void drive(e.id, e.config.name)}>
              {e.status === "queued" ? "Start the run" : "Continue the run"}
            </Button>
          )}
          <Button onClick={() => setAsking(true)}>Cancel run</Button>
        </span>
      </div>
      {cancel.error && (
        <p className={s.error} role="alert">
          It could not be canceled. {errorText(cancel.error)}
        </p>
      )}
      <div className={s.below}>
        <section>
          <h2>Done so far</h2>
          {run && run.steps.length > 0 ? (
            <ol className={cx(s.steps, "num")}>
              {run.steps
                .slice()
                .reverse()
                .map((x) => (
                  <li key={x.at}>
                    <span>{x.label}</span>
                    <span>{formatDuration(x.ms)}</span>
                  </li>
                ))}
            </ol>
          ) : (
            <p className={s.quiet}>{done > 0 ? `${done} units were done earlier. Their times were not kept.` : "The first step has not finished yet."}</p>
          )}
        </section>
        <section>
          <h2>What was written down first</h2>
          <blockquote>{e.config.hypothesis}</blockquote>
          <p className={cx(s.quiet, "num")}>
            Locked {formatDateTime(e.created_at, zone)}. <Tag>Holdout sealed</Tag>
          </p>
        </section>
      </div>
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        danger
        busy={cancel.busy}
        title="Cancel this run?"
        confirmLabel="Cancel run"
        cancelLabel="Keep running"
        onConfirm={() => void cancel.run({ id: e.id }).then(() => setAsking(false))}
      >
        <p>It cannot be continued afterwards. The experiment stays in the list as canceled, so the attempt is not forgotten.</p>
      </ConfirmDialog>
    </div>
  );
}
