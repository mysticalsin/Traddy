import { useState } from "react";
import { refreshAll, useAction } from "@/api";
import type { Trade } from "@/api/types/Trade";
import type { TradePatch } from "@/api/types/TradePatch";
import { Button, ConfirmDialog, errorText, Field, Popover, Select, TagInput, toast } from "@/kit";
import { useJournal } from "../shared";
import { MISTAKES, trades as count } from "../words";
import s from "./Trades.module.css";

const merge = (a: readonly string[], b: readonly string[]) => [...new Set([...a, ...b])];

/** Changes to every ticked trade. The engine changes one trade per request, so this counts as it goes. */
export function BulkBar({ picked, shown, onAll, onClear }: { picked: Trade[]; shown: number; onAll: () => void; onClear: () => void }) {
  const { list, playbooks } = useJournal();
  const update = useAction("journal.update", { quiet: true });
  const remove = useAction("journal.delete");
  const [done, setDone] = useState<number | null>(null);
  const [asking, setAsking] = useState(false);

  const change = async (what: string, patch: (t: Trade) => TradePatch) => {
    let ok = 0;
    setDone(0);
    for (const t of picked) {
      if ((await update.run({ id: t.id, patch: patch(t) })) === undefined) break;
      ok += 1;
      setDone(ok);
    }
    setDone(null);
    refreshAll();
    if (ok === picked.length) toast(`${what} on ${count(ok)}`, "done");
  };
  const busy = done !== null;

  return (
    <div className={s.bulk} role="group" aria-label="Actions on picked trades">
      <b className="num" role="status">
        {busy ? `Changing ${done} of ${picked.length}` : `${picked.length.toLocaleString("en-US")} picked`}
      </b>
      <Labels name="Tags" known={list.data?.tags ?? []} busy={busy} onAdd={(add) => void change("Tags added", (t) => ({ tags: merge(t.tags, add) }))} />
      <Labels name="Mistakes" known={merge(list.data?.mistakes ?? [], MISTAKES)} busy={busy} onAdd={(add) => void change("Mistakes added", (t) => ({ mistakes: merge(t.mistakes, add) }))} />
      {playbooks.length > 0 && (
        <span className={s.bulkSelect}>
          <Select label="Set the playbook" placeholder="Set playbook" value={null} disabled={busy} onChange={(id: string) => void change("Playbook set", () => ({ playbook_id: id }))} options={playbooks.map((p) => ({ value: p.id, label: p.name }))} />
        </span>
      )}
      <Button size="sm" disabled={busy} onClick={() => void change("Marked as reviewed", () => ({ reviewed: true }))}>
        Mark reviewed
      </Button>
      <Button size="sm" variant="danger" disabled={busy} onClick={() => setAsking(true)}>
        Delete
      </Button>
      <span className={s.bulkEnd}>
        {picked.length < shown && (
          <Button size="sm" variant="quiet" onClick={onAll}>
            Pick all {shown.toLocaleString("en-US")}
          </Button>
        )}
        <Button size="sm" variant="quiet" onClick={onClear}>
          Drop all
        </Button>
      </span>
      {update.error && !busy && (
        <p className={s.failed} role="alert">
          The change stopped part way. {errorText(update.error)}
        </p>
      )}
      <ConfirmDialog
        open={asking}
        onClose={() => {
          setAsking(false);
          remove.clear();
        }}
        danger
        busy={remove.busy}
        title={`Delete ${count(picked.length)}?`}
        confirmLabel={`Delete ${count(picked.length)}`}
        cancelLabel="Keep them"
        onConfirm={async () => {
          const n = picked.length;
          if ((await remove.run({ ids: picked.map((t) => t.id) })) === undefined) return;
          setAsking(false);
          onClear();
          toast(`${count(n)} deleted`, "done");
        }}
      >
        <p>Their notes, ratings and screenshots go with them, and every figure in the journal changes. This cannot be undone.</p>
        {remove.error && (
          <p className={s.failed} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </div>
  );
}

function Labels({ name, known, busy, onAdd }: { name: "Tags" | "Mistakes"; known: string[]; busy: boolean; onAdd: (add: string[]) => void }) {
  const [value, setValue] = useState<string[]>([]);
  return (
    <Popover label={`Add ${name.toLowerCase()}`} trigger={<Button size="sm">Add {name.toLowerCase()}</Button>}>
      {(close) => (
        <div className={s.labels}>
          <Field label={`${name} to add`} hint="Enter adds one. What a trade already has stays.">
            <TagInput value={value} onChange={setValue} suggestions={known} />
          </Field>
          <Button
            variant="primary"
            size="sm"
            busy={busy}
            disabled={value.length === 0}
            onClick={() => {
              onAdd(value);
              setValue([]);
              close();
            }}
          >
            Add to picked trades
          </Button>
        </div>
      )}
    </Popover>
  );
}
