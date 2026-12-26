import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { useAction, useQuery } from "@/api";
import { Button } from "@/kit";
import { useCommands } from "@/shell/commands";
import { go, usePlace } from "@/shell/router";
import { placeCard, ringAround } from "./place";
import { STEPS } from "./steps";
import s from "./tour.module.css";

/** Which step is showing. -1 means the tour is closed. `asked` is true when the trader started it. */
interface State {
  step: number;
  asked: boolean;
}
let state: State = { step: -1, asked: false };
const listeners = new Set<() => void>();
const set = (next: State) => {
  state = next;
  for (const l of listeners) l();
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

/** Opens the tour at its first step, whether or not it was finished before. Needs <Tour /> in the shell. */
export function startTour(): void {
  set({ step: 0, asked: true });
}

/** The first element on screen that one of the selectors names. */
function findTarget(selectors: readonly string[]): HTMLElement | null {
  for (const q of selectors)
    for (const el of document.querySelectorAll<HTMLElement>(q)) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) return el;
    }
  return null;
}

/** Follows an element that may appear late, move or go away. */
function useTargetRect(selectors: readonly string[]): DOMRect | null {
  const [rect, setRect] = useState<DOMRect | null>(null);
  useEffect(() => {
    let shown = false;
    const read = () => {
      const el = findTarget(selectors);
      if (el && !shown) {
        shown = true;
        el.scrollIntoView({ block: "nearest" });
      }
      const next = el?.getBoundingClientRect() ?? null;
      setRect((old) => (old && next && old.x === next.x && old.y === next.y && old.width === next.width && old.height === next.height ? old : next));
    };
    read();
    const timer = window.setInterval(read, 200);
    window.addEventListener("resize", read);
    document.addEventListener("scroll", read, true);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("resize", read);
      document.removeEventListener("scroll", read, true);
    };
  }, [selectors]);
  return rect;
}

function Card({ at, asked, onEnd }: State & { at: number; onEnd: () => void }) {
  const step = STEPS[at]!;
  const rect = useTargetRect(step.targets);
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 340, height: 200 });
  const id = useId();
  const last = at === STEPS.length - 1;

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ width: el.offsetWidth, height: el.offsetHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Take the keyboard when the trader asked for the tour, or when nothing else has it. Never pull it out of a field.
  useEffect(() => {
    const busy = document.activeElement;
    const free = !busy || busy === document.body || busy.tagName === "MAIN" || box.current?.contains(busy);
    if (asked || free) box.current?.focus({ preventScroll: true });
  }, [asked, at]);

  const move = (by: number) => set({ step: at + by, asked: true });
  const next = () => (last ? onEnd() : move(1));
  const spot = placeCard(rect, size, { width: window.innerWidth, height: window.innerHeight });

  return createPortal(
    <>
      {rect && <div className={s.ring} style={ringAround(rect, window.innerWidth, window.innerHeight)} aria-hidden />}
      <div
        ref={box}
        className={s.card}
        role="dialog"
        aria-labelledby={`${id}-title`}
        aria-describedby={`${id}-text`}
        tabIndex={-1}
        style={{ left: spot.left, top: spot.top }}
        onKeyDown={(e) => {
          if (e.key === "Escape") onEnd();
          else if (e.key === "ArrowRight") next();
          else if (e.key === "ArrowLeft" && at > 0) move(-1);
          else return;
          e.preventDefault();
          e.stopPropagation();
        }}
      >
        <p className={s.count}>
          <span className="num">
            {at + 1} of {STEPS.length}
          </span>
          <span className={s.ticks} aria-hidden>
            {STEPS.map((x, i) => (
              <i key={x.title} data-on={i <= at || undefined} />
            ))}
          </span>
        </p>
        <h2 className={s.title} id={`${id}-title`}>
          {step.title}
        </h2>
        <p className={s.text} id={`${id}-text`}>
          {step.text}
        </p>
        <div className={s.actions}>
          {!last && (
            <Button size="sm" variant="quiet" onClick={onEnd}>
              Skip the tour
            </Button>
          )}
          <span className={s.gap} />
          {at > 0 && (
            <Button size="sm" onClick={() => move(-1)}>
              Back
            </Button>
          )}
          <Button size="sm" variant="primary" onClick={next}>
            {last ? "Finish" : "Next"}
          </Button>
        </div>
        <p className={s.keys}>Arrow keys move, Esc closes. The rest of the screen stays usable.</p>
      </div>
      <p className="visually-hidden" role="status">
        {asked ? "" : "A short tour is open at the end of the page. Carry on without it, or press Escape inside it to close it."}
      </p>
    </>,
    document.body,
  );
}

/** A first look at the screen in five steps. It opens by itself once, on the command center, and blocks nothing. */
export function Tour() {
  const place = usePlace();
  const { step, asked } = useSyncExternalStore(subscribe, () => state);
  const settings = useQuery("settings.get", {});
  const save = useAction("settings.set");
  const offered = useRef(false);
  const before = useRef<Element | null>(null);
  const done = settings.data?.tour_done;

  useEffect(() => {
    if (done !== false || place !== "command" || offered.current) return;
    offered.current = true;
    if (state.step < 0) set({ step: 0, asked: false });
  }, [done, place]);

  const open = step >= 0;
  useEffect(() => {
    if (!open) return;
    before.current = document.activeElement;
    // Every step points at the command center or at the frame around it.
    if (asked) go("command");
    // Only the moment of opening counts.
  }, [open]);

  useCommands("Help", [{ id: "tour", label: "Take the short tour", keywords: "help introduction start guide", run: startTour }]);

  if (!open) return null;
  const end = () => {
    offered.current = true;
    set({ step: -1, asked: false });
    if (before.current instanceof HTMLElement && before.current.isConnected) before.current.focus({ preventScroll: true });
    if (!done) void save.run({ tour_done: true });
  };
  return <Card key="tour" step={step} at={step} asked={asked} onEnd={end} />;
}
