import { useState } from "react";
import { useAction, useQuery } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import { TF_LONG } from "@/desk/words";
import { Button, ConfirmDialog, CopyButton, Dialog, ErrorState, errorText, Field, KeyValue, Panel, panelState, ProvenanceTag, TextArea, TextInput, toast } from "@/kit";
import { formatDateTime } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { DatasetChart } from "./DatasetChart";
import s from "./market.module.css";
import { Picture } from "./Picture";
import { Quality } from "./Quality";
import { Verdict } from "./Verdict";
import { count, period, ZONE } from "./words";

function EditDialog({ meta, onClose }: { meta: DatasetMeta; onClose: () => void }) {
  const [name, setName] = useState(meta.name);
  const [note, setNote] = useState(meta.license_note);
  const save = useAction("data.edit");
  const submit = () =>
    void save.run({ id: meta.id, name, license_note: note }).then((r) => {
      if (!r) return;
      toast("Saved", "done");
      onClose();
    });
  return (
    <Dialog
      open
      onClose={onClose}
      title="Name and licence"
      footer={
        <>
          <Button variant="quiet" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" busy={save.busy} disabled={!name.trim()} onClick={submit}>
            Save
          </Button>
        </>
      }
    >
      <form
        className={s.form}
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) submit();
        }}
      >
        <Field label="Name" error={name.trim() ? null : "Give it a name."}>
          <TextInput value={name} onChange={setName} maxLength={120} autoFocus />
        </Field>
        <Field label="Licence note" optional hint="Where the prices come from and what you may do with them.">
          <TextArea value={note} onChange={setNote} rows={4} maxLength={1000} />
        </Field>
        {save.error && <ErrorState title="Not saved" detail={errorText(save.error)} />}
      </form>
    </Dialog>
  );
}

const hash = (h: string) => (
  <span className={s.hash}>
    <span title={h}>{h.slice(0, 12)}</span>
    <CopyButton text={h} label="Copy the whole hash" />
  </span>
);

/** One dataset opened: its chart, the market at its end, its quality and where it came from. */
export function Detail({ meta, instrument, zone, onBack, onDeleted }: { meta: DatasetMeta; instrument: Instrument; zone: string; onBack?: () => void; onDeleted: () => void }) {
  const quality = useQuery("data.quality", { id: meta.id });
  const [open, setOpen] = useState<"edit" | "delete" | null>(null);
  const remove = useAction("data.delete");
  return (
    <div className={s.detail}>
      <header className={s.head}>
        {onBack && (
          <Button size="sm" variant="quiet" onClick={onBack}>
            All stored markets
          </Button>
        )}
        <div className={s.headName}>
          <h2>{meta.name}</h2>
          <ProvenanceTag kind={meta.provenance} />
          <Verdict verdict={meta.verdict} />
        </div>
        <p className="num">
          {instrument.name}, {count(meta.bars, "bar")} of {TF_LONG[meta.base_tf]}, {period(meta, zone)}
        </p>
        <div className={s.headActions}>
          <Button onClick={() => openWith("replay", { tab: "sessions", action: "new", datasetId: meta.id })}>Replay this market</Button>
          <Button variant="quiet" onClick={() => setOpen("edit")}>
            Edit
          </Button>
          <Button
            variant="quiet"
            onClick={() => {
              remove.clear();
              setOpen("delete");
            }}
          >
            Delete
          </Button>
        </div>
      </header>
      <DatasetChart key={meta.id} meta={meta} instrument={instrument} zone={zone} />
      <Picture meta={meta} instrument={instrument} zone={zone} />
      <div className={s.two}>
        <Panel title="Quality" tag={<Verdict verdict={meta.verdict} />} state={panelState(quality, { failed: "The quality report could not be read", lines: 5 })}>
          {quality.data && <Quality report={quality.data} meta={meta} zone={zone} />}
        </Panel>
        <Panel title="Where it came from">
          <KeyValue
            items={[
              { label: "Source", value: meta.source },
              ...(meta.seed != null ? [{ label: "Seed", value: String(meta.seed) }] : []),
              { label: "Clock of the file", value: ZONE[meta.zone] },
              { label: "Added", value: formatDateTime(meta.created_at, zone) },
              { label: "Licence", value: meta.license_note || <span className={s.dim}>No note yet</span> },
              { label: "Hash of the bars", value: hash(meta.content_hash) },
              ...(meta.source_sha256 ? [{ label: "Hash of the file", value: hash(meta.source_sha256) }] : []),
            ]}
          />
          {meta.labelled && <p className={s.note}>Generated with known waves inside, so the engine's reading can be scored against them.</p>}
        </Panel>
      </div>
      {open === "edit" && <EditDialog meta={meta} onClose={() => setOpen(null)} />}
      <ConfirmDialog
        open={open === "delete"}
        onClose={() => setOpen(null)}
        title={`Delete "${meta.name}"?`}
        confirmLabel="Delete the data"
        danger
        busy={remove.busy}
        onConfirm={() =>
          void remove.run({ id: meta.id }).then((r) => {
            if (!r) return;
            toast(`"${meta.name}" was deleted`, "done");
            setOpen(null);
            onDeleted();
          })
        }
      >
        <p>
          {count(meta.bars, "bar")} are removed for good. {meta.seed != null ? `The same market can be generated again from seed ${meta.seed}.` : "To get them back you need the original file."}
        </p>
        {remove.error && <ErrorState title="It was not deleted" detail={errorText(remove.error)} />}
      </ConfirmDialog>
    </div>
  );
}
