import { useId, useState } from "react";
import { useAction } from "@/api";
import type { Trade } from "@/api/types/Trade";
import type { TradePatch } from "@/api/types/TradePatch";
import { errorText, Field, Select, TagInput, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { Ruled } from "../Ruled";
import { SaveNote, useAutosave, useJournal } from "../shared";
import { MISTAKES } from "../words";
import s from "./Detail.module.css";

const RATING = ["", "Poor", "Below my standard", "As planned", "Good", "Textbook"];
/** An empty text clears a choice in the engine. */
const NOTHING = "";

/** The trader's own part of the record. Each answer is saved as it is given. */
export function Review({ trade: t }: { trade: Trade }) {
  const { list, playbooks, accounts } = useJournal();
  const change = useAction("journal.update");
  const writing = useAction("journal.update");
  const group = useId();
  const [failed, setFailed] = useState<TradePatch | null>(null);

  const save = async (patch: TradePatch) => {
    const ok = (await change.run({ id: t.id, patch })) !== undefined;
    setFailed(ok ? null : patch);
  };
  const note = useAutosave(t.note, async (text) => {
    const ok = (await writing.run({ id: t.id, patch: { note: text } })) !== undefined;
    if (!ok) toast("The note on this trade was not saved.", "error");
    return ok;
  });

  const setups = [...new Set([...(list.data?.setups ?? []), ...playbooks.map((p) => p.setup).filter(Boolean), ...(t.setup ? [t.setup] : [])])].sort();
  const own = list.data?.mistakes ?? [];
  const mistakes = [...own, ...MISTAKES.filter((m) => !own.some((o) => o.toLowerCase() === m.toLowerCase()))];
  const open = (known: readonly string[], used: readonly string[]) => known.filter((k) => !used.some((u) => u.toLowerCase() === k.toLowerCase())).slice(0, 6);
  const playbook = playbooks.find((p) => p.id === t.playbook_id);
  const rating = t.rating ?? 0;

  return (
    <div className={s.review}>
      <div>
        <div className={s.noteHead}>
          <span className={s.dim}>Note</span>
          <SaveNote state={note.state} error={writing.error && errorText(writing.error)} onRetry={() => void note.flush()} />
        </div>
        <Ruled label="Note on this trade" value={note.text} onChange={note.set} onBlur={() => void note.flush()} placeholder="Why you took it, what you saw, what you would do again" rows={3} />
      </div>
      <div className={s.ratingRow}>
        <div className={s.rating} role="radiogroup" aria-label="How well you traded it, 1 to 5">
          {[1, 2, 3, 4, 5].map((n) => (
            <label key={n} className={cx("num", n < rating && s.reached, n === rating && s.top5)}>
              <input type="radio" name={group} checked={n === rating} onChange={() => void save({ rating: n })} aria-label={`${n}, ${RATING[n]}`} />
              {n}
            </label>
          ))}
        </div>
        <span className={s.dim}>{rating ? RATING[rating] : "How well you traded it, whatever the result"}</span>
        {rating > 0 && (
          <button type="button" className={s.clear} onClick={() => void save({ rating: 0 })}>
            Clear
          </button>
        )}
      </div>
      <Labels name="Tags" value={t.tags} known={list.data?.tags ?? []} offered={open(list.data?.tags ?? [], t.tags)} onChange={(tags) => void save({ tags })} placeholder="Add a tag" />
      <Labels name="Mistakes" value={t.mistakes} known={mistakes} offered={open(mistakes, t.mistakes)} onChange={(m) => void save({ mistakes: m })} placeholder="None noted" />
      <div className={s.pair}>
        <Field label="Setup">
          <SetupInput value={t.setup ?? ""} known={setups} onSave={(setup) => void save({ setup })} />
        </Field>
        <Field label="Playbook">
          <Select
            value={t.playbook_id ?? NOTHING}
            onChange={(id: string) => void save({ playbook_id: id })}
            options={[
              { value: NOTHING, label: playbooks.length > 0 ? "None" : "No playbook written yet" },
              ...playbooks.map((p) => ({ value: p.id, label: p.name })),
              ...(t.playbook_id && !playbook ? [{ value: t.playbook_id, label: "Deleted playbook" }] : []),
            ]}
          />
        </Field>
        {(accounts.length > 0 || t.account_id) && (
          <Field label="Account">
            <Select
              value={t.account_id ?? NOTHING}
              onChange={(id: string) => void save({ account_id: id })}
              options={[
                { value: NOTHING, label: "None" },
                ...accounts.map((a) => ({ value: a.id, label: a.alias })),
                ...(t.account_id && !accounts.some((a) => a.id === t.account_id) ? [{ value: t.account_id, label: "Removed account" }] : []),
              ]}
            />
          </Field>
        )}
      </div>
      {playbook && playbook.rules.length > 0 && (
        <details>
          <summary>
            {playbook.rules.length} {playbook.rules.length === 1 ? "rule" : "rules"} of {playbook.name}
          </summary>
          <ol className={s.rules}>
            {playbook.rules.map((r, i) => (
              <li key={i}>{r}</li>
            ))}
          </ol>
        </details>
      )}
      {failed && change.error && (
        <p className={s.loss} role="alert">
          That change was not saved. {errorText(change.error)}{" "}
          <button type="button" className={s.clear} onClick={() => void save(failed)}>
            Save again
          </button>
        </p>
      )}
    </div>
  );
}

function Labels({ name, value, known, offered, onChange, placeholder }: { name: string; value: string[]; known: readonly string[]; offered: readonly string[]; onChange: (v: string[]) => void; placeholder: string }) {
  return (
    <div>
      <Field label={name}>
        <TagInput value={value} onChange={onChange} suggestions={known} placeholder={placeholder} />
      </Field>
      {offered.length > 0 && (
        <div className={s.suggest} role="group" aria-label={`Suggested ${name.toLowerCase()}`}>
          {offered.map((o) => (
            <button key={o} type="button" aria-label={`Add ${o}`} onClick={() => onChange([...value, o])}>
              {o}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** One setup name at a time: a new one takes the place of the old. */
function SetupInput({ value, known, onSave }: { value: string; known: string[]; onSave: (v: string) => void }) {
  return <TagInput value={value ? [value] : []} suggestions={known} placeholder="Name the setup" onChange={(v) => onSave(v[v.length - 1] ?? NOTHING)} />;
}
