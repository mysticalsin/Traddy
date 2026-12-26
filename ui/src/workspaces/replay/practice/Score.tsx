import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { type Drill, useQuery } from "@/api";
import { Button, type Column, DataTable, errorText, Panel, Panels, ProvenanceTag, Stat, Workspace } from "@/kit";
import { formatDuration, formatPercent } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { useNames } from "../lookups";
import { ANSWER_WORDS, count, waveWord } from "../words";
import { type Answered, answeredOf, isRight, kindOf, missesOf, nextSet, waitsOf } from "./kinds";
import { moveWords } from "./Reveal";
import { useStart } from "./useStart";
import s from "./Practice.module.css";

/** The end of a set. Waiting leads, because that is what the set trains. */
export function Score({ drill, onQuestion, onStarted, onLeave }: { drill: Drill; onQuestion: (index: number) => void; onStarted: (id: string) => void; onLeave: () => void }) {
  const names = useNames();
  const scores = useQuery("coach.scores", {});
  const score = scores.data?.find((x) => x.drill_id === drill.id);
  const start = useStart(onStarted);
  const done = answeredOf(drill);
  const right = done.filter(isRight).length;
  const waits = waitsOf([drill]);
  const misses = missesOf(drill);
  const next = nextSet(drill);
  const kind = kindOf(next.kind)!;
  const length = drill.items.length;
  const time = done.reduce((sum, i) => sum + (i.answered_ms ?? 0), 0);
  const startNext = () => void start.run(next.kind, length);
  useHotkeys([{ combo: "n", label: `Start ${kind.title.toLowerCase()}`, group: "Practice", run: startNext }]);

  const columns: Column<Answered>[] = [
    { key: "n", header: "No.", numeric: true, width: 60, cell: (i) => i.index + 1, value: (i) => i.index },
    { key: "said", header: "You said", width: 88, grow: 0, cell: (i) => ANSWER_WORDS[i.answer], value: (i) => i.answer },
    { key: "rules", header: "The rules said", width: 120, grow: 0, cell: (i) => ANSWER_WORDS[i.reveal.right_answer], value: (i) => i.reveal.right_answer },
    { key: "match", header: "Match", width: 78, grow: 0, cell: (i) => (isRight(i) ? "Yes" : "No"), value: (i) => (isRight(i) ? 1 : 0) },
    { key: "wave", header: "Wave state", width: 140, cell: (i) => waveWord(i.reveal.wave_state), value: (i) => i.reveal.wave_state },
    { key: "market", header: "Market", width: 80, grow: 0, cell: (i) => names.market(i.reveal.instrument_id), value: (i) => i.reveal.instrument_id },
    { key: "after", header: "Then price", width: 164, cell: (i) => moveWords(i.reveal.outcome_atr), value: (i) => i.reveal.outcome_atr },
    { key: "time", header: "Time", numeric: true, width: 64, cell: (i) => formatDuration(i.answered_ms), value: (i) => i.answered_ms ?? null },
  ];

  return (
    <Workspace
      title={drill.title}
      subtitle={`Finished, ${count(length, "question")}`}
      actions={
        <>
          <ProvenanceTag kind={drill.provenance} />
          <Button icon={<ArrowLeft />} onClick={onLeave}>
            All practice
          </Button>
        </>
      }
    >
      <div className={s.lead}>
        <WaitLine right={waits.right} of={waits.of} />
        <div className={s.stats}>
          <Stat label="Matched the rules" value={`${right} of ${done.length}`} />
          <Stat label="Score" value={score ? formatPercent(score.score_pct / 100, 0) : "–"} sampleSize={score?.n} />
          <Stat label="Time per question" value={formatDuration(done.length ? Math.round(time / done.length) : null)} />
        </div>
      </div>
      <Panels columns="minmax(0, 1fr) minmax(280px, 348px)">
        <Panel title="Every question" flush>
          <DataTable label="Every question" columns={columns} rows={done} rowKey={(i) => i.id} onSelect={(i) => onQuestion(i.index)} maxHeight={640} />
        </Panel>
        <div className={s.after}>
          <Panel title="What was missed">
            {misses.length === 0 ? (
              <p className={s.text}>Nothing. Every answer matched the rules.</p>
            ) : (
              <ul className={s.misses}>
                {misses.map((m) => (
                  <li key={m.state}>
                    <span>{waveWord(m.state)}</span>
                    <span className="num">
                      {m.missed} of {m.of}
                    </span>
                    <small>{m.traded === m.missed ? "Traded where the rules said wait" : m.traded === 0 ? "The rules had a trade here" : `Traded against a wait in ${m.traded}, missed a trade in ${m.missed - m.traded}`}</small>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
          <Panel title="Do next">
            <p className={s.nextTitle}>{kind.title}</p>
            <p className={s.text}>{next.why}</p>
            <div className={s.startRow}>
              <Button variant="primary" busy={start.busy} onClick={startNext}>
                Start {count(length, "question")}
              </Button>
            </div>
            {start.error && (
              <p className={s.failed} role="alert">
                The set could not be built. {errorText(start.error)}
              </p>
            )}
          </Panel>
        </div>
      </Panels>
    </Workspace>
  );
}

/** "Wait", and how often it was chosen when it was right. The one figure this place exists for. */
export function WaitLine({ right, of, span = "in this set" }: { right: number; of: number; span?: string }) {
  return (
    <div className={s.waitLine}>
      <strong className={s.wait}>Wait</strong>
      <p className={s.waited}>
        {of === 0
          ? `was never the answer ${span}.`
          : right === of
            ? `was right ${count(of, "time")} ${span}, and you waited every time.`
            : `was right ${count(of, "time")} ${span}. You waited ${right === 0 ? "none" : right} of those times.`}
      </p>
    </div>
  );
}
