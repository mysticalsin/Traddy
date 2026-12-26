import { WarningCircle } from "@phosphor-icons/react/WarningCircle";
import { createContext, type ReactNode, useContext, useId } from "react";
import s from "./Field.module.css";

interface Wiring {
  id: string;
  describedBy?: string;
  invalid: boolean;
  labelId: string;
}
const FieldContext = createContext<Wiring | null>(null);

/** Attributes every control spreads so its label, hint and error are announced with it. */
export function useFieldProps(own: { id?: string; label?: string }) {
  const field = useContext(FieldContext);
  return {
    id: own.id ?? field?.id,
    "aria-label": own.label,
    "aria-describedby": field?.describedBy,
    "aria-invalid": field?.invalid || undefined,
  };
}

/** The same wiring for controls made of several elements. */
export function useGroupProps(own: { label?: string }) {
  const field = useContext(FieldContext);
  return {
    "aria-label": own.label,
    "aria-labelledby": own.label ? undefined : field?.labelId,
    "aria-describedby": field?.describedBy,
  };
}

export interface FieldProps {
  label: string;
  hint?: ReactNode;
  /** What is wrong and how to fix it. Replaces the hint. */
  error?: string | null;
  optional?: boolean;
  children: ReactNode;
}

/** Label, hint and error around one control. The control inside picks up the wiring by itself. */
export function Field({ label, hint, error, optional, children }: FieldProps) {
  const id = useId();
  const noteId = `${id}-note`;
  return (
    <div className={s.field}>
      <label className={s.label} htmlFor={id} id={`${id}-label`}>
        {label}
        {optional && <span className={s.optional}>Optional</span>}
      </label>
      <FieldContext value={{ id, labelId: `${id}-label`, describedBy: error || hint ? noteId : undefined, invalid: Boolean(error) }}>{children}</FieldContext>
      {error ? (
        <p className={s.error} id={noteId} role="alert">
          <WarningCircle weight="light" size={14} aria-hidden />
          {error}
        </p>
      ) : (
        hint && (
          <p className={s.hint} id={noteId}>
            {hint}
          </p>
        )
      )}
    </div>
  );
}
