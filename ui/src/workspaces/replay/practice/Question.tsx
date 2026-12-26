import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { useCallback, useEffect, useRef, useState } from "react";
import { type Drill, type DrillAnswer, type RpcError, type Tf, useAction, useQuery } from "@/api";
import { Button, errorText, Kbd, ProvenanceTag, Workspace } from "@/kit";
import { cx } from "@/lib/cx";
import { useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { useNames } from "../lookups";
import { ANSWER_WORDS } from "../words";
import { DrillChart } from "./DrillChart";
import { isRight, type Answered } from "./kinds";
import { Reveal } from "./Reveal";
import s from "./Question.module.css";

const ANSWERS: ReadonlyArray<{ id: DrillAnswer; key: string }> = [
  { id: "long", key: "b" },
  { id: "short", key: "s" },
  { id: "wait", key: "w" },
];

const LIFT_MS = 1600;

/** Runs from 0 to 1 once `on` turns true, so the hidden bars arrive in the order they happened. */
function useLift(on: boolean, animate: boolean): number {
  const [at, setAt] = useState(on ? 1 : 0);
  useEffect(() => {
    if (!on) return setAt(0);
    if (!animate || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return setAt(1);
    const start = performance.now();
    const timer = window.setInterval(() => {
      const p = Math.min(1, (performance.now() - start) / LIFT_MS);
      setAt(p);
      if (p === 1) window.clearInterval(timer);
    }, 50);
    return () => window.clearInterval(timer);
  }, [on, animate]);
  return on ? at : 0;
}

const mmss = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;

/** Time spent on this question. Its own component, so a tick does not redraw the charts. */
function Elapsed({ since }: { since: number | null }) {
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(performance.now()), 250);
    return () => window.clearInterval(id);
  }, []);
  return (
    <span className={cx(s.clock, "num")} role="timer" aria-label="Time on this question">
      {mmss(since === null ? 0 : Math.max(0, now - since))}
    </span>
  );
}

/** One question of a set: the charts up to a moment, three answers, then what the rules said and what followed. */
export function Question({ drill, index, onIndex, onDrill, onSummary, onLeave }: {
  drill: Drill;
  index: number;
  onIndex: (index: number) => void;
  onDrill: (drill: Drill) => void;
  onSummary: () => void;
  onLeave: () => void;
}) {
  const item = drill.items[index]!;
  const answered = item.answer && item.reveal ? (item as Answered) : null;
  const [tfs, setTfs] = useStored<[Tf, Tf]>("replay:drill-tfs", ["M15", "M5"]);
  const [since, setSince] = useState<number | null>(null);
  const [fresh, setFresh] = useState<string | null>(null);
  const send = useAction("coach.answer");
  const names = useNames();
  const lift = useLift(answered !== null, fresh === item.id);
  const next = useRef<HTMLButtonElement>(null);
  const result = useRef<HTMLDivElement>(null);

  // The confirmation bars always close on the moment, so their last close is the price at the answer.
  const small = useQuery("coach.bars", { drill_id: drill.id, item_id: item.id, tf: "M5" }, { enabled: answered !== null });
  const moment = small.data?.hidden_after;
  const price = moment == null ? undefined : small.data!.bars.c[small.data!.bars.t.findLastIndex((t) => t < moment)];

  const onReady = useCallback(() => setSince((x) => x ?? performance.now()), []);
  const open = answered === null;
  const busy = send.busy;

  const answer = async (a: DrillAnswer) => {
    if (!open || busy || since === null) return;
    const elapsed = Math.round(performance.now() - since);
    setFresh(item.id);
    const after = await send.run({ drill_id: drill.id, item_id: item.id, answer: a, elapsed_ms: elapsed });
    if (after) onDrill(after);
  };

  const following = drill.items.findIndex((i, n) => n > index && !i.answer);
  const waiting = following >= 0 ? following : drill.items.findIndex((i) => !i.answer);
  const goNext = () => (waiting >= 0 ? onIndex(waiting) : onSummary());

  useEffect(() => {
    if (fresh !== item.id || open) return;
    next.current?.focus({ preventScroll: true });
    result.current?.scrollIntoView({ block: "nearest" });
  }, [open, fresh, item.id]);

  useHotkeys(
    open
      ? ANSWERS.map((a) => ({ combo: a.key, label: `Answer ${ANSWER_WORDS[a.id]}`, group: "Practice", run: () => void answer(a.id) }))
      : [{ combo: "n", label: waiting >= 0 ? "Next question" : "See the result", group: "Practice", run: goNext }],
  );

  const instrument = answered ? names.instrument(answered.reveal.instrument_id) : undefined;
  const chart = (i: 0 | 1) => (
    <DrillChart
      key={i}
      drillId={drill.id}
      itemId={item.id}
      tf={tfs[i]}
      onTf={(tf) => setTfs(i === 0 ? [tf, tfs[1]] : [tfs[0], tf])}
      lift={lift}
      market={instrument}
      price={price}
      onReady={onReady}
    />
  );

  return (
    <Workspace
      title={drill.title}
      subtitle={<span className="num">Question {index + 1} of {drill.items.length}</span>}
      actions={
        <>
          <ProvenanceTag kind={drill.provenance} />
          <Button icon={<ArrowLeft />} onClick={onLeave}>
            Leave for now
          </Button>
        </>
      }
      toolbar={<Marks drill={drill} index={index} onIndex={onIndex} />}
    >
      <div className={s.question}>
        <div className={s.charts}>
          {chart(0)}
          {chart(1)}
          <p className={s.shifted}>
            {open
              ? "The market is hidden, prices are rescaled and dates are moved by whole weeks. Times of day are real."
              : "Prices are real again. Dates stay moved, so they do not give the other questions away."}
          </p>
        </div>
        <div className={cx(s.side, !open && s.sideOpen)} ref={result}>
          {answered ? (
            <Reveal
              item={answered}
              market={instrument}
              last={waiting < 0}
              nextRef={next}
              onNext={goNext}
            />
          ) : (
            <Ask since={since} busy={busy} error={send.error} onAnswer={(a) => void answer(a)} />
          )}
        </div>
      </div>
    </Workspace>
  );
}

