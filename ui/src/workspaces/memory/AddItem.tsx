import { useRef, useState } from "react";
import { type Bank, type Instrument, useAction } from "@/api";
import { Button, DateTimeInput, Dialog, errorText, Field, Select, Stack, TagInput, TextArea, toast } from "@/kit";
import { BANKS, bankName, FILLED_FOR_YOU } from "./labels";
import s from "./memory.module.css";

const NONE = "none";
/** Trades are remembered by the engine; rules and course passages come from the library. */
const WRITABLE = BANKS.filter((b) => !FILLED_FOR_YOU.includes(b.id));

export function AddItem({ open, onClose, bank, zone, instruments, onAdded }: { open: boolean; onClose: () => void; bank: Bank | null; zone: string; instruments: readonly Instrument[]; onAdded: (id: string) => void }) {
  const first = WRITABLE.some((b) => b.id === bank) ? bank! : "hypotheses";
  const retain = useAction("memory.retain");
  const [into, setInto] = useState<Bank>(first);
  const [text, setText] = useState("");
  const [known, setKnown] = useState<number | null>(null);
  const [instrument, setInstrument] = useState(NONE);
  const [tags, setTags] = useState<string[]>([]);
  const [short, setShort] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const save = async () => {
    if (!text.trim()) {
      setShort(true);
      box.current?.querySelector("textarea")?.focus();
      return;
    }
    const item = await retain.run({ bank: into, text: text.trim(), known_at: known, instrument_id: instrument === NONE ? null : instrument, tags });
    if (!item) return;
    toast(`Added to ${bankName(item.bank)}`, "done");
    onAdded(item.id);
    onClose();
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Add to memory"
      width={520}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" busy={retain.busy} onClick={() => void save()}>
            Add item
          </Button>
        </>
      }
    >
      <Stack gap={3}>
        <Field label="What did you see?" error={short && !text.trim() ? "Write at least a few words." : null} hint="Leave the result out of the text. Words cannot be hidden when you recall an earlier moment.">
          <div ref={box}>
            <TextArea rows={4} value={text} onChange={setText} data-autofocus />
          </div>
        </Field>
        <Field label="Bank" hint={BANKS.find((b) => b.id === into)?.holds}>
          <Select value={into} onChange={setInto} options={WRITABLE.map((b) => ({ value: b.id, label: b.name }))} />
        </Field>
        <Field label="Known since" optional hint="Empty means now. Recall for an earlier moment will not return it.">
          <DateTimeInput value={known} onChange={setKnown} zone={zone} />
        </Field>
        <Field label="Market">
          <Select value={instrument} onChange={setInstrument} options={[{ value: NONE, label: "No market" }, ...instruments.map((i) => ({ value: i.id, label: i.symbol }))]} />
        </Field>
        <Field label="Tags" optional>
          <TagInput value={tags} onChange={setTags} placeholder="Enter adds one" />
        </Field>
        {retain.error && (
          <p className={s.problem} role="alert">
            <strong>Not added.</strong> {errorText(retain.error)}
          </p>
        )}
      </Stack>
    </Dialog>
  );
}
