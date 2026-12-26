import { useRef, useState } from "react";
import { type MemoryItem, useAction, useQuery } from "@/api";
import { Button, Dialog, errorText, Field, Panel, panelState, Row, Stack, Tag, TextArea, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { context, plural, statusWord } from "./labels";
import s from "./memory.module.css";

const isOpen = (i: MemoryItem) => (i.status ?? "open") === "open";

function Idea({ i, zone, symbol, onDecide, onGraph }: { i: MemoryItem; zone: string; symbol: (id: string) => string; onDecide: (approve: boolean) => void; onGraph: () => void }) {
  // The engine writes the finding first and its figures after it.
  const cut = i.text.indexOf(". ") + 1;
  const [lead, rest] = cut > 0 ? [i.text.slice(0, cut), i.text.slice(cut)] : [i.text, ""];
  return (
    <li className={s.idea}>
      <div className={s.ideaStatus}>
        <strong>{isOpen(i) ? "Written down" : statusWord(i.status)}</strong>
        <span className={cx(s.note, "num")}>{formatDate(i.known_at, zone)}</span>
      </div>
      <div className={s.ideaBody}>
        <p className={s.ideaLead}>{lead}</p>
        {rest && <p className={cx(s.ideaRest, "num")}>{rest}</p>}
        <Row gap={1} wrap>
          {[...context(i, symbol), ...i.tags.filter((t) => t !== "hypothesis" && !t.startsWith("group:"))].map((t) => (
            <Tag key={t}>{t.startsWith("cases:") ? `${t.slice(6)} cases` : t}</Tag>
          ))}
        </Row>
      </div>
      <div className={s.ideaSide}>
        {isOpen(i) && (
          <>
            <Button size="sm" onClick={() => onDecide(true)}>
              Approve
            </Button>
            <Button size="sm" onClick={() => onDecide(false)}>
              Reject
            </Button>
          </>
        )}
        <Button size="sm" variant="quiet" onClick={onGraph}>
          Show in graph
        </Button>
      </div>
    </li>
  );
}

/** Ideas drawn from outcomes. A person decides on them, and a decision is only a label. */
export function Patterns({ zone, symbol, onGraph }: { zone: string; symbol: (id: string) => string; onGraph: (id: string) => void }) {
  const ideas = useQuery("memory.list", { bank: "hypotheses", limit: 500 });
  const reflect = useAction("memory.reflect");
  const decide = useAction("memory.decide");
  const [found, setFound] = useState<number | null>(null);
  const [asking, setAsking] = useState<{ item: MemoryItem; approve: boolean } | null>(null);
  const [note, setNote] = useState("");
  const [short, setShort] = useState(false);

  const look = async () => {
    if (reflect.busy) return;
    const fresh = await reflect.run({});
    if (fresh) setFound(fresh.length);
  };
  useHotkeys([{ combo: "p", label: "Look for patterns", group: "Memory", run: () => void look() }]);

  const start = (item: MemoryItem, approve: boolean) => {
    setNote("");
    setShort(false);
    decide.clear();
    setAsking({ item, approve });
  };
  const box = useRef<HTMLDivElement>(null);
  const save = async () => {
    if (!asking) return;
    if (!note.trim()) {
      setShort(true);
      box.current?.querySelector("textarea")?.focus();
      return;
    }
    if (!(await decide.run({ id: asking.item.id, approve: asking.approve, note: note.trim() }))) return;
    toast(asking.approve ? "Idea approved. No rule has changed." : "Idea rejected", "done");
    setAsking(null);
  };

  const list = [...(ideas.data ?? [])].sort((a, b) => b.known_at - a.known_at);
  const groups = [
    { title: "Waiting for your decision", items: list.filter(isOpen), empty: "No idea is waiting. Look for patterns after more trades have closed." },
    { title: "Decided", items: list.filter((i) => !isOpen(i)), empty: null },
  ];
  const button = (
    <Button variant="primary" busy={reflect.busy} onClick={() => void look()}>
      Look for patterns
    </Button>
  );
  return (
    <div className={s.patterns}>
      <div className={s.honest}>
        <h2 className={s.big}>{groups[0]!.items.length > 0 ? plural(groups[0]!.items.length, "open question") : ideas.data ? "No open questions" : "Open questions"}</h2>
        <p>Traddy compares groups of past cases whose results are known, and writes down each group with its count and 95% interval. An idea stays an idea: approving one never changes a rule, a limit or a strategy by itself.</p>
        <Row gap={3} wrap>
          {button}
          <span role="status" className={s.note}>
            {reflect.busy
              ? "Comparing past cases."
              : found === null
                ? ""
                : found === 0
                  ? "Nothing new. Either no group has enough finished cases yet, or what stands out is already written down."
                  : `${plural(found, "new question")} written down.`}
          </span>
        </Row>
        {reflect.error && (
          <p className={s.problem} role="alert">
            <strong>The search for patterns failed.</strong> {errorText(reflect.error)}
          </p>
        )}
      </div>
      {ideas.data && list.length > 0 ? (
        groups.map(
          (g) =>
            (g.items.length > 0 || g.empty) && (
              <Panel key={g.title} title={g.title} count={g.items.length} flush>
                {g.items.length > 0 ? (
                  <ol className={s.ideas}>
                    {g.items.map((i) => (
                      <Idea key={i.id} i={i} zone={zone} symbol={symbol} onDecide={(yes) => start(i, yes)} onGraph={() => onGraph(i.id)} />
                    ))}
                  </ol>
                ) : (
                  <p className={cx(s.inset, s.note)}>{g.empty}</p>
                )}
              </Panel>
            ),
        )
      ) : (
        <Panel
          state={panelState(ideas, {
            failed: "The ideas could not be read",
            lines: 6,
            isEmpty: (d) => d.length === 0,
            empty: { title: "No ideas yet", reason: "Ideas come from paper trades and setups whose results are known. Look for patterns once some have closed, or add an idea of your own." },
          })}
        />
      )}
      <Dialog
        open={asking !== null}
        onClose={() => setAsking(null)}
        title={asking?.approve ? "Approve this idea?" : "Reject this idea?"}
        width={520}
        footer={
          <>
            <Button onClick={() => setAsking(null)}>Cancel</Button>
            <Button variant="primary" busy={decide.busy} onClick={() => void save()}>
              {asking?.approve ? "Approve idea" : "Reject idea"}
            </Button>
          </>
        }
      >
        <Stack gap={3}>
          <p>{asking?.item.text}</p>
          <p className={s.note}>
            {asking?.approve ? "Approval marks the idea as worth keeping. No rule, limit or strategy changes. To trade on it, write it as a strategy and test it on data nobody has looked at." : "The idea stays in memory, marked as rejected, so it is not raised again as new."}
          </p>
          <Field label="Your reason" error={short && !note.trim() ? "Say why in a few words. It helps the next time you read this." : null}>
            <div ref={box}>
              <TextArea rows={3} value={note} onChange={setNote} data-autofocus />
            </div>
          </Field>
          {decide.error && (
            <p className={s.problem} role="alert">
              <strong>Not saved.</strong> {errorText(decide.error)}
            </p>
          )}
        </Stack>
      </Dialog>
    </div>
  );
}
