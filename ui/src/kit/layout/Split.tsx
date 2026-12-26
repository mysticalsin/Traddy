import { type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, useRef, useState } from "react";
import { cx } from "@/lib/cx";
import { useStored } from "@/lib/storage";
import s from "./Split.module.css";

export interface SplitProps {
  /** Sizes are remembered under this id. */
  id: string;
  /** What the first pane holds, for the handle's name: "Resize trade list". */
  label: string;
  direction?: "horizontal" | "vertical";
  /** Share of the first pane in percent. */
  initial?: number;
  min?: number;
  max?: number;
  children: [ReactNode, ReactNode];
}

/** Two panes with a handle between them. Arrow keys move it 2%, with Shift 10%; double click resets. */
export function Split({ id, label, direction = "horizontal", initial = 50, min = 15, max = 85, children }: SplitProps) {
  const [stored, store] = useStored(`split:${id}`, initial);
  const [dragSize, setDragSize] = useState<number | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const clamp = (v: number) => Math.min(max, Math.max(min, v));
  const size = clamp(dragSize ?? stored);
  const horizontal = direction === "horizontal";

  const onPointerMove = (e: PointerEvent) => {
    if (dragSize === null || !root.current) return;
    const r = root.current.getBoundingClientRect();
    setDragSize(clamp(horizontal ? ((e.clientX - r.left) / r.width) * 100 : ((e.clientY - r.top) / r.height) * 100));
  };
  const endDrag = () => {
    if (dragSize === null) return;
    store(Math.round(dragSize * 10) / 10);
    setDragSize(null);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 10 : 2;
    const next = {
      [horizontal ? "ArrowLeft" : "ArrowUp"]: size - step,
      [horizontal ? "ArrowRight" : "ArrowDown"]: size + step,
      Home: min,
      End: max,
    }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    store(clamp(next));
  };

  return (
    <div ref={root} className={cx(s.split, s[direction])} style={{ "--size": `${size}%` } as CSSProperties}>
      <div className={cx(s.pane, s.first)}>{children[0]}</div>
      <div
        className={cx(s.handle, dragSize !== null && s.dragging)}
        role="separator"
        tabIndex={0}
        aria-label={`Resize ${label}`}
        aria-orientation={horizontal ? "vertical" : "horizontal"}
        aria-valuenow={Math.round(size)}
        aria-valuemin={min}
        aria-valuemax={max}
        onKeyDown={onKeyDown}
        onDoubleClick={() => store(initial)}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          setDragSize(size);
        }}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
      />
      <div className={cx(s.pane, s.second)}>{children[1]}</div>
    </div>
  );
}