function Ask({ since, busy, error, onAnswer }: { since: number | null; busy: boolean; error: RpcError | undefined; onAnswer: (a: DrillAnswer) => void }) {
  return (
    <>
      <div className={s.ask}>
        <h2 className={s.prompt}>What do the rules say here?</h2>
        <Elapsed since={since} />
      </div>
      <div className={s.answers} role="group" aria-label="Your answer">
        {ANSWERS.map((a) => (
          <button key={a.id} type="button" className={s.answer} aria-disabled={busy || since === null || undefined} onClick={() => onAnswer(a.id)}>
            <span>{ANSWER_WORDS[a.id]}</span>
            <Kbd combo={a.key} />
          </button>
        ))}
      </div>
      <p className={s.hint} role="status">
        {since === null ? "Drawing the charts." : busy ? "Recording your answer." : "Judge only what has closed. The clock is noted, not scored."}
      </p>
      {error && (
        <p className={s.failed} role="alert">
          Your answer was not recorded. {errorText(error)}
        </p>
      )}
    </>
  );
}

/** One tick per question: open, matched the rules, or did not. */
function Marks({ drill, index, onIndex }: { drill: Drill; index: number; onIndex: (i: number) => void }) {
  const open = drill.items.findIndex((i) => !i.answer);
  return (
    <ol className={s.marks} aria-label="Questions in this set">
      {drill.items.map((i, n) => {
        const done = i.answer && i.reveal ? (i as Answered) : null;
        const state = done ? (isRight(done) ? "matched the rules" : "did not match the rules") : "not answered";
        return (
          <li key={i.id}>
            <button
              type="button"
              className={cx(s.mark, done && (isRight(done) ? s.matched : s.missed), n === index && s.here)}
              aria-current={n === index ? "step" : undefined}
              aria-label={`Question ${n + 1}, ${state}`}
              title={`Question ${n + 1}, ${state}`}
              // Questions come in order, so an unanswered one ahead cannot be opened early.
              disabled={!done && n !== open}
              onClick={() => onIndex(n)}
            >
              <i aria-hidden />
              <span className="num" aria-hidden>
                {n + 1}
              </span>
            </button>
          </li>
        );
      })}
    </ol>
  );
}
