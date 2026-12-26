import type { ReactNode } from "react";
import type { RpcError } from "@/api";
import { Button, StatusWord } from "@/kit";
import { cx } from "@/lib/cx";
import { useHotkeys } from "@/lib/hotkeys";
import s from "./preferences.module.css";

/** What an engine failure says, with its hint. */
export const why = (e: RpcError | undefined) => (e ? [e.message, e.hint].filter(Boolean).join(" ") : "");

/** Opens a section with the one thing to know about it, set large. */
export function Lead({ section, word, tone, reason, children }: { section: string; word: string; tone?: "warn" | "danger"; reason: ReactNode; children?: ReactNode }) {
  return (
    <header className={s.lead}>
      <h2 className="visually-hidden">{section}</h2>
      <StatusWord word={word} tone={tone} reason={reason} />
      {children && <div className={s.leadActions}>{children}</div>}
    </header>
  );
}

/** One setting: what it means, the control, and what the present value amounts to. */
export function Setting({ label, what, children, result, aside, tone }: { label: string; what: ReactNode; children: ReactNode; result?: ReactNode; aside?: ReactNode; tone?: "warn" }) {
  return (
    <div className={s.setting}>
      <div className={s.settingText}>
        <h3 className={s.settingName}>{label}</h3>
        <p className={s.quiet}>{what}</p>
      </div>
      <div className={s.settingControl}>{children}</div>
      <div className={s.settingResult}>
        <p className={tone === "warn" ? s.warn : undefined} aria-live="polite">
          {result}
        </p>
        {aside && <p className={s.quiet}>{aside}</p>}
      </div>
    </div>
  );
}

/** An outcome in place, under the control that caused it. */
export function Failure({ title, error }: { title: string; error: RpcError | undefined }) {
  if (!error) return null;
  return (
    <p className={s.failure} role="alert">
      <b>{title}.</b> {why(error)}
    </p>
  );
}

export interface Change {
  label: string;
  from: string;
  to: string;
  /** What this change breaks, in a few words. */
  warning?: string;
}

/** Lists every unsaved change, from what to what, beside the button that saves them. */
export function SaveBar({ changes, what, busy, error, onSave, onDiscard }: { changes: readonly Change[]; what: string; busy: boolean; error: RpcError | undefined; onSave: () => void; onDiscard: () => void }) {
  const dirty = changes.length > 0;
  useHotkeys([{ combo: "mod+s", label: "Save the changes on screen", group: "Preferences", run: () => dirty && !busy && onSave() }]);
  if (!dirty) return null;
  return (
    <section className={s.save} aria-label="Unsaved changes">
      <div className={s.saveHead}>
        <h3 className={s.saveTitle} aria-live="polite">
          {changes.length === 1 ? "1 change" : `${changes.length} changes`}, not saved yet
        </h3>
        <div className={s.saveActions}>
          <Button onClick={onDiscard} disabled={busy}>
            Discard
          </Button>
          <Button variant="primary" busy={busy} onClick={onSave}>
            Save {what}
          </Button>
        </div>
      </div>
      <Failure title={`The ${what} were not saved`} error={error} />
      <ul className={s.changes} tabIndex={0} aria-label="What will change">
        {changes.map((c) => (
          <li key={c.label} className={c.from.length + c.to.length > 48 ? s.changeLong : undefined}>
            <span className={s.quiet}>{c.label}</span>
            <span className={cx(s.changeValues, "num")}>
              <span className={s.quiet}>{c.from}</span>
              <span aria-hidden>→</span>
              <span className="visually-hidden">becomes</span>
              <b className={c.warning ? s.warn : undefined}>
                {c.to}
                {c.warning && `, ${c.warning}`}
              </b>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
