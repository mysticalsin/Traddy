import { CheckCircle } from "@phosphor-icons/react/CheckCircle";
import { Info } from "@phosphor-icons/react/Info";
import { Warning } from "@phosphor-icons/react/Warning";
import { WarningOctagon } from "@phosphor-icons/react/WarningOctagon";
import { X } from "@phosphor-icons/react/X";
import { useEffect, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { cx } from "@/lib/cx";
import { Button, IconButton } from "../forms/Button";
import s from "./Overlays.module.css";

export type ToastKind = "info" | "done" | "warn" | "error";
interface ToastAction {
  label: string;
  run: () => void;
}
interface Item {
  id: number;
  message: string;
  kind: ToastKind;
  action?: ToastAction;
}

let items: readonly Item[] = [];
let nextId = 1;
const listeners = new Set<() => void>();
const publish = (next: readonly Item[]) => {
  items = next;
  for (const l of listeners) l();
};
const dismiss = (id: number) => publish(items.filter((t) => t.id !== id));

/** Reports something that just happened. Errors and warnings stay until dismissed; the rest leave after 5 seconds. */
export function toast(message: string, kind: ToastKind = "info", action?: ToastAction): void {
  // The same message again replaces the old one, so a failing poll cannot fill the screen.
  publish([...items.filter((t) => t.message !== message), { id: nextId++, message, kind, action }].slice(-4));
}

const ICON = { info: Info, done: CheckCircle, warn: Warning, error: WarningOctagon };
const WORD = { info: "", done: "", warn: "Warning: ", error: "Error: " };

function Toast({ item }: { item: Item }) {
  const [held, setHeld] = useState(false);
  const stays = item.kind === "error" || item.kind === "warn";
  useEffect(() => {
    if (stays || held) return;
    const t = window.setTimeout(() => dismiss(item.id), item.action ? 10_000 : 5000);
    return () => window.clearTimeout(t);
  }, [stays, held, item]);
  const Icon = ICON[item.kind];
  return (
    <div className={cx(s.toast, s[item.kind])} onPointerEnter={() => setHeld(true)} onPointerLeave={() => setHeld(false)} onFocus={() => setHeld(true)} onBlur={() => setHeld(false)}>
      <Icon weight="light" size={18} aria-hidden />
      <span className={s.toastText}>
        <span className="visually-hidden">{WORD[item.kind]}</span>
        {item.message}
      </span>
      {item.action && (
        <Button
          size="sm"
          onClick={() => {
            dismiss(item.id);
            item.action?.run();
          }}
        >
          {item.action.label}
        </Button>
      )}
      <IconButton size="sm" label="Dismiss" icon={<X weight="light" size={14} />} onClick={() => dismiss(item.id)} />
    </div>
  );
}

/** Where toasts appear. The shell renders one; workspaces only call toast(). */
export function Toaster() {
  const list = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => items,
  );
  return createPortal(
    <div className={s.toasts} role="log" aria-live="polite" aria-relevant="additions" aria-label="Notifications">
      {list.map((t) => (
        <Toast key={t.id} item={t} />
      ))}
    </div>,
    document.body,
  );
}
