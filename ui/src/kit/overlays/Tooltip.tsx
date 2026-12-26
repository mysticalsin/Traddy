import { type FocusEvent, type HTMLAttributes, type PointerEvent, type ReactElement, cloneElement, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { comboCaps } from "@/lib/hotkeys";
import s from "./Overlays.module.css";
import { type Side, usePlacement } from "./place";

/** A short note on hover and keyboard focus. Never the only place a fact appears: touch cannot reach it. */
export function Tooltip({
  text,
  shortcut,
  side = "top",
  disabled,
  children,
}: {
  text: string;
  /** Key combo such as "mod+k". */
  shortcut?: string;
  side?: Side;
  disabled?: boolean;
  children: ReactElement<HTMLAttributes<HTMLElement>>;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const timer = useRef(0);
  const anchor = useRef<HTMLElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const style = usePlacement(open, anchor, layer, side);

  const show = (el: HTMLElement, delay: number) => {
    anchor.current = el;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setOpen(true), delay);
  };
  const hide = () => {
    window.clearTimeout(timer.current);
    setOpen(false);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && hide();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  if (disabled) return children;
  const own = children.props;
  return (
    <>
      {cloneElement(children, {
        "aria-describedby": open && own["aria-label"] !== text ? id : own["aria-describedby"],
        onPointerEnter: (e: PointerEvent<HTMLElement>) => {
          own.onPointerEnter?.(e);
          if (e.pointerType === "mouse") show(e.currentTarget, 400);
        },
        onPointerLeave: (e: PointerEvent<HTMLElement>) => {
          own.onPointerLeave?.(e);
          hide();
        },
        onPointerDown: (e: PointerEvent<HTMLElement>) => {
          own.onPointerDown?.(e);
          hide();
        },
        onFocus: (e: FocusEvent<HTMLElement>) => {
          own.onFocus?.(e);
          if (e.currentTarget.matches(":focus-visible")) show(e.currentTarget, 0);
        },
        onBlur: (e: FocusEvent<HTMLElement>) => {
          own.onBlur?.(e);
          hide();
        },
      })}
      {open &&
        createPortal(
          <div ref={layer} role="tooltip" id={id} className={s.tip} style={style}>
            {text}
            {shortcut && <span className={s.tipKey}>{comboCaps(shortcut).join(" ")}</span>}
          </div>,
          document.body,
        )}
    </>
  );
}
