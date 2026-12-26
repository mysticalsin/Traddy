import { type ReactNode, useState } from "react";
import { useAction } from "@/api";
import type { Instrument } from "@/api/types/Instrument";
import type { Zone } from "@/api/types/Zone";
import { Button, Checkbox, ErrorState, errorText, Field, NumberInput, Select, TextArea, TextInput, toast } from "@/kit";
import { clockMinutes, clockText, size } from "./contract";
import s from "./market.module.css";
import { ZONE, ZONES } from "./words";

/** Correct the contract numbers and sign that they were checked. The engine judges them; here only the typing is checked. */
export function ContractForm({ instrument: i, onDone }: { instrument: Instrument; onDone: () => void }) {
  const [n, setN] = useState<Record<"tick" | "decimals" | "step" | "min" | "max" | "value" | "commission" | "spread", number | null>>({
    tick: i.tick_size,
    decimals: i.price_decimals,
    step: i.qty_step,
    min: i.min_qty,
    max: i.max_qty,
    value: i.tick_value_micros / 1e6,
    commission: i.commission_micros / 1e6,
    spread: i.typical_spread_ticks,
  });
  const [zone, setZone] = useState<Zone>(i.hours.zone);
  const [times, setTimes] = useState({ open: clockText(i.hours.week_open_min), close: clockText(i.hours.week_close_min), from: clockText(i.hours.break_start_min), to: clockText(i.hours.break_end_min) });
  const [note, setNote] = useState(i.verified_at == null ? "" : (i.note ?? ""));
  const [checked, setChecked] = useState(false);
  const save = useAction("instruments.save");

  const wrong = (key: keyof typeof times) => {
    const optional = key === "from" || key === "to";
    if (optional && !times[key].trim()) return Boolean(times.from.trim()) !== Boolean(times.to.trim()) ? "A break needs a start and an end." : null;
    return clockMinutes(times[key]) === null ? "Write it as 17:00, up to 24:00." : null;
  };
  const complete = Object.values(n).every((v) => v !== null) && (["open", "close", "from", "to"] as const).every((k) => !wrong(k));

  const submit = () => {
    if (!complete) return;
    const v = n as Record<keyof typeof n, number>;
    const next: Instrument = {
      ...i,
      tick_size: v.tick,
      price_decimals: v.decimals,
      qty_step: v.step,
      min_qty: v.min,
      max_qty: v.max,
      tick_value_micros: Math.round(v.value * 1e6),
      commission_micros: Math.round(v.commission * 1e6),
      typical_spread_ticks: v.spread,
      hours: { zone, week_open_min: clockMinutes(times.open)!, week_close_min: clockMinutes(times.close)!, break_start_min: clockMinutes(times.from), break_end_min: clockMinutes(times.to) },
      // The built-in note says the numbers are unchecked. It stays until they are.
      note: note.trim() || (checked ? null : (i.note ?? null)),
    };
    void save.run({ instrument: next, confirmed: checked }).then((r) => {
      if (!r) return;
      toast(r.verified_at != null ? `${r.symbol} is confirmed` : `${r.symbol} was saved, not confirmed`, "done");
      onDone();
    });
  };
  const number = (key: keyof typeof n, label: string, hint: ReactNode, step: number, suffix?: string) => (
    <Field label={label} hint={hint} error={n[key] === null ? "Fill this in." : null}>
      <NumberInput value={n[key]} onChange={(v) => setN({ ...n, [key]: v })} step={step} min={0} suffix={suffix} />
    </Field>
  );
  const time = (key: keyof typeof times, label: string, optional?: boolean) => (
    <Field label={label} optional={optional} error={wrong(key)}>
      <TextInput value={times[key]} onChange={(v) => setTimes({ ...times, [key]: v })} placeholder="17:00" inputMode="numeric" maxLength={5} />
    </Field>
  );
  const per = n.step ? `For ${size(i, n.step)}.` : "For one size step.";
  return (
    <form
      className={s.contract}
      aria-label={`Contract numbers of ${i.symbol}`}
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <p className={s.lead}>Open the contract specification at your broker and compare every number. A wrong one makes every money figure wrong.</p>
      <div className={s.fields}>
        {number("tick", "Smallest price step", "How far the price moves at least.", 10 ** -i.price_decimals)}
        {number("decimals", "Decimals of the price", "How many your broker shows.", 1)}
        {number("value", "What one step is worth", per, 0.01, i.quote_ccy)}
        {number("commission", "Commission per side", `${per} Enter 0 if it is in the spread.`, 0.01)}
        {number("step", "Size step", "Orders are rounded to it.", i.qty_step, i.qty_label)}
        {number("min", "Smallest size", "The least you can trade.", i.qty_step, i.qty_label)}
        {number("max", "Largest size", "The most in one order.", 1, i.qty_label)}
        {number("spread", "Usual spread", "Counted in price steps.", 1, "steps")}
      </div>
      <h3 className={s.small}>Trading hours</h3>
      <div className={s.fields}>
        <Field label="Clock">
          <Select value={zone} onChange={setZone} options={ZONES.map((z) => ({ value: z, label: ZONE[z] }))} />
        </Field>
        {time("open", "Opens on Sunday at")}
        {time("close", "Closes on Friday at")}
        {time("from", "Daily break from", true)}
        {time("to", "Daily break until", true)}
      </div>
      <Field label="Note" optional hint="For example the name of the broker and the account type.">
        <TextArea value={note} onChange={setNote} rows={2} maxLength={2000} />
      </Field>
      <Checkbox checked={checked} onChange={setChecked} label="I compared these numbers with my own broker" hint="Without this the instrument stays marked as not confirmed." />
      {save.error && <ErrorState title="Not saved" detail={errorText(save.error)} />}
      <div className={s.flowActions}>
        <Button type="submit" variant="primary" busy={save.busy} disabled={!complete}>
          {checked ? "Confirm these numbers" : "Save without confirming"}
        </Button>
        <Button variant="quiet" onClick={onDone}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
