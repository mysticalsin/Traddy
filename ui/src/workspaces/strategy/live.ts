import { useEffect, useMemo, useRef, useState } from "react";
import { type Query, useQuery } from "@/api";
import type { Rule } from "@/api/types/Rule";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { each } from "./tree";

/** Follows `value` after a pause, and never while `busy`, so typing stays free and the engine gets one question at a time. */
export function usePaced<T>(value: T, ms: number, busy = false): T {
  const [paced, setPaced] = useState(value);
  useEffect(() => {
    if (busy || Object.is(value, paced)) return;
    const id = setTimeout(() => setPaced(value), ms);
    return () => clearTimeout(id);
  }, [value, paced, ms, busy]);
  return paced;
}

export interface Held<T> {
  data: T | undefined;
  error: Query<T>["error"];
  /** The data on screen answers an earlier question; the next answer is on its way. */
  updating: boolean;
  loading: boolean;
  refetch: () => void;
}

/** Keeps the last answer on screen until the next one arrives. A different `scope` starts empty. */
export function useHeld<T>(q: Query<T>, waiting: boolean, scope: string): Held<T> {
  const last = useRef<{ scope: string; data: T } | null>(null);
  if (q.data !== undefined) last.current = { scope, data: q.data };
  const data = q.data ?? (last.current?.scope === scope ? last.current.data : undefined);
  return { data, error: q.error, updating: waiting || q.fetching, loading: data === undefined && !q.error, refetch: q.refetch };
}

export interface Told {
  label: string;
  when: Rule["when"];
}

/** Each rule in the engine's words, with the condition those words were written for. */
export function useWords(spec: StrategySpec): { words: Map<string, Told>; error: Query<unknown>["error"]; refetch: () => void } {
  const [busy, setBusy] = useState(false);
  const text = useMemo(() => JSON.stringify({ ...spec, name: "", description: "", notes: "" }), [spec]);
  const paced = usePaced(text, 60, busy);
  const asked = useMemo(() => JSON.parse(paced) as StrategySpec, [paced]);
  const q = useQuery("strategy.describe", { spec: asked }, { live: false });
  useEffect(() => setBusy(q.fetching), [q.fetching]);
  const last = useRef(new Map<string, Told>());
  const words = useMemo(() => {
    if (!q.data) return last.current;
    const whens = new Map<string, Rule["when"]>();
    each(asked.entry_when, (r) => void whens.set(r.id, r.when));
    const next = new Map<string, Told>();
    for (const l of q.data) {
      const when = whens.get(l.rule_id);
      if (when) next.set(l.rule_id, { label: l.label, when });
    }
    last.current = next;
    return next;
  }, [q.data, asked]);
  return { words, error: q.error, refetch: q.refetch };
}

/** The part of a strategy that decides trades, as text. Names, notes and sources do not start a new run. */
export function behaviour(spec: StrategySpec): string {
  const bare = (r: Rule): Rule => {
    const w = r.when;
    const when = w.type === "all" || w.type === "any" ? { ...w, rules: w.rules.map(bare) } : w.type === "not" ? { ...w, rule: bare(w.rule) } : w;
    return { id: r.id, when, cite: null, note: null };
  };
  return JSON.stringify({ ...spec, name: "Editing", description: "", notes: "", entry_when: bare(spec.entry_when), version: 0, status: "draft", hash: "", updated_at: 0 });
}
