import { type CSSProperties, type RefObject, useLayoutEffect, useState } from "react";

export type Side = "bottom-start" | "bottom-end" | "top" | "bottom" | "right";
const GAP = 6;
const EDGE = 8;

/** Fixed position for a floating layer: beside its anchor, flipped and shifted so it stays on screen. */
export function usePlacement(open: boolean, anchor: RefObject<HTMLElement | null>, layer: RefObject<HTMLElement | null>, side: Side): CSSProperties {
  // Transparent, not hidden: a hidden layer could not take focus as it opens.
  const [style, setStyle] = useState<CSSProperties>({ opacity: 0, top: 0, left: 0 });
  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      if (!anchor.current || !layer.current) return;
      const a = anchor.current.getBoundingClientRect();
      const { offsetWidth: w, offsetHeight: h } = layer.current;
      const vw = document.documentElement.clientWidth;
      const vh = window.innerHeight;
      const below = a.bottom + GAP;
      const above = a.top - GAP - h;
      let top = side === "right" ? a.top + a.height / 2 - h / 2 : side === "top" ? (above >= EDGE ? above : below) : below + h <= vh - EDGE || above < EDGE ? below : above;
      let left =
        side === "right" ? (a.right + GAP + w <= vw - EDGE ? a.right + GAP : a.left - GAP - w) : side === "bottom-start" ? a.left : side === "bottom-end" ? a.right - w : a.left + a.width / 2 - w / 2;
      top = Math.max(EDGE, Math.min(top, vh - EDGE - h));
      left = Math.max(EDGE, Math.min(left, vw - EDGE - w));
      setStyle({ top: Math.round(top), left: Math.round(left) });
    };
    place();
    const ro = new ResizeObserver(place);
    if (layer.current) ro.observe(layer.current);
    window.addEventListener("scroll", place, true);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
    };
  }, [open, anchor, layer, side]);
  return style;
}
