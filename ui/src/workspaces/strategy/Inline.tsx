/** Values that are edited where they stand in a sentence. */
import { type KeyboardEvent, type ReactNode, useState } from "react";
import { Checkbox, Popover } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./Inline.module.css";
import { phraseOf, type Values } from "./sentence";
import { type Choice, type FieldDef, plain } from "./vocabulary";

/** A number in running text. Arrow keys step it, with Shift ten steps. An empty or unreadable entry changes nothing. */
export function InlineNumber({
  value,
  onChange,
  name,
  step = 1,
  whole,
  scale = 1,
}: {
  value: number;
  onChange: (v: number) => void;
  name: string;
  step?: number;
  whole?: boolean;
  /** 100 shows a fraction as a percentage. */
  scale?: number;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const shown = plain(value * scale);
  const text = draft ?? shown;
  const put = (v: number) => onChange(scale === 1 ? v : Number((v / scale).toFixed(6)));
  const read = (raw: string): number | null => {
    const t = raw.replace(",", ".").trim();
    // The engine stores lengths as whole numbers of zero or more, and says itself which values make no sense.
    if (!(whole ? /^\d{1,9}$/ : /^\d*\.?\d+$|^\d+\.$/).test(t)) return null;
    return Number(t);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    const by = { ArrowUp: 1, ArrowDown: -1, PageUp: 10, PageDown: -10 }[e.key];
    if (e.altKey) return;
    if (e.key === "Enter") return e.currentTarget.blur();
    if (e.key === "Escape" && draft !== null) {
      setDraft(null);
      return;
    }
    if (by === undefined) return;
    e.preventDefault();
    setDraft(null);
    const next = value * scale + (e.shiftKey && Math.abs(by) === 1 ? by * 10 : by) * step;
    put(Math.max(0, Number(next.toFixed(6))));
  };
  return (
    <input
      type="text"
      inputMode={whole ? "numeric" : "decimal"}
      role="spinbutton"
      autoComplete="off"
      aria-label={name}
      aria-valuenow={Number(shown)}
      aria-invalid={draft !== null && read(draft) === null ? true : undefined}
      className={cx(s.number, "num")}
      style={{ width: `${Math.max(1, text.length)}ch` }}
      value={text}
      onFocus={(e) => e.target.select()}
      onChange={(e) => {
        setDraft(e.target.value);
        const v = read(e.target.value);
        if (v !== null) put(v);
      }}
      onBlur={() => setDraft(null)}
      onKeyDown={onKeyDown}
    />
  );
}

/** One of several, in running text. The words shown are the sentence's; the list is the browser's own. */
export function InlineChoice<K extends string>({ value, onChange, options, name, shown }: { value: K; onChange: (v: K) => void; options: readonly Choice<K>[]; name: string; shown?: ReactNode }) {
  const words = shown ?? options.find((o) => o.value === value)?.label ?? value;
  const short = typeof words === "string" && words.length < 24;
  return (
    <span className={cx(s.choice, short && s.short)}>
      {words}
      <select aria-label={name} value={value} onChange={(e) => onChange(e.target.value as K)}>
        {!options.some((o) => o.value === value) && (
          <option value={value} disabled>
            {value}
          </option>
        )}
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </span>
  );
}

/** Several of a list, in running text. A span, because a button cannot wrap with the words around it. */
export function InlineSeveral({ value, onChange, options, name, shown }: { value: readonly string[]; onChange: (v: string[]) => void; options: readonly Choice[]; name: string; shown: string }) {
  return (
    <span className={s.several}>
      <Popover
        label={name}
        width={290}
        trigger={
          <span
            role="button"
            tabIndex={0}
            className={s.words}
            aria-label={`${name}: ${shown}`}
            onKeyDown={(e) => {
              if (e.key !== "Enter" && e.key !== " ") return;
              e.preventDefault();
              e.currentTarget.click();
            }}
          >
            {shown}
          </span>
        }
      >
        <div className={s.options}>
          <p className={s.optionsTitle}>{name}</p>
          {options.map((o) => (
            <Checkbox
              key={o.value}
              label={o.label}
              checked={value.includes(o.value)}
              // The engine's own order is kept, so the same set always reads the same.
              onChange={(on) => onChange(options.filter((x) => (x.value === o.value ? on : value.includes(x.value))).map((x) => x.value))}
            />
          ))}
        </div>
      </Popover>
    </span>
  );
}

/** Any field of a condition, by its description. */
export function InlineField({ field, values, phrase, onChange, of }: { field: FieldDef; values: Values; phrase?: string; onChange: (v: unknown) => void; of: string }) {
  const v = values[field.key];
  const name = `${field.name}, ${of}`;
  if (field.kind === "choice") return <InlineChoice name={name} value={String(v)} options={field.choices ?? []} shown={phrase ?? phraseOf(field, v)} onChange={onChange} />;
  if (field.kind === "several") return <InlineSeveral name={name} value={v as string[]} options={field.choices ?? []} shown={phrase ?? phraseOf(field, v)} onChange={onChange} />;
  return <InlineNumber name={name} value={Number(v)} step={field.step} whole={field.kind === "whole"} scale={field.kind === "percent" ? 100 : 1} onChange={onChange} />;
}
