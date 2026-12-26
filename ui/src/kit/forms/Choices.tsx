import { Check } from "@phosphor-icons/react/Check";
import { Minus } from "@phosphor-icons/react/Minus";
import { type CSSProperties, type ReactNode, useId } from "react";
import { cx } from "@/lib/cx";
import s from "./Choices.module.css";
import { useFieldProps, useGroupProps } from "./Field";
import type { Option } from "./Inputs";

/** Two to four short choices, all visible. Arrow keys move between them. */
export function Segmented<K extends string>({
  value,
  onChange,
  options,
  label,
  size = "md",
}: {
  value: K;
  onChange: (value: K) => void;
  options: ReadonlyArray<Option<K>>;
  /** Name for the group when it is not inside a Field. */
  label?: string;
  size?: "sm" | "md";
}) {
  const name = useId();
  return (
    <div className={cx(s.segmented, size === "sm" && s.sm)} role="radiogroup" {...useGroupProps({ label })}>
      {options.map((o) => (
        <label key={o.value} className={s.segment}>
          <input type="radio" className={s.native} name={name} checked={o.value === value} disabled={o.disabled} onChange={() => onChange(o.value)} />
          {o.label}
        </label>
      ))}
    </div>
  );
}

interface ToggleProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
}

/** A box to tick. `mixed` shows that only some of a set are ticked. */
export function Checkbox({ checked, onChange, label, hint, disabled, mixed }: ToggleProps & { mixed?: boolean }) {
  return (
    <label className={s.choice}>
      <input
        type="checkbox"
        className={s.native}
        checked={checked}
        disabled={disabled}
        ref={(el) => {
          if (el) el.indeterminate = Boolean(mixed);
        }}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className={s.box}>{mixed ? <Minus weight="bold" size={11} aria-hidden /> : <Check weight="bold" size={11} aria-hidden />}</span>
      <span>{label}</span>
      {hint && <span className={s.hint}>{hint}</span>}
    </label>
  );
}

/** On or off, applied at once. */
export function Switch({ checked, onChange, label, hint, disabled }: ToggleProps) {
  return (
    <label className={s.choice}>
      <input type="checkbox" role="switch" className={s.native} checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span className={s.track} />
      <span>{label}</span>
      {hint && <span className={s.hint}>{hint}</span>}
    </label>
  );
}

/** A value on a scale, with its reading beside it. */
export function Slider({
  value,
  onChange,
  min,
  max,
  step = 1,
  format = String,
  label,
  id,
  disabled,
}: {
  value: number;
  onChange: (value: number) => void;
  min: number;
  max: number;
  step?: number;
  format?: (value: number) => string;
  label?: string;
  id?: string;
  disabled?: boolean;
}) {
  const at = max > min ? (value - min) / (max - min) : 0;
  return (
    <div className={s.slider}>
      <div className={s.scale}>
        <span className={s.ticks} aria-hidden>
          {Array.from({ length: 11 }, (_, i) => (
            <i key={i} />
          ))}
        </span>
        <input
          type="range"
          className={s.range}
          style={{ "--at": at } as CSSProperties}
          min={min}
          max={max}
          step={step}
          value={value}
          disabled={disabled}
          aria-valuetext={format(value)}
          onChange={(e) => onChange(Number(e.target.value))}
          {...useFieldProps({ id, label })}
        />
      </div>
      <output className={cx(s.readout, "num")}>{format(value)}</output>
    </div>
  );
}
