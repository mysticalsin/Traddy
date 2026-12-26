import { useCallback, useEffect, useMemo, useReducer } from "react";
import type { Rule } from "@/api/types/Rule";
import type { StrategySpec } from "@/api/types/StrategySpec";
import type { Tf } from "@/api/types/Tf";
import { readStored, removeStored, writeStored } from "@/lib/storage";
import { withoutOff } from "./tree";

/** What the editor holds. `off` lists rules that are switched off: they stay here and never reach the engine. */
export interface Draft {
  spec: StrategySpec;
  off: string[];
}

/** A strategy that has never been saved lives under this key. There is one at a time. */
export const NEW = "new";
const place = (key: string) => `strategy:draft:${key}`;
export const storedDraft = (key: string): Draft | null => readStored<Draft | null>(place(key), null);
export const dropDraft = (key: string) => removeStored(place(key));

interface History {
  past: Draft[];
  now: Draft;
  future: Draft[];
  /** Edits with the same tag in quick succession are one step to undo. */
  tag: string;
  at: number;
}
type Act = { do: "edit"; to: (d: Draft) => Draft; tag: string; at: number } | { do: "undo" } | { do: "redo" } | { do: "saved"; spec: StrategySpec } | { do: "load"; draft: Draft };

const LIMIT = 200;
const JOIN_MS = 900;

export function history(h: History, a: Act): History {
  switch (a.do) {
    case "edit": {
      const now = a.to(h.now);
      if (now === h.now) return h;
      const joined = a.tag !== "" && a.tag === h.tag && a.at - h.at < JOIN_MS;
      return { past: joined ? h.past : [...h.past.slice(-LIMIT), h.now], now, future: [], tag: a.tag, at: a.at };
    }
    case "undo": {
      const last = h.past[h.past.length - 1];
      return last ? { past: h.past.slice(0, -1), now: last, future: [h.now, ...h.future], tag: "", at: 0 } : h;
    }
    case "redo": {
      const next = h.future[0];
      return next ? { past: [...h.past, h.now], now: next, future: h.future.slice(1), tag: "", at: 0 } : h;
    }
    case "saved": {
      // The engine filled in identity, version and hash. The rules in the editor stay as they are.
      const stamp = ({ spec, off }: Draft): Draft => ({
        off,
        spec: { ...spec, id: a.spec.id, version: a.spec.version, status: a.spec.status, hash: a.spec.hash, parent: a.spec.parent, created_at: a.spec.created_at, updated_at: a.spec.updated_at },
      });
      return { ...h, past: h.past.map(stamp), now: stamp(h.now), future: h.future.map(stamp), tag: "" };
    }
    case "load":
      return fresh(a.draft);
  }
}
const fresh = (now: Draft): History => ({ past: [], now, future: [], tag: "", at: 0 });

/** Everything the trader can change, as text, to tell an edited strategy from the saved one. */
export function contentOf(s: StrategySpec): string {
  const rule = (r: Rule): unknown => {
    const w = r.when;
    const when = w.type === "all" || w.type === "any" ? { type: w.type, rules: w.rules.map(rule) } : w.type === "not" ? { type: "not", rule: rule(w.rule) } : w;
    return [r.id, when, r.cite ?? null, r.note ?? null];
  };
  const m = s.management;
  const management = [m.breakeven_at_r ?? null, m.trail_atr ?? null, m.time_stop_bars ?? null, m.max_trades_per_day ?? null];
  return stable([s.name, s.description, s.side, s.base_tf, rule(s.entry_when), s.entry, s.stop, s.target, management, s.risk_pct, s.notes]);
}
/** JSON with sorted keys, so the order in which the engine writes fields does not look like an edit. */
function stable(v: unknown): string {
  return JSON.stringify(v, (_, x: unknown) =>
    x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x,
  );
}

export type Edit = (to: (spec: StrategySpec) => StrategySpec, tag?: string) => void;

export interface DraftState {
  draft: Draft;
  /** What the engine sees: the strategy without the rules that are off. */
  live: StrategySpec;
  dirty: boolean;
  edit: Edit;
  setOff: (id: string, off: boolean) => void;
  undo: () => void;
  redo: () => void;
  canUndo: boolean;
  canRedo: boolean;
  saved: (spec: StrategySpec) => void;
  discard: () => void;
}

/** What the editor opens with: the edits left behind on a saved strategy, and otherwise exactly what it was asked to open. */
export const opening = (key: string, saved: StrategySpec | null, initial: Draft): Draft => (saved && storedDraft(key)) ?? initial;

/** One strategy under edit, with undo, and kept on this device until it is saved. Remount it per strategy. */
export function useDraft(key: string, saved: StrategySpec | null, initial: Draft): DraftState {
  const [h, act] = useReducer(history, null, () => fresh(opening(key, saved, initial)));
  const draft = h.now;
  const live = useMemo(() => withoutOff(draft.spec, draft.off), [draft]);
  const dirty = useMemo(() => !saved || contentOf(live) !== contentOf(saved), [live, saved]);

  useEffect(() => {
    if (dirty || draft.off.length > 0) writeStored(place(key), draft);
    else dropDraft(key);
  }, [key, draft, dirty]);

  const edit = useCallback<Edit>((to, tag = "") => act({ do: "edit", tag, at: Date.now(), to: (d) => { const spec = to(d.spec); return spec === d.spec ? d : { ...d, spec }; } }), []);
  const setOff = useCallback(
    (id: string, off: boolean) => act({ do: "edit", tag: "", at: 0, to: (d) => ({ ...d, off: off ? [...d.off.filter((x) => x !== id), id] : d.off.filter((x) => x !== id) }) }),
    [],
  );
  return {
    draft,
    live,
    dirty,
    edit,
    setOff,
    undo: useCallback(() => act({ do: "undo" }), []),
    redo: useCallback(() => act({ do: "redo" }), []),
    canUndo: h.past.length > 0,
    canRedo: h.future.length > 0,
    saved: useCallback((spec) => act({ do: "saved", spec }), []),
    discard: useCallback(() => saved && act({ do: "load", draft: { spec: saved, off: [] } }), [saved]),
  };
}

const newId = () => `s-${Array.from(crypto.getRandomValues(new Uint8Array(5)), (b) => b.toString(16).padStart(2, "0")).join("")}`;

/** An unsaved copy with its own identity. Saving it makes a new strategy, never a version of the original. */
export function asNew(spec: StrategySpec, name = spec.name): StrategySpec {
  return { ...spec, id: newId(), name, version: 1, status: "draft", parent: null, hash: "", created_at: 0, updated_at: 0 };
}

export function blank(base: Tf = "M15"): StrategySpec {
  return asNew({
    id: "",
    name: "",
    version: 1,
    status: "draft",
    description: "",
    side: "both",
    base_tf: base,
    entry_when: { id: "all", when: { type: "all", rules: [] }, cite: null, note: null },
    entry: { type: "market" },
    stop: { type: "atr", tf: base, multiple: 1.5 },
    target: { type: "r_multiple", r: 2 },
    management: { breakeven_at_r: null, trail_atr: null, time_stop_bars: null, max_trades_per_day: null },
    risk_pct: 0.5,
    notes: "",
    parent: null,
    created_at: 0,
    updated_at: 0,
    hash: "",
  });
}
