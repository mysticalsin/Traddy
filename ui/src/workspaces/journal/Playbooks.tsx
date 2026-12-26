import { ArrowDown } from "@phosphor-icons/react/ArrowDown";
import { ArrowUp } from "@phosphor-icons/react/ArrowUp";
import { Plus } from "@phosphor-icons/react/Plus";
import { X } from "@phosphor-icons/react/X";
import { useEffect, useRef, useState } from "react";
import { type Query, useAction, useQuery } from "@/api";
import type { Bucket } from "@/api/types/Bucket";
import type { Playbook } from "@/api/types/Playbook";
import { Button, ConfirmDialog, errorText, Field, IconButton, Panel, panelState, Panels, TextArea, TextInput, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatPercent, formatR } from "@/lib/format";
import { isFiltered } from "./model";
import s from "./Playbooks.module.css";
import { domain, Interval, Money, R, useJournal, useKept } from "./shared";
import { trades, whole } from "./words";

const BLANK: Playbook = { id: "", name: "", setup: "", rules: [""], notes: "", updated_at: 0 };

/** The trader's own recipes, each with what it has really earned. `draft` counts requests for a new one. */
export function Playbooks({ query, draft }: { query: Query<Playbook[]>; draft: number }) {
  const { filter, view } = useJournal();
  const report = useKept(useQuery("journal.report", filter));
  const [open, setOpen] = useState<string | null>(null);
  const [editing, setEditing] = useState<Playbook | null>(draft > 0 ? BLANK : null);
  const seen = useRef(draft);
  useEffect(() => {
    if (draft !== seen.current) setEditing(BLANK);
    seen.current = draft;
  }, [draft]);

  const books = query.data ?? [];
  const bucket = (id: string) => report.data?.by_playbook.find((b) => b.key === id);
  const book = books.find((b) => b.id === open) ?? books[0];
  const [from, to] = domain(books.map((b) => bucket(b.id)?.expectancy_r));
  const state = panelState(query, { failed: "The playbooks could not be read" });

  if (state) return <Panel state={state} />;
  if (books.length === 0 && !editing)
    return (
      <Panel
        state={{
          kind: "empty",
          title: "No playbook yet",
          reason: "A playbook is one setup you trade, written down as rules you can check before the entry. Trades you file under it show whether the rules earn anything.",
          action: (
            <Button variant="primary" onClick={() => setEditing(BLANK)}>
              Write a playbook
            </Button>
          ),
        }}
      />
    );

  return (
    <Panels columns="minmax(0, 1fr) minmax(0, 1.35fr)">
      <Panel
        title="Playbooks"
        count={books.length}
        flush
        actions={
          <Button size="sm" icon={<Plus weight="light" size={14} />} onClick={() => setEditing(BLANK)}>
            New playbook
          </Button>
        }
        footer={`${report.error ? "The results could not be worked out." : "Results come from the trades filed under each playbook."}${isFiltered(view) ? " Filters are on, so not all of them count." : ""}`}
      >
        <ul>
          {books.map((b) => {
            const r = bucket(b.id);
            return (
              <li key={b.id}>
                <button
                  type="button"
                  className={s.book}
                  aria-current={!editing && b.id === book?.id ? "true" : undefined}
                  onClick={() => {
                    setOpen(b.id);
                    setEditing(null);
                  }}
                >
                  <span className={s.name}>{b.name}</span>
                  <span className={cx("num", s.right)}>{r ? <Money micros={r.net_micros} decimals={0} /> : <span className={s.dim}>No trades</span>}</span>
                  <span className={cx("num", s.dim)}>
                    {b.rules.length} {b.rules.length === 1 ? "rule" : "rules"}
                    {r ? `, ${trades(r.n)}` : ""}
                  </span>
                  {r?.expectancy_r && <Interval {...r.expectancy_r} from={from} to={to} />}
                </button>
              </li>
            );
          })}
        </ul>
      </Panel>
      {editing ? (
        <Editor
          key={editing.id || "new"}
          start={editing}
          onDone={(saved) => {
            setEditing(null);
            if (saved) setOpen(saved.id);
          }}
        />
      ) : (
        book && <Reader key={book.id} book={book} result={bucket(book.id)} onEdit={() => setEditing(book)} />
      )}
    </Panels>
  );
}

