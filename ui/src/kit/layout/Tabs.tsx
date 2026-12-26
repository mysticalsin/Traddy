import { type KeyboardEvent, type ReactNode, useId, useRef } from "react";
import { cx } from "@/lib/cx";
import s from "./Tabs.module.css";

export interface TabItem<K extends string> {
  key: K;
  label: string;
  count?: number;
}

/** Tabs with roving focus. Pass `children` for the active panel, or leave them out and render it yourself. */
export function Tabs<K extends string>({
  label,
  items,
  value,
  onChange,
  children,
}: {
  label: string;
  items: ReadonlyArray<TabItem<K>>;
  value: K;
  onChange: (key: K) => void;
  children?: ReactNode;
}) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const move = (e: KeyboardEvent) => {
    const at = items.findIndex((t) => t.key === value);
    const next = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: items.length - 1 }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    const i = (next + items.length) % items.length;
    const item = items[i];
    if (!item) return;
    onChange(item.key);
    list.current?.querySelectorAll<HTMLElement>('[role="tab"]')[i]?.focus();
  };
  return (
    <>
      <div ref={list} role="tablist" aria-label={label} className={cx(s.list, children !== undefined && s.lined)} onKeyDown={move}>
        {items.map((t) => (
          <button
            key={t.key}
            type="button"
            role="tab"
            id={`${id}-${t.key}`}
            aria-selected={t.key === value}
            aria-controls={children !== undefined && t.key === value ? `${id}-panel` : undefined}
            tabIndex={t.key === value ? 0 : -1}
            className={s.tab}
            onClick={() => onChange(t.key)}
          >
            {t.label}
            {t.count !== undefined && <span className={cx(s.count, "num")}>{t.count.toLocaleString("en-US")}</span>}
          </button>
        ))}
      </div>
      {children !== undefined && (
        <div role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-${value}`} tabIndex={0} className={s.panel}>
          {children}
        </div>
      )}
    </>
  );
}
