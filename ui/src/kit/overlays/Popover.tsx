import { type HTMLAttributes, type KeyboardEvent, type ReactElement, type ReactNode, cloneElement, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { cx } from "@/lib/cx";
import { focusables, trapTab } from "./focus";
import s from "./Overlays.module.css";
import { type Side, usePlacement } from "./place";

type Trigger = ReactElement<HTMLAttributes<HTMLElement>>;

function Floating({
  trigger,
  side,
  role,
  label,
  className,
  width,
  children,
  onKeys,
}: {
  trigger: Trigger;
  side: Side;
  role: "dialog" | "menu";
  label: string;
  className?: string;
  width?: number;
  children: (close: () => void) => ReactNode;
  onKeys?: (e: KeyboardEvent, layer: HTMLElement) => void;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLSpanElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const id = useId();
  const style = usePlacement(open, anchor, layer, side);

  const close = () => {
    setOpen(false);
    if (anchor.current) focusables(anchor.current)[0]?.focus();
  };
  useEffect(() => {
    if (!open || !layer.current) return;
    (focusables(layer.current)[0] ?? layer.current.querySelector<HTMLElement>('[role="menuitem"]') ?? layer.current).focus({ preventScroll: true });
    const outside = (e: globalThis.PointerEvent) => {
      const t = e.target as Node;
      if (!layer.current?.contains(t) && !anchor.current?.contains(t)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, [open]);

  return (
    <>
      <span ref={anchor} style={{ display: "inline-flex" }}>
        {cloneElement(trigger, {
          "aria-haspopup": role,
          "aria-expanded": open,
          "aria-controls": open ? id : undefined,
          onClick: () => setOpen((o) => !o),
        })}
      </span>
      {open &&
        createPortal(
          <div
            ref={layer}
            id={id}
            role={role}
            aria-label={label}
            tabIndex={-1}
            className={cx(s.floating, className)}
            style={{ ...style, width }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                close();
              } else if (onKeys && layer.current) onKeys(e, layer.current);
              else trapTab(e, layer.current);
            }}
          >
            {children(close)}
          </div>,
          document.body,
        )}
    </>
  );
}

/** Content anchored to a button. Pass the button as `trigger`; children may be a function that receives `close`. */
export function Popover({
  trigger,
  label,
  side = "bottom-start",
  width = 280,
  children,
}: {
  trigger: Trigger;
  label: string;
  side?: Side;
  width?: number;
  children: ReactNode | ((close: () => void) => ReactNode);
}) {
  return (
    <Floating trigger={trigger} side={side} role="dialog" label={label} width={width} className={s.popover}>
      {(close) => (typeof children === "function" ? children(close) : children)}
    </Floating>
  );
}

export type MenuItem = { label: string; onSelect: () => void; icon?: ReactNode; hint?: string; danger?: boolean; disabled?: boolean } | "divider";

/** A list of actions behind a button. Arrow keys, Home, End and first letters move through it. */
export function Menu({ trigger, label, items, side = "bottom-end" }: { trigger: Trigger; label: string; items: readonly MenuItem[]; side?: Side }) {
  const onKeys = (e: KeyboardEvent, layer: HTMLElement) => {
    e.stopPropagation();
    if (e.key === "Tab") return e.preventDefault();
    const all = [...layer.querySelectorAll<HTMLElement>('[role="menuitem"]')];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 }[e.key];
    if (next !== undefined) {
      e.preventDefault();
      all[(next + all.length) % all.length]?.focus();
    } else if (/^\S$/.test(e.key)) {
      const ahead = [...all.slice(at + 1), ...all.slice(0, at + 1)];
      ahead.find((el) => el.textContent?.trim().toLowerCase().startsWith(e.key.toLowerCase()))?.focus();
    }
  };
  return (
    <Floating trigger={trigger} side={side} role="menu" label={label} className={s.menu} onKeys={onKeys}>
      {(close) =>
        items.map((item, i) =>
          item === "divider" ? (
            <div key={`d${i}`} className={s.sep} role="separator" />
          ) : (
            <button
              key={item.label}
              type="button"
              role="menuitem"
              tabIndex={-1}
              aria-disabled={item.disabled || undefined}
              className={cx(s.item, item.danger && s.itemDanger)}
              onClick={() => {
                if (item.disabled) return;
                close();
                item.onSelect();
              }}
            >
              {item.icon}
              {item.label}
              {item.hint && <span className={s.hint}>{item.hint}</span>}
            </button>
          ),
        )
      }
    </Floating>
  );
}
