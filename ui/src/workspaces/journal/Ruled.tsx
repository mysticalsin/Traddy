import { useId } from "react";
import s from "./Ruled.module.css";

/** Writing space on ruled lines that grows with the text. */
export function Ruled({ label, value, onChange, onBlur, placeholder, rows = 4 }: { label: string; value: string; onChange: (v: string) => void; onBlur: () => void; placeholder: string; rows?: number }) {
  const id = useId();
  return (
    <div className={s.sheet} data-text={`${value}\n`}>
      <label className="visually-hidden" htmlFor={id}>
        {label}
      </label>
      <textarea id={id} rows={rows} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} onBlur={onBlur} />
    </div>
  );
}
