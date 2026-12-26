import { useState } from "react";
import { useAction, type CardParam, type RuleCard } from "@/api";
import { Button, ConfirmDialog, errorText, Slider, toast } from "@/kit";
import { effect, formatParam } from "../model";
import s from "./rules.module.css";

/** The numbers of a rule. Moving one redraws the rule at once; nothing is stored until it is saved as a new version. */
export function Params({ card, draft, onDraft }: { card: RuleCard; draft: Record<string, number>; onDraft: (d: Record<string, number>) => void }) {
  const save = useAction("library.save_card");
  const [asking, setAsking] = useState(false);
  const changed = card.params.filter((p) => draft[p.key] !== undefined && draft[p.key] !== p.value);
  const approved = card.status === "approved";
  const store = async () => {
    const next = await save.run({ ...card, params: card.params.map((p) => ({ ...p, value: draft[p.key] ?? p.value })) });
    setAsking(false);
    if (!next) return;
    onDraft({});
    toast(approved ? `Saved as version ${next.version}. The rule is back in review.` : `Saved as version ${next.version}.`, "done");
  };
  const row = (p: CardParam) => {
    const value = draft[p.key] ?? p.value;
    const does = effect(p.key);
    return (
      <div key={p.key} className={s.param}>
        <div className={s.paramName}>
          <span className={s.paramLabel}>{p.label}</span>
          <span className={s.muted}>{p.hypothesis ? "An engineering choice. No source states it." : "Stated by a source."}</span>
        </div>
        <div className={s.paramControl}>
          <Slider
            label={p.label}
            min={p.min}
            max={p.max}
            step={p.step || (p.max - p.min) / 100}
            value={value}
            onChange={(v) => onDraft({ ...draft, [p.key]: v })}
            format={(v) => formatParam(v, p.unit)}
          />
          <span className={`${s.paramLimits} num`}>
            <span>Least {formatParam(p.min, p.unit)}</span>
            <span>Most {formatParam(p.max, p.unit)}</span>
          </span>
        </div>
        {does && (
          <dl className={s.paramDoes}>
            <div>
              <dt>Higher</dt>
              <dd>{does.up}</dd>
            </div>
            <div>
              <dt>Lower</dt>
              <dd>{does.down}</dd>
            </div>
          </dl>
        )}
      </div>
    );
  };
  return (
    <section className={s.params} aria-label="Settings of this rule">
      <h3 className={s.subhead}>Settings</h3>
      {card.params.map(row)}
      {changed.length > 0 && (
        <div className={s.paramSave} role="status">
          <span>
            {changed.map((p) => `${p.label}: ${formatParam(draft[p.key] ?? p.value, p.unit)} instead of ${formatParam(p.value, p.unit)}.`).join(" ")} The drawing shows it; the
            engine still uses the saved value.
          </span>
          <Button size="sm" onClick={() => onDraft({})}>
            Put back
          </Button>
          <Button size="sm" variant="primary" busy={save.busy} onClick={() => (approved ? setAsking(true) : void store())}>
            Save as version {card.version + 1}
          </Button>
        </div>
      )}
      {save.error && (
        <p className={s.failed} role="alert">
          The change was not saved. {errorText(save.error)}
        </p>
      )}
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        onConfirm={() => void store()}
        busy={save.busy}
        title="Send this rule back to review?"
        confirmLabel="Save and send to review"
        cancelLabel="Keep the approval"
      >
        <p>
          “{card.title}” is approved as it stands. A new version has to be read and approved again{card.gates_proposals ? ", and paper proposals stop until then" : ""}. Reviews of
          version {card.version} move into the history.
        </p>
      </ConfirmDialog>
    </section>
  );
}
