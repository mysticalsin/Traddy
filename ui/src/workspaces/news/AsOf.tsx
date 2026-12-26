import { ClockCounterClockwise } from "@phosphor-icons/react/ClockCounterClockwise";
import { useState } from "react";
import { Button, DateTimeInput, Field, Popover } from "@/kit";
import { shortWhen } from "./model";
import s from "./news.module.css";

function Form({ value, zone, onApply }: { value: number | null; zone: string; onApply: (at: number | null) => void }) {
  const [draft, setDraft] = useState(value);
  return (
    <form
      className={s.asOf}
      onSubmit={(e) => {
        e.preventDefault();
        if (draft !== null) onApply(draft);
      }}
    >
      <Field label="Show what was known at" hint="Results published later and revisions learned later disappear. The schedule stays, because it is public in advance.">
        <DateTimeInput value={draft} onChange={setDraft} zone={zone} />
      </Field>
      <div className={s.asOfActions}>
        {value !== null && <Button onClick={() => onApply(null)}>Back to now</Button>}
        <Button type="submit" variant="primary" disabled={draft === null}>
          Show that moment
        </Button>
      </div>
    </form>
  );
}

/** Moves the reader to an instant in the past, so nothing learned later is on screen. */
export function AsOf({ value, zone, onChange }: { value: number | null; zone: string; onChange: (at: number | null) => void }) {
  return (
    <div className={s.pushRight}>
      <Popover label="Known at" trigger={<Button icon={<ClockCounterClockwise weight="light" size={16} />}>{value === null ? "As of now" : `As of ${shortWhen(value, zone)}`}</Button>}>
        {(close) => (
          <Form
            value={value}
            zone={zone}
            onApply={(at) => {
              onChange(at);
              close();
            }}
          />
        )}
      </Popover>
    </div>
  );
}
