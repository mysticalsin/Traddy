import type { ReactNode } from "react";

const fold = (t: string) => {
  const w = t.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  return w.length > 3 && w.endsWith("s") && !w.endsWith("ss") ? w.slice(0, -1) : w;
};
const WORD = /[\p{L}\p{N}]+/gu;
const COMMON = new Set("a an and are as at be by for from i in is it of on or that the this to was what when with how".split(" "));

/** Marks the words of a search in a text, forgiving case, accents and plurals as the search itself does. */
export function markWords(text: string, query: string): ReactNode {
  const all = (query.match(WORD) ?? []).map(fold);
  const rare = all.filter((w) => !COMMON.has(w));
  const wanted = new Set(rare.length > 0 ? rare : all);
  const out: ReactNode[] = [];
  let at = 0;
  for (const m of text.matchAll(WORD)) {
    if (!wanted.has(fold(m[0]))) continue;
    out.push(text.slice(at, m.index), <mark key={m.index}>{m[0]}</mark>);
    at = m.index + m[0].length;
  }
  out.push(text.slice(at));
  return out;
}

/** Where a quote stands in a text. Line breaks and case may differ; words may not. */
export function findQuote(text: string, quote: string): [number, number] | null {
  const words = quote.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return null;
  const m = new RegExp(words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("\\s+"), "i").exec(text);
  return m ? [m.index, m.index + m[0].length] : null;
}

const HEADING = /^(#{1,6})\s+(.*)$/;
/** Passage text as it was written. Headings lose their marks, blanked credentials and a quote stand out. */
export function PassageText({ text, quote, query }: { text: string; quote?: string; query?: string }) {
  const hit = quote ? findQuote(text, quote) : null;
  const plain = (t: string, key: string): ReactNode =>
    t.split(/(\[removed\])/).map((p, i) =>
      p === "[removed]" ? (
        <del key={`${key}${i}`} title="A credential stood here. It was blanked before storing.">
          blanked
        </del>
      ) : query ? (
        <span key={`${key}${i}`}>{markWords(p, query)}</span>
      ) : (
        p
      ),
    );
  const lines = (part: string, key: string) =>
    // A heading stands close to its text, so the empty line after it is dropped.
    part
      .replace(/^(#{1,6}\s+.*)\n\s*\n/gm, "$1\n")
      .split("\n")
      .map((line, i, all) => {
        const h = HEADING.exec(line);
        return (
          <span key={`${key}${i}`}>
            {h ? <strong>{plain(h[2] ?? "", "h")}</strong> : plain(line, "l")}
            {i < all.length - 1 && "\n"}
          </span>
        );
      });
  if (!hit) return lines(text, "t");
  return (
    <>
      {lines(text.slice(0, hit[0]), "a")}
      <mark>{text.slice(...hit)}</mark>
      {lines(text.slice(hit[1]), "b")}
    </>
  );
}

/** A snippet reads as one line, so the marks of headings and blanked credentials are put in words. */
export const snippetText = (t: string) => t.replace(/(^|\s)#{1,6}\s+/g, "$1").replaceAll("[removed]", "(blanked)");
