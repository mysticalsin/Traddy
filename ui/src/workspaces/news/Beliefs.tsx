import { FileArrowUp } from "@phosphor-icons/react/FileArrowUp";
import { Trash } from "@phosphor-icons/react/Trash";
import { useState } from "react";
import { type Query, useAction, useQuery } from "@/api";
import type { HypothesisVerdict } from "@/api/types/HypothesisVerdict";
import type { ImportSummary } from "@/api/types/ImportSummary";
import type { NewsHypothesis } from "@/api/types/NewsHypothesis";
import { Button, ConfirmDialog, Dialog, EmptyState, Field, FileDrop, IconButton, Panel, panelState, Select, StatusWord, TextArea, TextInput, toast } from "@/kit";
import { BeliefRow } from "./BeliefRow";
import { VERDICT_WORD } from "./model";
import s from "./news.module.css";
import { Failure, ImportResult } from "./parts";

const ORDER: HypothesisVerdict[] = ["agrees", "disagrees", "no_clear_effect", "too_few_events", "not_tested"];

function ImportNotes({ onDone }: { onDone: () => void }) {
  const [text, setText] = useState("");
  const [name, setName] = useState("");
  const [done, setDone] = useState<ImportSummary | null>(null);
  const importing = useAction("news.import_beliefs");
  if (done)
    return (
      <div className={s.wizard}>
        <ImportResult summary={done} noun="Beliefs" />
        <div className={s.actions}>
          <Button variant="primary" onClick={onDone}>
            Compare them with the data
          </Button>
        </div>
      </div>
    );
  return (
    <div className={s.wizard}>
      <p className={s.quiet}>
        Write a heading for each market. Below it, write one belief per line, for example: <i>- CPI m/m: good news bullish, bad news bearish</i>. A direction that is not clear stays empty, never guessed.
      </p>
      <Field label="Whose beliefs are these?" hint="A name for this set of notes. It lets you remove them together.">
        <TextInput value={name} onChange={setName} data-autofocus />
      </Field>
      <Field label="Notes">
        <TextArea rows={9} value={text} onChange={setText} placeholder={"## US30\n- CPI m/m: good news bullish, bad news bearish"} />
      </Field>
      <FileDrop label="Or drop a text file" accept={[".md", ".txt"]} maxBytes={1_000_000} onFiles={([f]) => f && setText(f.content)} />
      <Failure error={importing.error} />
      <div className={s.actions}>
        <Button
          variant="primary"
          busy={importing.busy}
          disabled={!text.trim() || !name.trim()}
          onClick={async () => {
            const summary = await importing.run({ text, namespace: name.trim() });
            if (summary) setDone(summary);
          }}
        >
          Read these notes
        </Button>
      </div>
    </div>
  );
}

