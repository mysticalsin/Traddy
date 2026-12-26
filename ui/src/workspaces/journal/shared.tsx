import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import { type Query } from "@/api";
import type { FundedAccount } from "@/api/types/FundedAccount";
import type { Instrument } from "@/api/types/Instrument";
import type { Playbook } from "@/api/types/Playbook";
import type { TradeFilter } from "@/api/types/TradeFilter";
import type { TradeList } from "@/api/types/TradeList";
import { cx } from "@/lib/cx";
import { formatMoney, formatR } from "@/lib/format";
import type { View } from "./model";
import s from "./shared.module.css";

/** Keeps the last answer on screen while the next one loads, so a filter change does not blank the page. */
export function useKept<T>(q: Query<T>): Query<T> & { waiting: boolean } {
  const last = useRef<T>(undefined);
  if (q.data !== undefined) last.current = q.data;
  const waiting = q.data === undefined && q.error === undefined && last.current !== undefined;
  return { ...q, data: q.data ?? (q.error ? undefined : last.current), loading: q.loading && !waiting, waiting };
}

export interface JournalApi {
  view: View;
  setView: (patch: Partial<View>) => void;
  clearView: () => void;
  filter: TradeFilter;
  list: Query<TradeList> & { waiting: boolean };
  playbooks: Playbook[];
  accounts: FundedAccount[];
  instrument: (id: string) => Instrument | undefined;
  /** Zone the trader reads times in. */
  zone: string;
  today: string;
  /** True when the workspace has no room for two panes. */
  narrow: boolean;
  openTrade: (id: string) => void;
  showTrades: (patch?: Partial<View>) => void;
  showOnly: (title: string, ids: readonly string[]) => void;
  startImport: () => void;
}
const Ctx = createContext<JournalApi | null>(null);
export const JournalProvider = Ctx.Provider;
export function useJournal(): JournalApi {
  const v = useContext(Ctx);
  if (!v) throw new Error("The journal's parts only work inside the journal.");
  return v;
}

/** Money or R in ink, or in the loss colour with its minus sign. */
export function Money({ micros, plus = true, decimals }: { micros: number | null | undefined; plus?: boolean; decimals?: number }) {
  return <span className={cx("num", (micros ?? 0) < 0 && s.loss)}>{formatMoney(micros, { plus, decimals })}</span>;
}
export function R({ value, decimals }: { value: number | null | undefined; decimals?: number }) {
  return <span className={cx("num", Math.round((value ?? 0) * 100) < 0 && s.loss)}>{formatR(value, decimals)}</span>;
}

/** An estimate as a hand on a scale: the line is its 95 percent interval, the long tick is zero. */
export function Interval({ low, value, high, from, to }: { low: number; value: number; high: number; from: number; to: number }) {
  const at = (v: number) => `${(Math.min(1, Math.max(0, (v - from) / (to - from || 1))) * 100).toFixed(2)}%`;
  return (
    <span className={s.interval} aria-hidden>
      <i className={s.zero} style={{ left: at(0) }} />
      <i className={s.range} style={{ left: at(low), right: `calc(100% - ${at(high)})` }} />
      <i className={cx(s.dot, low <= 0 && high >= 0 && s.hollow)} style={{ left: at(value) }} />
    </span>
  );
}

/** A scale that holds every interval and zero, with a little air. */
export function domain(rows: ReadonlyArray<{ low: number; high: number } | null | undefined>): [number, number] {
  const seen = rows.filter((r) => r !== null && r !== undefined);
  const lo = Math.min(0, ...seen.map((r) => r.low));
  const hi = Math.max(0, ...seen.map((r) => r.high));
  const air = (hi - lo || 1) * 0.06;
  return [lo - air, hi + air];
}

export type SaveState = "idle" | "waiting" | "saving" | "saved" | "failed";

/** Text that saves itself: after a pause, on leaving the field, and when its owner goes away. */
export function useAutosave(saved: string, save: (text: string) => Promise<boolean>) {
  const [draft, setDraft] = useState<string | null>(null);
  const [state, setState] = useState<SaveState>("idle");
  const timer = useRef(0);
  const latest = useRef({ saved, save, draft });
  latest.current.saved = saved;
  latest.current.save = save;

  const flush = async () => {
    window.clearTimeout(timer.current);
    const { draft: text, saved: before, save: run } = latest.current;
    if (text === null || text === before) return;
    setState("saving");
    const done = await run(text);
    if (latest.current.draft === text) setState(done ? "saved" : "failed");
  };
  const flushRef = useRef(flush);
  flushRef.current = flush;

  // Once the engine gives back what was typed, the engine's copy is the text again.
  useEffect(() => {
    if (draft !== null && draft === saved && state === "saved") {
      latest.current.draft = null;
      setDraft(null);
    }
  }, [draft, saved, state]);
  useEffect(() => () => void flushRef.current(), []);

  return {
    text: draft ?? saved,
    state,
    flush,
    set: (text: string) => {
      latest.current.draft = text;
      setDraft(text);
      setState("waiting");
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => void flushRef.current(), 900);
    },
  };
}

const SAVE_WORDS: Record<SaveState, string> = { idle: "Saves by itself", waiting: "Not saved yet", saving: "Saving", saved: "Saved", failed: "Not saved" };
export function SaveNote({ state, error, onRetry }: { state: SaveState; error?: string; onRetry: () => void }) {
  return (
    <span className={cx(s.save, state === "failed" && s.loss)} role="status">
      {SAVE_WORDS[state]}
      {state === "failed" && (
        <>
          {error ? `: ${error}` : "."}{" "}
          <button type="button" className={s.link} onClick={onRetry}>
            Save again
          </button>
        </>
      )}
    </span>
  );
}

/** Width of an element, for layouts that change what they draw and not only how. */
export function useWidth<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [width, setWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    setWidth(el.clientWidth);
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return [ref, width] as const;
}
