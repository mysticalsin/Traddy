import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { DotsThree } from "@phosphor-icons/react/DotsThree";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { type Citation, type Document, type Passage, type RuleCard, useAction, useQuery } from "@/api";
import { Button, ConfirmDialog, Dialog, ErrorState, errorText, Field, IconButton, Menu, Select, SkeletonLines, Tag, TextArea, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatBytes, formatDate } from "@/lib/format";
import { useDisplayZone } from "@/shell/status";
import { group, plural, STATUS } from "../model";
import { blankCard, EditCard } from "../rules/EditCard";
import { findQuote, PassageText } from "../text";
import s from "./documents.module.css";

const LONG = 280;
/** The selected words when they lie inside this passage, else its opening, cut at a sentence or a word. */
function words(passage: Passage, selected: string): string {
  if (selected && findQuote(passage.text, selected)) return selected;
  const text = passage.text.replace(/^#{1,6}\s+.*\n+/, "").trim() || passage.text.trim();
  if (text.length <= LONG) return text;
  const head = text.slice(0, LONG);
  const stop = Math.max(head.lastIndexOf(". ") + 1, head.lastIndexOf("\n"));
  return (stop > 60 ? head.slice(0, stop) : head.slice(0, head.lastIndexOf(" "))).trim();
}

type Pick = (passage: Passage, how: "new" | "add") => void;
const Row = memo(function Row({ passage, flagged, open, query, onPick }: { passage: Passage; flagged: boolean; open: boolean; query: string; onPick: Pick }) {
  return (
    <li id={`passage-${passage.id}`} className={cx(s.passage, open && s.passageOpen)} tabIndex={-1}>
      <div className={s.locator}>
        <span className="num">{passage.locator}</span>
        {flagged && <Tag tone="warn">Speaks to software</Tag>}
      </div>
      <p className={s.text}>
        <PassageText text={passage.text} query={open ? query : undefined} />
      </p>
      <span className={s.passageActions}>
        <Button size="sm" aria-label={`Create a rule: ${passage.locator}`} onClick={() => onPick(passage, "new")}>
          Create a rule
        </Button>
        <Button size="sm" aria-label={`Add to a rule: ${passage.locator}`} onClick={() => onPick(passage, "add")}>
          Add to a rule
        </Button>
      </span>
    </li>
  );
});

function AddToRule({ cite, cards, onClose, onSaved }: { cite: Citation | null; cards: readonly RuleCard[]; onClose: () => void; onSaved: (c: RuleCard) => void }) {
  const save = useAction("library.save_card");
  const [quote, setQuote] = useState("");
  const [to, setTo] = useState<string | null>(null);
  useEffect(() => {
    setQuote(cite?.quote ?? "");
    setTo(null);
    save.clear();
  }, [cite]);
  const card = cards.find((c) => c.id === to);
  return (
    <Dialog
      open={cite !== null}
      onClose={onClose}
      title="Add a quote to a rule"
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            busy={save.busy}
            disabled={!card || !quote.trim()}
            onClick={async () => {
              if (!card || !cite) return;
              const done = await save.run({ ...card, evidence: [...card.evidence, { ...cite, quote: quote.trim() }] });
              if (done) onSaved(done);
            }}
          >
            Add the quote
          </Button>
        </>
      }
    >
      <div className={s.form}>
        <Field label="Rule" hint={card?.status === "approved" ? undefined : "Rules by other authors are listed too. Quote them only if they say the same thing."}>
          <Select
            value={to}
            onChange={setTo}
            placeholder="Choose a rule"
            options={group(cards)
              .all.filter((c) => c.status !== "superseded")
              .map((c) => ({ value: c.id, label: `${c.title} (${STATUS[c.status].toLowerCase()})` }))}
          />
        </Field>
        {card?.status === "approved" && (
          <p className={s.notice} role="note">
            This rule is approved. A new quote is a change, so it goes back to review{card.gates_proposals ? " and paper proposals stop until it is approved again" : ""}.
          </p>
        )}
        <Field label="Exact words" hint={`${cite?.locator}. Keep only the words that state the rule.`}>
          <TextArea rows={5} value={quote} onChange={setQuote} />
        </Field>
        {save.error && (
          <p className={s.failed} role="alert">
            The quote was not added. {errorText(save.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}

/** A document as it was stored, passage by passage, each with its address. */
export function Reader({
  id,
  passageId,
  query,
  cards,
  sourceTitle,
  onBack,
  onDeleted,
  onRule,
}: {
  id: string;
  passageId: string | null;
  query: string;
  cards: readonly RuleCard[];
  sourceTitle: (id: string) => string | undefined;
  onBack: () => void;
  onDeleted: () => void;
  onRule: (id: string) => void;
}) {
  const zone = useDisplayZone();
  const doc = useQuery("library.document", { id });
  const remove = useAction("library.delete_document");
  const [deleting, setDeleting] = useState(false);
  const [fresh, setFresh] = useState<RuleCard | null>(null);
  const [adding, setAdding] = useState<Citation | null>(null);
  const selected = useRef("");
  const title = useRef<HTMLHeadingElement>(null);
  const loaded = doc.data?.id === id;

  // A click on a button can clear the selection, so it is remembered while it exists.
  useEffect(() => {
    const keep = () => {
      const t = window.getSelection()?.toString().trim();
      if (t) selected.current = t;
    };
    document.addEventListener("selectionchange", keep);
    return () => document.removeEventListener("selectionchange", keep);
  }, []);
  useEffect(() => {
    if (!loaded) return;
    const el = passageId ? document.getElementById(`passage-${passageId}`) : null;
    if (el) {
      el.scrollIntoView({ block: "center" });
      el.focus({ preventScroll: true });
    } else title.current?.focus({ preventScroll: true });
  }, [loaded, id, passageId]);

  const flagged = useMemo(() => new Set(doc.data?.passages.filter((p) => doc.data?.warnings.some((w) => w.startsWith(`${p.locator}: `))).map((p) => p.id)), [doc.data]);
  const pick = useRef<Pick>(() => undefined);
  pick.current = (p, how) => {
    const d = doc.data as Document;
    const cite: Citation = { document_id: d.id, passage_id: p.id, locator: p.locator, quote: words(p, selected.current) };
    selected.current = "";
    if (how === "new") setFresh(blankCard(d.namespace, cite));
    else setAdding(cite);
  };
  const onPick = useMemo<Pick>(() => (p, how) => pick.current(p, how), []);

  const back = (
    <span className={s.back}>
      <Button variant="quiet" icon={<CaretLeft weight="light" size={16} />} onClick={onBack}>
        All documents
      </Button>
    </span>
  );
  if (doc.error && !doc.data)
    return (
      <div>
        {back}
        <div className={s.pad}>
          <ErrorState title="This document could not be read" detail={errorText(doc.error)} onRetry={doc.refetch} />
        </div>
      </div>
    );
  if (!doc.data)
    return (
      <div className={s.loading} aria-busy="true">
        <SkeletonLines lines={9} />
      </div>
    );
  const d = doc.data;
  const cites = cards.filter((c) => c.evidence.some((e) => e.document_id === d.id));
  return (
    <article className={s.reader} aria-label={d.title}>
      {back}
      <header className={s.readerHead}>
        <div>
          <h2 ref={title} tabIndex={-1}>
            {d.title}
          </h2>
          <p className={cx(s.muted, "num")}>
            {[d.namespace, d.file_name, plural(d.passages.length, "passage"), formatBytes(d.bytes), `imported ${formatDate(d.imported_at, zone)}`].join(", ")}
          </p>
          <p className={s.muted}>
            {d.source_id ? `Source: ${sourceTitle(d.source_id) ?? "no longer listed"}. ` : "No source is named. "}
            <span className="num" title={d.sha256}>
              Fingerprint {d.sha256.slice(0, 12)}
            </span>
          </p>
        </div>
        <Menu
          label="Document actions"
          trigger={<IconButton label="More" icon={<DotsThree weight="light" size={18} />} />}
          items={[{ label: "Delete this document", danger: true, onSelect: () => setDeleting(true) }]}
        />
      </header>
      {d.warnings.length > 0 && (
        <section className={s.warnings} aria-label="What was found in this text">
          <ul>
            {d.warnings.map((w) => (
              <li key={w}>{w}</li>
            ))}
          </ul>
        </section>
      )}
      {cites.length > 0 && (
        <p className={s.cited}>
          <span className={s.muted}>Quoted by</span>
          {cites.map((c) => (
            <button key={c.id} type="button" className={s.link} onClick={() => onRule(c.id)}>
              {c.title}
            </button>
          ))}
        </p>
      )}
      <p className={s.hint}>Select the words that state a rule, then choose “Create a rule” beside the passage. The quote and its place are filled in.</p>
      <ol className={s.passages}>
        {d.passages.map((p) => (
          <Row key={p.id} passage={p} flagged={flagged.has(p.id)} open={p.id === passageId} query={query} onPick={onPick} />
        ))}
      </ol>
      <EditCard
        card={fresh}
        cards={cards}
        onClose={() => setFresh(null)}
        onSaved={(c) => {
          setFresh(null);
          onRule(c.id);
        }}
      />
      <AddToRule
        cite={adding}
        cards={cards}
        onClose={() => setAdding(null)}
        onSaved={(c) => {
          setAdding(null);
          toast(`The quote is on “${c.title}”.`, "done", { label: "Open the rule", run: () => onRule(c.id) });
        }}
      />
      <ConfirmDialog
        open={deleting}
        danger
        busy={remove.busy}
        title={`Delete “${d.title}”?`}
        confirmLabel="Delete document"
        onClose={() => {
          setDeleting(false);
          remove.clear();
        }}
        onConfirm={async () => {
          if (!(await remove.run({ id: d.id }))) return;
          toast("The document is deleted.", "done");
          onDeleted();
        }}
      >
        <p>Its {plural(d.passages.length, "passage")} will no longer be found by search. Your own file is not touched.</p>
        {remove.error && (
          <p className={s.failed} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </article>
  );
}