/** Stated beliefs beside measured evidence. Nothing on this screen reaches a signal or an order. */
export function Beliefs({ query, progress, onStudy }: { query: Query<NewsHypothesis[]>; progress: { done: number; of: number } | null; onStudy: (event: string, dataset?: string) => void }) {
  const [adding, setAdding] = useState(false);
  const [asking, setAsking] = useState<string | null>(null);
  const [market, setMarket] = useState("all");
  const [verdict, setVerdict] = useState<HypothesisVerdict | "all">("all");
  const remove = useAction("news.remove_beliefs");
  const instruments = useQuery("instruments.list", {});
  const data = useQuery("data.list", {});

  const all = query.data ?? [];
  const symbol = (id: string) => instruments.data?.find((i) => i.id === id)?.symbol ?? id;
  const count = (v: HypothesisVerdict) => all.filter((b) => b.verdict === v).length;
  const markets = [...new Set(all.map((b) => b.instrument_id))];
  const authors = [...new Set(all.map((b) => b.namespace))];
  const rows = all
    .filter((b) => (market === "all" || b.instrument_id === market) && (verdict === "all" || b.verdict === verdict))
    .sort((a, b) => ORDER.indexOf(a.verdict) - ORDER.indexOf(b.verdict) || b.weight - a.weight);
  const settled = count("agrees") + count("disagrees");

  const add = (
    <Button variant="primary" icon={<FileArrowUp weight="light" size={16} />} onClick={() => setAdding(true)}>
      Import notes
    </Button>
  );
  return (
    <>
      <Panel
        flush={all.length > 0}
        state={panelState(query, {
          failed: "The beliefs could not be read",
          lines: 8,
          isEmpty: (d) => d.length === 0,
          empty: {
            title: "No beliefs written down yet",
            reason: "Most traders carry rules such as “good jobs numbers push gold down”. Import yours and Traddy sets each one beside what price really did. A belief never creates a trade.",
            action: add,
          },
        })}
      >
        <h2 className="visually-hidden">Beliefs beside the data</h2>
        <header className={s.lead}>
          <StatusWord
            size="lg"
            word={progress ? `Testing ${Math.min(progress.done + 1, progress.of)} of ${progress.of}` : settled === 0 ? "Nothing settled yet" : `${count("agrees")} of ${settled} hold up`}
            reason={
              progress
                ? "Each belief is held against the releases and prices on file. Beliefs never create a trade."
                : settled === 0
                ? "None of these beliefs has enough releases behind it to agree or disagree with. They are kept as written, and they never create a trade."
                : `The data agrees with ${count("agrees")} and disagrees with ${count("disagrees")}. The other ${all.length - settled} are open. Beliefs never create a trade.`
            }
          />
          <div className={s.leadActions}>{add}</div>
        </header>
        <div className={s.controls} role="group" aria-label="Belief filters">
          <div className={s.pick}>
            <Select label="Market" value={market} onChange={setMarket} options={[{ value: "all", label: "All markets" }, ...markets.map((m) => ({ value: m, label: symbol(m) }))]} />
          </div>
          <div className={s.pick}>
            <Select<HypothesisVerdict | "all">
              label="What the data says"
              value={verdict}
              onChange={setVerdict}
              options={[{ value: "all", label: `Every verdict (${all.length})` }, ...ORDER.map((v) => ({ value: v, label: `${VERDICT_WORD[v]} (${count(v)})`, disabled: count(v) === 0 }))]}
            />
          </div>
          <ul className={s.authors} aria-label="Whose notes">
            {authors.map((name) => (
              <li key={name}>
                {name} <span className="num">{all.filter((b) => b.namespace === name).length}</span>
                <IconButton size="sm" label={`Remove ${name}`} icon={<Trash weight="light" size={16} />} onClick={() => setAsking(name)} />
              </li>
            ))}
          </ul>
        </div>
        <div className={s.beliefHead} aria-hidden>
          <span>What was said</span>
          <span>What the data says</span>
        </div>
        {rows.length > 0 ? (
          <ul className={s.beliefs}>
            {rows.map((b) => {
              const d = data.data?.find((x) => x.instrument_id === b.instrument_id);
              return <BeliefRow key={b.id} belief={b} market={symbol(b.instrument_id)} onStudy={d ? () => onStudy(b.event, d.id) : undefined} />;
            })}
          </ul>
        ) : (
          <div className={s.blank}>
            <EmptyState
              title="No belief fits both filters"
              reason="Widen the market or the verdict."
              action={
                <Button
                  onClick={() => {
                    setMarket("all");
                    setVerdict("all");
                  }}
                >
                  Show all beliefs
                </Button>
              }
            />
          </div>
        )}
      </Panel>
      <Dialog open={adding} onClose={() => setAdding(false)} title="Import beliefs from notes" width={600}>
        <ImportNotes onDone={() => setAdding(false)} />
      </Dialog>
      <ConfirmDialog
        open={asking !== null}
        danger
        busy={remove.busy}
        title={`Remove the beliefs of ${asking ?? ""}?`}
        confirmLabel="Remove beliefs"
        onClose={() => {
          setAsking(null);
          remove.clear();
        }}
        onConfirm={async () => {
          if (asking === null || !(await remove.run({ namespace: asking }))) return;
          toast(`The beliefs of ${asking} were removed`, "done");
          setAsking(null);
        }}
      >
        <p>Their original words go too. The calendar and the studies stay as they are.</p>
        <Failure error={remove.error} />
      </ConfirmDialog>
    </>
  );
}
