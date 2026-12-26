import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { DotsThree } from "@phosphor-icons/react/DotsThree";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { type DocumentSummary, type RuleCard, useAction } from "@/api";
import { Button, ConfirmDialog, errorText, IconButton, Menu, ProvenanceTag, Segmented, Timeline, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { useDisplayZone } from "@/shell/status";
import { Plate } from "../drawings/Plate";
import { scenesFor } from "../drawings/scenes";
import { group, isApproved, numbers, unlocks, VERDICT } from "../model";
import { EditCard } from "./EditCard";
import { Evidence } from "./Evidence";
import { Params } from "./Params";
import { type Act, SignBar } from "./SignBar";
import { StatusMark } from "./StatusMark";
import s from "./rules.module.css";

function Note({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className={s.note} aria-label={title}>
      <h3 className={s.subhead}>{title}</h3>
      {children}
    </section>
  );
}
const List = ({ items }: { items: readonly string[] }) => (
  <ul className={s.points}>
    {items.map((t) => (
      <li key={t}>{t}</li>
    ))}
  </ul>
);

export interface Walk {
  /** Ids still to look at when the review began. */
  ids: readonly string[];
  at: number;
  done: ReadonlySet<string>;
}

/** One rule on one page: what it says, how it looks, what supports it, what speaks against it, and who signed. */
export function ProofSheet({
  card,
  cards,
  documents,
  walk,
  onOpen,
  onBack,
  onDecided,
  onSkip,
  onDocument,
  onRead,
}: {
  card: RuleCard;
  cards: readonly RuleCard[];
  documents: DocumentSummary[] | undefined;
  walk: Walk | null;
  onOpen: (id: string) => void;
  onBack: () => void;
  onDecided: (card: RuleCard) => void;
  onSkip: () => void;
  onDocument: (documentId: string, passageId: string | null) => void;
  onRead: () => void;
}) {
  const zone = useDisplayZone();
  const g = useMemo(() => group(cards), [cards]);
  const [draft, setDraft] = useState<Record<string, number>>({});
  const [chosen, setChosen] = useState("");
  const [act, setAct] = useState<Act | null>(null);
  const [editing, setEditing] = useState<RuleCard | null>(null);
  const [deleting, setDeleting] = useState(false);
  const remove = useAction("library.delete_card");
  const title = useRef<HTMLHeadingElement>(null);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setDraft({});
    setChosen("");
    setAct(null);
    setEditing(null);
    root.current?.scrollIntoView({ block: "start" });
    title.current?.focus({ preventScroll: true });
    // A new rule starts at its top, with nothing left over from the one before.
  }, [card.id]);

  const scenes = useMemo(() => {
    // Numbers of the neighbouring rules shape the wave, this rule's own numbers come last and win.
    const all = { ...numbers(cards), ...numbers([card]), ...draft };
    return scenesFor(card.id, all);
  }, [card, cards, draft]);
  const scene = scenes.find((x) => x.key === chosen) ?? scenes[0];
  const at = g.all.findIndex((c) => c.id === card.id);
  const [before, after] = [g.all[at - 1], g.all[at + 1]];
  const changed = card.params.some((p) => draft[p.key] !== undefined && draft[p.key] !== p.value);
  const closed = card.status === "superseded";
  const begin = (a: Act) => () => !closed && !changed && setAct(a);

  useHotkeys([
    { combo: "a", label: "Approve the open rule", group: "Library", run: () => !isApproved(card) && begin("approve")() },
    { combo: "r", label: "Reject the open rule", group: "Library", run: () => card.status !== "rejected" && begin("reject")() },
    { combo: "v", label: "Add a review to the open rule", group: "Library", run: begin("review") },
    { combo: "e", label: "Edit the wording of the open rule", group: "Library", run: () => !closed && setEditing(card) },
    { combo: "[", label: "Previous rule", group: "Library", run: () => !walk && before && onOpen(before.id) },
    { combo: "]", label: "Next rule", group: "Library", run: () => !walk && after && onOpen(after.id) },
    { combo: "escape", label: "Back to all rules", group: "Library", run: onBack },
  ]);

  const support = (
    <>
      {card.interpretation && (
        <Note title="How it is read">
          <p>{card.interpretation}</p>
        </Note>
      )}
      <Note title="Quotes">
        <Evidence evidence={card.evidence} documents={documents} onOpen={onDocument} onRead={onRead} />
      </Note>
    </>
  );
  const rivals = card.contradicts.map((id) => cards.find((c) => c.id === id) ?? id);
  return (
    <div className={s.sheet} ref={root}>
      <div className={s.sheetBar}>
        <Button variant="quiet" icon={<CaretLeft weight="light" size={16} />} onClick={onBack}>
          {walk ? "Stop the review" : "All rules"}
        </Button>
        {walk ? (
          <ol className={s.walk} aria-label={`Rule ${walk.at + 1} of ${walk.ids.length} in this review`}>
            {walk.ids.map((id, i) => {
              const c = cards.find((x) => x.id === id);
              return (
                <li key={id} className={cx(s.walkStep, i === walk.at && s.walkNow)} aria-current={i === walk.at ? "step" : undefined} title={c?.title}>
                  {c && <StatusMark status={c.status} />}
                  <span>{c?.title}</span>
                </li>
              );
            })}
          </ol>
        ) : (
          <span className={cx(s.sheetPlace, "num")}>
            {at + 1} of {g.all.length}
            <IconButton
              size="sm"
              label={before ? `Previous: ${before.title}` : "This is the first rule"}
              shortcut="["
              disabled={!before}
              icon={<CaretLeft weight="light" size={16} />}
              onClick={() => before && onOpen(before.id)}
            />
            <IconButton
              size="sm"
              label={after ? `Next: ${after.title}` : "This is the last rule"}
              shortcut="]"
              disabled={!after}
              icon={<CaretRight weight="light" size={16} />}
              onClick={() => after && onOpen(after.id)}
            />
          </span>
        )}
        <span className={s.sheetActions}>
          {!closed && <Button onClick={() => setEditing(card)}>Edit the wording</Button>}
          {!card.gates_proposals && (
            <Menu
              label="More about this rule"
              trigger={<IconButton label="More" icon={<DotsThree weight="light" size={18} />} />}
              items={[{ label: "Delete this rule", danger: true, onSelect: () => setDeleting(true) }]}
            />
          )}
        </span>
      </div>

      <div className={s.sheetGrid}>
        <div className={s.sheetMain}>
          <header className={s.sheetHead}>
            <h2 ref={title} tabIndex={-1}>
              {card.title}
            </h2>
            <p>{card.statement}</p>
          </header>
          {!scene && support}
          {scene && (
            <section className={s.plate} aria-label="The rule on candles">
              <div className={s.plateBar}>
                {scenes.length > 1 ? (
                  <Segmented size="sm" label="Case" value={scene.key} onChange={setChosen} options={scenes.map((x) => ({ value: x.key, label: x.name }))} />
                ) : (
                  <span className={s.muted}>{scene.name}</span>
                )}
                <span className={s.plateFrom}>
                  <span className={s.muted}>{scene.candle}, drawn from the settings</span>
                  <ProvenanceTag kind="synthetic" />
                </span>
              </div>
              <Plate scene={scene} height={card.params.length > 0 ? 312 : 430} />
            </section>
          )}
          {card.params.length > 0 && !closed && <Params card={card} draft={draft} onDraft={setDraft} />}
        </div>

        <div className={s.sheetSide}>
          <Note title="What it unlocks">
            <p>{unlocks(card, g)}</p>
          </Note>
          {scene && support}
          {rivals.length > 0 && (
            <Note title="Contradicted by">
              <ul className={s.points}>
                {rivals.map((c) =>
                  typeof c === "string" ? (
                    <li key={c}>{c}, a card that is no longer here</li>
                  ) : (
                    <li key={c.id}>
                      <button type="button" className={s.link} onClick={() => onOpen(c.id)}>
                        {c.title}
                      </button>{" "}
                      <span className={s.muted}>({c.namespace})</span>: {c.statement}
                    </li>
                  ),
                )}
              </ul>
            </Note>
          )}
          <Note title="What is unclear">{card.ambiguities.length > 0 ? <List items={card.ambiguities} /> : <p className={s.muted}>Nothing is noted as unclear.</p>}</Note>
          {card.counterexamples.length > 0 && (
            <Note title="What does not count">
              <List items={card.counterexamples} />
            </Note>
          )}
          <Note title="Reviews">
            {card.reviews.length > 0 ? (
              <ul className={s.reviews}>
                {card.reviews.map((r) => (
                  <li key={r.reviewer}>
                    <strong className={r.verdict === "agree" ? undefined : s.warn}>
                      {r.reviewer} {VERDICT[r.verdict].toLowerCase()}
                    </strong>
                    <span className={cx(s.muted, "num")}>{formatDate(r.at, zone)}</span>
                    {r.note && <p>{r.note}</p>}
                  </li>
                ))}
              </ul>
            ) : (
              <p className={s.muted}>Nobody has reviewed version {card.version} yet. Two reviewers who agree are recommended before approval.</p>
            )}
          </Note>
          <Note title="History">
            <Timeline
              label="Versions of this rule"
              entries={[...card.history]
                .reverse()
                .map((h, i) => ({ id: `${h.version}.${h.at}.${i}`, time: formatDateTime(h.at, zone), title: `Version ${h.version}`, detail: h.change, current: i === 0 }))}
            />
          </Note>
          {card.tests.length > 0 && (
            <Note title="Automated tests">
              <List items={card.tests.map((t) => `${t[0]?.toUpperCase() ?? ""}${t.slice(1).replaceAll("_", " ")}`)} />
            </Note>
          )}
        </div>
      </div>

      <SignBar
        card={card}
        act={act}
        onAct={setAct}
        onDecided={onDecided}
        blocked={changed}
        next={walk ? { label: walk.at + 1 < walk.ids.length ? "Skip for now" : "Skip and finish", run: onSkip } : undefined}
      />

      <EditCard card={editing} cards={cards} onClose={() => setEditing(null)} onSaved={() => setEditing(null)} />
      <ConfirmDialog
        open={deleting}
        onClose={() => {
          setDeleting(false);
          remove.clear();
        }}
        busy={remove.busy}
        danger
        title={`Delete “${card.title}”?`}
        confirmLabel="Delete rule"
        onConfirm={async () => {
          if (!(await remove.run({ id: card.id }))) return;
          toast("The rule is deleted.", "done");
          onBack();
        }}
      >
        <p>The card, its reviews and its history are removed. The documents it quotes stay.</p>
        {remove.error && (
          <p className={s.failed} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </div>
  );
}