function Reader({ book, result, onEdit }: { book: Playbook; result: Bucket | undefined; onEdit: () => void }) {
  const { zone, showTrades } = useJournal();
  const remove = useAction("journal.delete_playbook");
  const [asking, setAsking] = useState(false);
  const e = result?.expectancy_r;
  return (
    <Panel
      actions={
        <>
          <Button size="sm" onClick={onEdit}>
            Edit
          </Button>
          <Button size="sm" variant="quiet" onClick={() => setAsking(true)}>
            Delete playbook
          </Button>
        </>
      }
      tag={<span className={s.dim}>Changed {formatDate(book.updated_at, zone)}</span>}
    >
      <article className={s.page}>
        <header>
          <h2 className={s.title}>{book.name}</h2>
          {book.setup && <p className={s.dim}>Setup: {book.setup}</p>}
        </header>
        <div>
          <h3>Before the entry</h3>
          {book.rules.length > 0 ? (
            <ol className={s.rules}>
              {book.rules.map((r, i) => (
                <li key={i}>{r}</li>
              ))}
            </ol>
          ) : (
            <p className={s.dim}>No rules written. Without them there is nothing to check before a trade.</p>
          )}
        </div>
        {book.notes && (
          <div>
            <h3>When to use it</h3>
            <p className={s.when}>{book.notes}</p>
          </div>
        )}
        <div>
          <h3>What it has earned</h3>
          {result ? (
            <>
              <dl className={s.figures}>
                <div>
                  <dt>Average</dt>
                  <dd>
                    <R value={e?.value} />
                  </dd>
                </div>
                <div>
                  <dt>Net</dt>
                  <dd>
                    <Money micros={result.net_micros} decimals={0} />
                  </dd>
                </div>
                <div>
                  <dt>Win rate</dt>
                  <dd className="num">{typeof result.win_rate_pct === "number" ? formatPercent(result.win_rate_pct / 100, 0) : "–"}</dd>
                </div>
              </dl>
              <p className={cx(s.dim, "num")}>
                {trades(result.n)}. {e ? `95% interval ${formatR(e.low)} to ${formatR(e.high)}, n = ${whole(e.n)}.` : "No stop on record, so no R."} {result.n < 30 && "Too few to rely on."}
              </p>
              <div style={{ marginTop: 12 }}>
                <Button onClick={() => showTrades({ playbooks: [book.id] })}>Show its trades</Button>
              </div>
            </>
          ) : (
            <p className={s.dim}>No trade in view is filed under this playbook. Choose it in a trade's review, or for several trades at once in the list.</p>
          )}
        </div>
      </article>
      <ConfirmDialog
        open={asking}
        onClose={() => {
          setAsking(false);
          remove.clear();
        }}
        danger
        busy={remove.busy}
        title={`Delete "${book.name}"?`}
        confirmLabel="Delete playbook"
        cancelLabel="Keep it"
        onConfirm={async () => {
          if ((await remove.run({ id: book.id })) === undefined) return;
          setAsking(false);
          toast("Playbook deleted", "done");
        }}
      >
        <p>Its rules are gone for good. Trades filed under it stay, and their results show as "Deleted playbook".</p>
        {remove.error && (
          <p className={s.loss} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </Panel>
  );
}

function Editor({ start, onDone }: { start: Playbook; onDone: (saved: Playbook | null) => void }) {
  const [book, setBook] = useState<Playbook>({ ...start, rules: start.rules.length > 0 ? start.rules : [""] });
  const [leaving, setLeaving] = useState(false);
  const save = useAction("journal.save_playbook");
  const list = useRef<HTMLOListElement>(null);
  const set = (patch: Partial<Playbook>) => setBook((b) => ({ ...b, ...patch }));
  const focusRule = (i: number) => requestAnimationFrame(() => list.current?.querySelectorAll<HTMLInputElement>("input")[i]?.focus());
  const rule = (i: number, text: string) => set({ rules: book.rules.map((r, k) => (k === i ? text : r)) });
  const insert = (i: number, texts: string[]) => {
    set({ rules: [...book.rules.slice(0, i), ...texts, ...book.rules.slice(i)] });
    focusRule(i + texts.length - 1);
  };
  const drop = (i: number) => {
    set({ rules: book.rules.length === 1 ? [""] : book.rules.filter((_, k) => k !== i) });
    focusRule(Math.max(0, i - 1));
  };
  const swap = (i: number, by: 1 | -1) => {
    const rules = [...book.rules];
    [rules[i], rules[i + by]] = [rules[i + by] ?? "", rules[i] ?? ""];
    set({ rules });
  };
  const changed = JSON.stringify(book) !== JSON.stringify({ ...start, rules: start.rules.length > 0 ? start.rules : [""] });
  const submit = async () => {
    const saved = await save.run({ ...book, name: book.name.trim(), rules: book.rules.map((r) => r.trim()).filter(Boolean) });
    if (!saved) return;
    toast("Playbook saved", "done");
    onDone(saved);
  };

  return (
    <Panel title={start.id ? "Edit playbook" : "New playbook"}>
      <form
        className={s.form}
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className={s.pair}>
          <Field label="Name">
            <TextInput autoFocus value={book.name} maxLength={80} onChange={(name) => set({ name })} placeholder="London continuation" />
          </Field>
          <Field label="Setup" optional hint="The setup name on your trades">
            <TextInput value={book.setup} maxLength={80} onChange={(setup) => set({ setup })} />
          </Field>
        </div>
        <fieldset className={s.ruleset}>
          <legend>Rules to check before the entry</legend>
          <ol ref={list}>
            {book.rules.map((r, i) => (
              <li key={i}>
                <span className={cx("num", s.number)}>{i + 1}</span>
                <TextInput
                  label={`Rule ${i + 1}`}
                  value={r}
                  placeholder={i === 0 ? "The 15-minute candle has closed beyond the level" : undefined}
                  onChange={(v) => rule(i, v)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      insert(i + 1, [""]);
                    } else if (e.key === "Backspace" && r === "" && book.rules.length > 1) {
                      e.preventDefault();
                      drop(i);
                    }
                  }}
                  onPaste={(e) => {
                    const lines = e.clipboardData.getData("text").split(/\r?\n/).map((x) => x.replace(/^\s*(?:[-*•]|\d+[.)])\s+/, "").trim()).filter(Boolean);
                    if (lines.length < 2) return;
                    e.preventDefault();
                    if (r === "") set({ rules: [...book.rules.slice(0, i), ...lines, ...book.rules.slice(i + 1)] });
                    else insert(i + 1, lines);
                  }}
                />
                <IconButton size="sm" label={`Move rule ${i + 1} up`} disabled={i === 0} icon={<ArrowUp weight="light" size={14} />} onClick={() => swap(i, -1)} />
                <IconButton size="sm" label={`Move rule ${i + 1} down`} disabled={i === book.rules.length - 1} icon={<ArrowDown weight="light" size={14} />} onClick={() => swap(i, 1)} />
                <IconButton size="sm" label={`Remove rule ${i + 1}`} icon={<X weight="light" size={14} />} onClick={() => drop(i)} />
              </li>
            ))}
          </ol>
          <Button size="sm" icon={<Plus weight="light" size={14} />} onClick={() => insert(book.rules.length, [""])}>
            Add rule
          </Button>
        </fieldset>
        <Field label="When to use it" optional>
          <TextArea rows={5} value={book.notes} onChange={(notes) => set({ notes })} />
        </Field>
        {save.error && (
          <p className={s.loss} role="alert">
            The playbook was not saved. {errorText(save.error)}
          </p>
        )}
        <div className={s.buttons}>
          <Button variant="primary" busy={save.busy} disabled={!book.name.trim()} onClick={() => void submit()}>
            Save playbook
          </Button>
          <Button onClick={() => (changed ? setLeaving(true) : onDone(null))}>Cancel</Button>
        </div>
      </form>
      <ConfirmDialog open={leaving} onClose={() => setLeaving(false)} danger title="Discard what you wrote?" confirmLabel="Discard changes" cancelLabel="Keep writing" onConfirm={() => onDone(null)}>
        <p>{start.id ? "The saved playbook stays as it was." : "This playbook has not been saved."}</p>
      </ConfirmDialog>
    </Panel>
  );
}
