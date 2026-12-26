import { type ComponentType, memo, useRef } from "react";
import type { Desk } from "./types";

/** While the clock runs, text changes this often. Faster cannot be read and would take time from the charts. */
const CALM_MS = 120;

function useCalm(desk: Desk): Desk {
  const held = useRef({ desk, at: 0 });
  const now = performance.now();
  const old = held.current.desk;
  // Anything but the running clock is shown at once, and so is the state in which it stops.
  const running = desk.playing && old.playing && old.id === desk.id && old.busy === desk.busy && old.actionError === desk.actionError && old.picked === desk.picked && old.view !== undefined;
  if (!running || now - held.current.at >= CALM_MS) held.current = { desk, at: now };
  return held.current.desk;
}

/** Wraps a panel of figures and words so that a fast replay redraws it a few times a second instead of on every bar. */
export function calm<P extends { desk: Desk }>(Panel: ComponentType<P>): ComponentType<P> {
  const Still = memo(Panel) as unknown as ComponentType<P>;
  return function Calm(props: P) {
    return <Still {...props} desk={useCalm(props.desk)} />;
  };
}
