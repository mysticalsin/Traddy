import { ArrowRight } from "@phosphor-icons/react/ArrowRight";
import { type ReactNode, useMemo, useState } from "react";
import { type Query, type RuleCard } from "@/api";
import { Button, EmptyState, ErrorState, errorText, SearchInput, SkeletonLines, StatusWord } from "@/kit";
import { cx } from "@/lib/cx";
import { openWith } from "@/lib/handoff";
import { Thumb } from "../drawings/Plate";
import { scenesFor } from "../drawings/scenes";
import { WavePlate } from "../drawings/WavePlate";
import { figure, group, type Groups, isApproved, isExact, numbers, plural, settles, waiting } from "../model";
import { StatusLabel } from "./StatusMark";
import s from "./rules.module.css";

const WORDS = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
const inWords = (n: number) => WORDS[n] ?? String(n);

function Opening({ g, onReview, onOpen }: { g: Groups; onReview: () => void; onOpen: (id: string) => void }) {
  const left = waiting(g).length;
  const all = g.required.length;
  const mirror = g.mirror;
  if (left === 0)
    return (
      <div className={s.opening}>
        <StatusWord
          size="md"
          word="All rules approved"
          reason={
            isApproved(mirror) || !mirror
              ? "A confirmed wave may lead to a paper proposal in both directions. Editing any of these rules sends it back to review and stops proposals again."
              : "A confirmed rising wave may lead to a paper proposal. Falling waves are tracked, but not proposed until the mirror rule is approved."
          }
        />
        <div className={s.openingActions}>
          <Button variant="primary" onClick={() => openWith("terminal", {})}>
            Open the terminal
          </Button>
          {mirror && !isApproved(mirror) && <Button onClick={() => onOpen(mirror.id)}>Review the mirror rule</Button>}
        </div>
      </div>
    );
  return (
    <div className={s.opening}>
      <StatusWord
        size="md"
        word={left === all ? "No rule approved" : `${inWords(left)} left to approve`}
        reason={`The engine follows every wave, but it may not propose a trade until a person has read and approved all ${inWords(all).toLowerCase()} definitions it works with. ${left === all ? "" : `${inWords(all - left)} of ${inWords(all).toLowerCase()} ${all - left === 1 ? "is" : "are"} approved.`}`}
      />
      <div className={s.openingActions}>
        <Button variant="primary" icon={<ArrowRight weight="light" size={16} />} onClick={onReview}>
          {left === 1 ? "Review the last rule" : `Review ${left === all ? `all ${inWords(all).toLowerCase()}` : `the ${inWords(left).toLowerCase()} left`}, one by one`}
        </Button>
      </div>
    </div>
  );
}

function RuleRow({
  card,
  n,
  all,
  onOpen,
  onActive,
}: {
  card: RuleCard;
  n?: number;
  all: readonly RuleCard[];
  onOpen: (id: string) => void;
  onActive: (id: string | null) => void;
}) {
  const scene = useMemo(() => scenesFor(card.id, numbers([...all.filter((c) => c.id !== card.id), card]))[0], [all, card]);
  const cited = card.evidence.filter(isExact).length;
  return (
    <li className={s.row} onPointerEnter={() => onActive(card.id)} onPointerLeave={() => onActive(null)} onFocus={() => onActive(card.id)} onBlur={() => onActive(null)}>
      <span className={cx(s.rowNumber, "num")} aria-hidden>
        {n}
      </span>
      <span className={s.rowDrawing}>{scene ? <Thumb scene={scene} width={128} height={48} /> : <q className={s.rowQuote}>{card.evidence[0]?.quote || card.statement}</q>}</span>
      <span className={s.rowMain}>
        <button type="button" className={s.rowTitle} onClick={() => onOpen(card.id)}>
          {card.title}
        </button>
        <span className={s.rowStatement}>{card.statement}</span>
      </span>
      <span className={s.rowSettles}>{settles(card) || card.namespace}</span>
      <span className={cx(s.rowFigures, "num")}>
        {card.params.map((p) => (
          <span key={p.key}>
            <span>{p.label}</span> {figure(p.value, p.unit)}
          </span>
        ))}
      </span>
      <span className={s.rowState}>
        <StatusLabel status={card.status} />
        <span className={s.rowNote}>
          {card.contradicts.length > 0 ? (
            <span className={s.warn}>{plural(card.contradicts.length, "contradiction")}</span>
          ) : cited > 0 ? (
            plural(cited, "exact quote")
          ) : (
            "No source quoted"
          )}
        </span>
      </span>
    </li>
  );
}

function Section({ title, note, children }: { title: string; note: ReactNode; children: ReactNode }) {
  return (
    <section className={s.section} aria-label={title}>
      <header className={s.sectionHead}>
        <h2>{title}</h2>
        <span>{note}</span>
      </header>
      {children}
    </section>
  );
}

/** Every rule card: first what the wave engine is waiting for, then the rest. */
export function RulesTab({ cards, onOpen, onReview, onRead }: { cards: Query<RuleCard[]>; onOpen: (id: string) => void; onReview: () => void; onRead: () => void }) {
  const [active, setActive] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  if (cards.error && !cards.data)
    return (
      <div className={s.pad}>
        <ErrorState title="The rule cards could not be read" detail={errorText(cards.error)} onRetry={cards.refetch} />
      </div>
    );
  if (!cards.data)
    return (
      <div className={s.loading} aria-busy="true">
        <SkeletonLines lines={8} />
      </div>
    );
  if (cards.data.length === 0)
    return (
      <EmptyState
        title="No rule cards"
        reason="The wave definitions are written when Traddy starts for the first time, and they are not here. Ask for them again, or restart Traddy."
        action={<Button onClick={cards.refetch}>Look again</Button>}
      />
    );
  const g = group(cards.data);
  const words = query.trim().toLowerCase();
  const others = g.others.filter((c) => `${c.title} ${c.statement} ${c.namespace}`.toLowerCase().includes(words));
  const row = (c: RuleCard, n?: number) => <RuleRow key={c.id} card={c} n={n} all={g.all} onOpen={onOpen} onActive={setActive} />;
  return (
    <div className={s.overview}>
      {g.required.length > 0 && (
        <div className={s.lead}>
          <Opening g={g} onReview={onReview} onOpen={onOpen} />
          <WavePlate rules={g.required} active={g.required.some((c) => c.id === active) ? active : null} height={252} />
        </div>
      )}
      {g.required.length > 0 && (
        <Section title="Needed before any paper proposal" note={`${g.required.filter(isApproved).length} of ${g.required.length} approved`}>
          <ol className={s.rows}>{g.required.map((c, i) => row(c, i + 1))}</ol>
        </Section>
      )}
      {g.mirror && (
        <Section title="Also needed for falling waves" note={isApproved(g.mirror) ? "Approved" : "Falling waves are tracked only"}>
          <ol className={s.rows}>{row(g.mirror, g.required.length + 1)}</ol>
        </Section>
      )}
      <Section
        title="Other rules"
        note={g.others.length > 8 ? <SearchInput label="Filter other rules" placeholder="Filter" value={query} onChange={setQuery} /> : "Nothing in the engine waits for these"}
      >
        <ul className={s.rows}>{others.map((c) => row(c))}</ul>
        <p className={s.sectionFoot}>
          {words && others.length === 0 ? "No rule matches. " : ""}To write a rule of your own, open a document, select the words that state it and choose “Create a rule”.{" "}
          <Button size="sm" variant="quiet" onClick={onRead}>
            Open documents
          </Button>
        </p>
      </Section>
    </div>
  );
}
