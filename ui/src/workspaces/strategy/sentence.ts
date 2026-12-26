/** Finds the editable parts inside the engine's own sentence, so the words on screen are always the engine's. */
import type { Condition } from "@/api/types/Condition";
import { anyOf, type FieldDef, kindOf, percentOf, plain } from "./vocabulary";

export type Part = { text: string } | { field: FieldDef; phrase: string };

export type Values = Record<string, unknown>;
export const valuesOf = (c: Condition): Values => c as unknown as Values;

/** A field's current value in the words the engine uses for it. */
export function phraseOf(f: FieldDef, v: unknown): string {
  if (f.kind === "percent") return percentOf(Number(v));
  if (f.kind === "whole" || f.kind === "real") return plain(Number(v));
  const words = (x: unknown) => {
    const c = f.choices?.find((o) => o.value === x);
    return c ? (c.phrase ?? c.label) : String(x).replaceAll("_", " ");
  };
  return f.kind === "several" ? anyOf((v as string[]).map(words)) : words(v);
}

/** Cuts a sentence into plain words and editable parts. Fields the sentence does not show come back in `rest`. */
export function parts(sentence: string, c: Condition): { parts: Part[]; rest: FieldDef[] } {
  const fields = kindOf(c)?.fields ?? [];
  const values = valuesOf(c);
  // One bar is written without its number. Bring the number back, so it can be edited.
  const s = values.within_bars === 1 ? sentence.replace("on the last closed bar", "within the last 1 bars") : sentence;
  const lower = s.toLowerCase();
  const out: Part[] = [];
  const shown = new Set<string>();
  let at = 0;
  const wave = c.type === "wave" ? s.indexOf(": ") : -1;
  for (const f of fields) {
    const phrase = phraseOf(f, values[f.key]);
    const from = wave > 0 ? wave + 2 : seek(lower, phrase.toLowerCase(), at, f);
    if (from < 0) continue;
    const to = wave > 0 ? s.length : from + phrase.length;
    if (from > at) out.push({ text: s.slice(at, from) });
    out.push({ field: f, phrase: s.slice(from, to) });
    shown.add(f.key);
    at = to;
  }
  if (at < s.length) out.push({ text: s.slice(at) });
  return { parts: out, rest: fields.filter((f, i) => !shown.has(f.key) && fields.findIndex((g) => g.key === f.key) === i) };
}

/** Numbers match whole numbers only: the 5 in "15 min" is not a 5. */
function seek(s: string, phrase: string, from: number, f: FieldDef): number {
  const number = f.kind !== "choice" && f.kind !== "several";
  for (let i = s.indexOf(phrase, from); i >= 0; i = s.indexOf(phrase, i + 1)) {
    if (!number || (!/[\d.]/.test(s[i - 1] ?? "") && !/^(\d|\.\d)/.test(s.slice(i + phrase.length)))) return i;
  }
  return -1;
}
