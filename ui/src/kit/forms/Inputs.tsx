import { CaretDown } from "@phosphor-icons/react/CaretDown";
import { CaretUp } from "@phosphor-icons/react/CaretUp";
import { MagnifyingGlass } from "@phosphor-icons/react/MagnifyingGlass";
import { X } from "@phosphor-icons/react/X";
import { type InputHTMLAttributes, type KeyboardEvent, type ReactNode, type Ref, type TextareaHTMLAttributes, useState } from "react";
import { cx } from "@/lib/cx";
import { formatDateTime, msToZonedInput, zoneName, zonedToMs } from "@/lib/format";
import { IconButton } from "./Button";
import { useFieldProps } from "./Field";
import s from "./Inputs.module.css";

interface Shared {
  id?: string;
  /** Name for the control when it is not inside a Field. */
  label?: string;
  disabled?: boolean;
}

/** One line of text. */
export function TextInput({
  value,
  onChange,
  label,
  id,
  icon,
  suffix,
  ref,
  ...rest
}: Shared &
  Omit<InputHTMLAttributes<HTMLInputElement>, "onChange" | "value" | "className"> & {
    value: string;
    onChange: (value: string) => void;
    icon?: ReactNode;
    suffix?: ReactNode;
    ref?: Ref<HTMLInputElement>;
  }) {
  return (
    <div className={s.box}>
      {icon && <span className={s.lead}>{icon}</span>}
      <input ref={ref} type="text" className={s.input} value={value} onChange={(e) => onChange(e.target.value)} {...rest} {...useFieldProps({ id, label })} />
      {suffix && <span className={s.suffix}>{suffix}</span>}
    </div>
  );
}

/** Finds things in a list. Escape clears it. */
export function SearchInput({
  value,
  onChange,
  label,
  placeholder,
  id,
  ref,
}: {
  value: string;
  onChange: (value: string) => void;
  label: string;
  placeholder?: string;
  id?: string;
  ref?: Ref<HTMLInputElement>;
}) {
  const wiring = useFieldProps({ id, label });
  return (
    <div className={s.box} role="search">
      <span className={s.lead}>
        <MagnifyingGlass weight="light" size={16} aria-hidden />
      </span>
      <input
        ref={ref}
        type="text"
        inputMode="search"
        className={s.input}
        value={value}
        placeholder={placeholder}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !value) return;
          e.stopPropagation();
          onChange("");
        }}
        {...wiring}
      />
      {value && <IconButton size="sm" label="Clear search" icon={<X weight="light" size={14} />} onClick={() => onChange("")} />}
    </div>
  );
}

/** Decimals written in a step: 0.25 has two. Keeps 0.1 + 0.2 from showing as 0.30000000000000004. */
function decimalsOf(step: number): number {
  const text = String(step);
  const exp = /e-(\d+)$/.exec(text);
  return exp ? Number(exp[1]) : (text.split(".")[1]?.length ?? 0);
}

/** A number, or null when empty. Arrow keys step it, with Shift ten steps; it is clamped when you leave it. */
export function NumberInput({
  value,
  onChange,
  step = 1,
  min = Number.NEGATIVE_INFINITY,
  max = Number.POSITIVE_INFINITY,
  suffix,
  label,
  id,
  placeholder,
  disabled,
}: Shared & {
  value: number | null;
  onChange: (value: number | null) => void;
  step?: number;
  min?: number;
  max?: number;
  suffix?: ReactNode;
  placeholder?: string;
}) {
  // While typing, the raw text is kept, so "1." and "-" are not wiped mid-way.
  const [draft, setDraft] = useState<string | null>(null);
  const clamp = (v: number) => Math.min(max, Math.max(min, v));
  const parse = (text: string) => {
    const v = Number(text.replace(/[,\s]/g, "").replace("\u2212", "-"));
    return text.trim() === "" || !Number.isFinite(v) ? null : v;
  };
  const shift = (steps: number) => {
    const base = value ?? (Number.isFinite(min) ? min : 0);
    const next = value === null ? base : base + steps * step;
    setDraft(null);
    onChange(clamp(Number(next.toFixed(Math.max(decimalsOf(step), decimalsOf(base))))));
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const by = { ArrowUp: 1, ArrowDown: -1, PageUp: 10, PageDown: -10 }[e.key];
    if (by === undefined) return;
    e.preventDefault();
    shift(e.shiftKey && Math.abs(by) === 1 ? by * 10 : by);
  };
  const wiring = useFieldProps({ id, label });
  return (
    <div className={s.box}>
      <input
        type="text"
        inputMode="decimal"
        role="spinbutton"
        autoComplete="off"
        className={cx(s.input, "num")}
        value={draft ?? (value === null ? "" : String(value))}
        placeholder={placeholder}
        disabled={disabled}
        aria-valuenow={value ?? undefined}
        aria-valuemin={Number.isFinite(min) ? min : undefined}
        aria-valuemax={Number.isFinite(max) ? max : undefined}
        onChange={(e) => {
          setDraft(e.target.value);
          const v = parse(e.target.value);
          // Out-of-range text is held back until blur clamps it, so a caller never sees an illegal value.
          if (v === null ? e.target.value.trim() === "" : v === clamp(v)) onChange(v);
        }}
        onBlur={() => {
          if (draft === null) return;
          const v = parse(draft);
          setDraft(null);
          if (v !== null) onChange(clamp(v));
        }}
        onKeyDown={onKeyDown}
        {...wiring}
      />
      {suffix && <span className={s.suffix}>{suffix}</span>}
      <span className={s.steps} aria-hidden>
        <button type="button" tabIndex={-1} className={s.step} disabled={disabled} onClick={() => shift(1)}>
          <CaretUp weight="bold" size={8} />
        </button>
        <button type="button" tabIndex={-1} className={s.step} disabled={disabled} onClick={() => shift(-1)}>
          <CaretDown weight="bold" size={8} />
        </button>
      </span>
    </div>
  );
}

