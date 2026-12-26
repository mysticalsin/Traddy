import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { Button, ConfirmDialog, ErrorState, errorText, SkeletonLines, StatusWord, TextArea, Workspace } from "@/kit";
import { useCommands } from "@/shell/commands";
import s from "./Describe.module.css";
import { asNew, NEW, storedDraft } from "./draft";

/** The trader's words with every phrase that was not used marked where it stands. */
function marked(text: string, missed: readonly string[]): ReactNode[] {
  const out: ReactNode[] = [];
  let at = 0;
  for (const m of missed) {
    const from = text.indexOf(m, at);
    if (from < 0) continue;
    out.push(text.slice(at, from), <mark key={from}>{m}</mark>);
    at = from + m.length;
  }
  out.push(text.slice(at));
  return out;
}

/** `"phrase" became: meaning`, as the engine writes it. */
function understood(line: string): { said: string; became: string } {
  const m = /^"([\s\S]*)" became: ([\s\S]*)$/.exec(line);
  return m ? { said: m[1]!, became: m[2]! } : { said: "", became: line };
}

/** Reads a sentence back: what was not understood, what was assumed and what it became. Nothing is kept until accepted. */
export function Describe({ text: given, onBack, onAccept }: { text: string; onBack: (text: string) => void; onAccept: (spec: StrategySpec) => void }) {
  const [text, setText] = useState(given);
  const [asked, setAsked] = useState(given);
  const [replace, setReplace] = useState(false);
  // Read again shortly after the typing stops.
  useEffect(() => {
    const id = setTimeout(() => setAsked(text), 400);
    return () => clearTimeout(id);
  }, [text]);
  const q = useQuery("strategy.from_text", { text: asked }, { enabled: asked.trim() !== "", live: false });
  const r = q.data;
  const assumed = useMemo(() => (r?.issues ?? []).filter((i) => i.message.startsWith("Assumed: ")).map((i) => i.message.slice("Assumed: ".length)), [r]);
  const other = (r?.issues ?? []).filter((i) => i.level !== "note" && !i.message.startsWith("Assumed: "));
  const rules = r ? (r.spec.entry_when.when.type === "all" ? r.spec.entry_when.when.rules.length : 1) : 0;
  const accept = () => r && onAccept(asNew(r.spec));
  const tryAccept = () => (storedDraft(NEW) ? setReplace(true) : accept());
  useCommands("Strategy", [{ id: "back", label: "Back to all strategies", run: () => onBack(text) }]);

  const missed = r?.not_understood.length ?? 0;
  return (
    <Workspace
      title="Strategy"
      subtitle={
        <Button size="sm" variant="quiet" icon={<ArrowLeft size={14} />} onClick={() => onBack(text)}>
          All strategies
        </Button>
      }
      actions={
        <Button variant="primary" disabled={!r || rules === 0 || text !== asked} onClick={tryAccept}>
          {missed > 0 ? "Use what was understood" : "Use this strategy"}
        </Button>
      }
    >
      <div className={s.layout}>
        <section className={s.words} aria-label="Your words">
          <h2>Your words</h2>
          <TextArea label="Describe a strategy in your own words" rows={7} value={text} onChange={setText} />
          <p className={s.quiet}>Change the words and they are read again. Nothing is saved from this page.</p>
        </section>
        <section className={s.reading} aria-label="What was understood" aria-busy={q.fetching || text !== asked}>
          {asked.trim() === "" ? (
            <p className={s.quiet}>Write when to enter, where the stop goes and where to take profit.</p>
          ) : q.error ? (
            <ErrorState title="The text could not be read" detail={errorText(q.error)} onRetry={q.refetch} />
          ) : !r ? (
            <SkeletonLines lines={8} />
          ) : (
            <>
              <div role="status">
                <StatusWord
                  size="md"
                  tone={rules === 0 ? "danger" : missed > 0 ? "warn" : undefined}
                  word={rules === 0 ? "No rule found" : missed === 0 ? "All of it was read" : missed === 1 ? "One part was not read" : `${missed} parts were not read`}
                  reason={rules === 0 ? "No entry condition was understood, so there is no strategy yet." : missed > 0 ? "They are not in the strategy. Say them differently, or add them by hand afterwards." : "Check the assumptions before you use it."}
                />
              </div>
              {missed > 0 && (
                <div className={s.block}>
                  <h3>Not understood, word for word</h3>
                  <p className={s.quote}>{marked(asked, r.not_understood)}</p>
                  <ul className={s.missed}>
                    {r.not_understood.map((m, i) => (
                      <li key={`${i}${m}`}>“{m}”</li>
                    ))}
                  </ul>
                </div>
              )}
              {other.length > 0 && (
                <div className={s.block}>
                  <h3>To settle</h3>
                  <ul className={s.lines}>
                    {other.map((i) => (
                      <li key={i.message} className={i.level === "error" ? s.error : s.warn}>
                        {i.message}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {assumed.length > 0 && (
                <div className={s.block}>
                  <h3>Assumed, because you did not say</h3>
                  <ul className={s.lines}>
                    {assumed.map((a) => (
                      <li key={a}>{a[0]!.toUpperCase() + a.slice(1)}</li>
                    ))}
                  </ul>
                </div>
              )}
              {r.understood.length > 0 && (
                <div className={s.block}>
                  <h3>Understood</h3>
                  <dl className={s.pairs}>
                    {r.understood.map(understood).map((u, i) => (
                      <div key={`${i}${u.said}`}>
                        <dt>{u.said ? `“${u.said}”` : ""}</dt>
                        <dd>{u.became[0]?.toUpperCase() + u.became.slice(1)}</dd>
                      </div>
                    ))}
                  </dl>
                </div>
              )}
            </>
          )}
        </section>
      </div>
      <ConfirmDialog open={replace} onClose={() => setReplace(false)} danger title={`Replace ${storedDraft(NEW)?.spec.name || "the unsaved strategy"}?`} confirmLabel="Replace it" cancelLabel="Keep it" onConfirm={accept}>
        <p>It was never saved, and only one unsaved strategy can be kept. Go back and save it first if you want both.</p>
      </ConfirmDialog>
    </Workspace>
  );
}