export interface Option<K extends string> {
  value: K;
  label: string;
  disabled?: boolean;
}

/** One choice from a list. Use Segmented for two to four short choices. */
export function Select<K extends string>({
  value,
  onChange,
  options,
  placeholder,
  label,
  id,
  disabled,
}: Shared & {
  value: K | null;
  onChange: (value: K) => void;
  options: ReadonlyArray<Option<K>>;
  placeholder?: string;
}) {
  return (
    <div className={cx(s.box, s.selectBox)}>
      <select
        className={cx(s.input, s.select)}
        value={value ?? ""}
        disabled={disabled}
        onChange={(e) => {
          const hit = options.find((o) => o.value === e.target.value);
          if (hit) onChange(hit.value);
        }}
        {...useFieldProps({ id, label })}
      >
        {value === null && (
          <option value="" disabled hidden>
            {placeholder ?? "Choose"}
          </option>
        )}
        {options.map((o) => (
          <option key={o.value} value={o.value} disabled={o.disabled}>
            {o.label}
          </option>
        ))}
      </select>
      <CaretDown className={s.caret} weight="light" size={14} aria-hidden />
    </div>
  );
}

/** Several lines of text. `code` switches to the code face. */
export function TextArea({
  value,
  onChange,
  label,
  id,
  code,
  rows = 4,
  ...rest
}: Shared &
  Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "onChange" | "value" | "className"> & { value: string; onChange: (value: string) => void; code?: boolean }) {
  return (
    <textarea
      className={cx(s.area, code && s.code)}
      rows={rows}
      spellCheck={!code}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      {...rest}
      {...useFieldProps({ id, label })}
    />
  );
}

/** An instant in milliseconds, typed as wall time in `zone`. Shows the UTC time below when the zone is not UTC. */
export function DateTimeInput({
  value,
  onChange,
  zone = "UTC",
  label,
  id,
  disabled,
  min,
  max,
}: Shared & { value: number | null; onChange: (ms: number | null) => void; zone?: string; min?: number; max?: number }) {
  return (
    <div>
      <div className={s.box}>
        <input
          type="datetime-local"
          className={cx(s.input, "num")}
          disabled={disabled}
          value={value === null ? "" : msToZonedInput(value, zone)}
          min={min === undefined ? undefined : msToZonedInput(min, zone)}
          max={max === undefined ? undefined : msToZonedInput(max, zone)}
          onChange={(e) => onChange(zonedToMs(e.target.value, zone))}
          {...useFieldProps({ id, label })}
        />
        <span className={s.suffix}>{zoneName(zone, value ?? undefined)}</span>
      </div>
      {zone !== "UTC" && value !== null && <p className={cx(s.zoneNote, "num")}>{formatDateTime(value)}</p>}
    </div>
  );
}

/** Short labels. Enter or comma adds one, Backspace in an empty box removes the last. */
export function TagInput({
  value,
  onChange,
  label,
  id,
  placeholder,
  suggestions,
  disabled,
}: Shared & { value: readonly string[]; onChange: (tags: string[]) => void; placeholder?: string; suggestions?: readonly string[] }) {
  const [draft, setDraft] = useState("");
  const wiring = useFieldProps({ id, label });
  const listId = suggestions && wiring.id ? `${wiring.id}-list` : undefined;
  const add = () => {
    const tag = draft.trim().replace(/,$/, "").trim();
    if (tag && !value.includes(tag)) onChange([...value, tag]);
    setDraft("");
  };
  return (
    <div className={cx(s.box, s.tags)}>
      {value.map((t) => (
        <span key={t} className={s.chip}>
          {t}
          <button type="button" aria-label={`Remove ${t}`} disabled={disabled} onClick={() => onChange(value.filter((x) => x !== t))}>
            <X weight="light" size={12} aria-hidden />
          </button>
        </span>
      ))}
      <input
        type="text"
        className={s.input}
        value={draft}
        disabled={disabled}
        placeholder={value.length === 0 ? placeholder : undefined}
        list={listId}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={add}
        onKeyDown={(e) => {
          if ((e.key === "Enter" || e.key === ",") && draft.trim()) {
            e.preventDefault();
            add();
          } else if (e.key === "Backspace" && draft === "" && value.length > 0) onChange(value.slice(0, -1));
        }}
        {...wiring}
      />
      {listId && (
        <datalist id={listId}>
          {suggestions?.filter((x) => !value.includes(x)).map((x) => <option key={x} value={x} />)}
        </datalist>
      )}
    </div>
  );
}
