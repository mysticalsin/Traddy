import { ArrowDown } from "@phosphor-icons/react/ArrowDown";
import { ArrowUp } from "@phosphor-icons/react/ArrowUp";
import { BookOpen } from "@phosphor-icons/react/BookOpen";
import { useMemo, useState } from "react";
import type { Rule } from "@/api/types/Rule";
import { Button, Field, IconButton, Popover, SearchInput, Select, Tag, TextInput } from "@/kit";
import { openWith } from "@/lib/handoff";
import { editRule, useStudio } from "./context";
import s from "./Document.module.css";
import { copyOf, each, find, freshId, insertRule, kidsOf, opOf, parentOf, rehome, removeRule, update, withKids } from "./tree";
import { kindOf } from "./vocabulary";

const CARD_STATUS = { draft: "Draft card", in_review: "In review", approved: "Approved card", rejected: "Rejected card", superseded: "Superseded card" } as const;

/** What a rule carries besides its condition: where it comes from, a note, and its place in the document. */
export function RuleDetail({ rule, move, canMove }: { rule: Rule; move: (by: -1 | 1) => void; canMove: { up: boolean; down: boolean } }) {
  const { spec, edit, setOpen, reveal, cards } = useStudio();
  const root = spec.entry_when;
  const parent = parentOf(root, rule.id);
  const isGroup = opOf(rule) !== null;
  const card = cards?.find((c) => c.id === rule.cite);

  const homes = useMemo(() => {
    const out: Array<{ value: string; label: string }> = [];
    let n = 0;
    each(root, (r) => {
      if (!opOf(r) || find(rule, r.id)) return;
      out.push({ value: r.id, label: r === root ? "The main list" : `Group ${(n += 1)}: ${{ all: "all of", any: "at least one of", none: "none of" }[opOf(r)!]} ${kidsOf(r).length}` });
    });
    return out;
  }, [root, rule]);

  return (
    <div className={s.detail}>
      <p className={s.about}>{isGroup ? "A group counts as one condition in the list it stands in." : kindOf(rule.when)?.about}.</p>
      {!isGroup && (
        <div className={s.source}>
          {rule.cite ? (
            <>
              <span>
                Source: <strong>{card?.title ?? rule.cite}</strong>
              </span>
              {card ? <Tag tone={card.status === "approved" ? undefined : "warn"}>{CARD_STATUS[card.status]}</Tag> : cards && <Tag tone="warn">This card is not in the library</Tag>}
              {card && (
                <Button size="sm" variant="quiet" icon={<BookOpen size={14} />} onClick={() => openWith("library", { tab: "cards", cardId: card.id })}>
                  Open card
                </Button>
              )}
              <Button size="sm" variant="quiet" onClick={() => editRule(edit, rule.id, (r) => ({ ...r, cite: null }))}>
                Remove source
              </Button>
            </>
          ) : (
            <span className={s.quiet}>No source yet. Until a rule card stands behind it, this is an engineering hypothesis.</span>
          )}
          <CitePicker rule={rule} />
        </div>
      )}
      <div className={s.detailFields}>
        <Field label="Note" optional>
          <TextInput value={rule.note ?? ""} placeholder="Why this rule is here" onChange={(note) => editRule(edit, rule.id, (r) => ({ ...r, note: note || null }), `note:${rule.id}`)} />
        </Field>
        {homes.length > 1 && (
          <Field label="Part of">
            <Select
              value={parent?.id ?? null}
              options={homes}
              onChange={(to) => {
                edit((x) => ({ ...x, entry_when: rehome(x.entry_when, rule.id, to) }));
                reveal(rule.id);
              }}
            />
          </Field>
        )}
      </div>
      <div className={s.detailActions}>
        <IconButton size="sm" label="Move up" shortcut="alt+arrowup" icon={<ArrowUp size={14} />} disabled={!canMove.up} onClick={() => move(-1)} />
        <IconButton size="sm" label="Move down" shortcut="alt+arrowdown" icon={<ArrowDown size={14} />} disabled={!canMove.down} onClick={() => move(1)} />
        <Button
          size="sm"
          variant="quiet"
          onClick={() => {
            const copy = copyOf(root, rule);
            const at = parent ? kidsOf(parent).findIndex((k) => k.id === rule.id) + 1 : 0;
            if (parent) edit((x) => ({ ...x, entry_when: insertRule(x.entry_when, parent.id, copy, at) }));
            reveal(copy.id);
          }}
        >
          Duplicate
        </Button>
        {isGroup ? (
          <Button
            size="sm"
            variant="quiet"
            disabled={kidsOf(rule).length === 0}
            onClick={() => {
              if (!parent) return;
              const kids = kidsOf(parent).flatMap((k) => (k.id === rule.id ? kidsOf(rule) : [k]));
              edit((x) => ({ ...x, entry_when: update(x.entry_when, parent.id, (p) => withKids(p, kids)) }));
              setOpen(null);
            }}
          >
            Dissolve group
          </Button>
        ) : (
          <Button
            size="sm"
            variant="quiet"
            onClick={() => {
              const id = freshId(root, "any");
              edit((x) => ({ ...x, entry_when: update(x.entry_when, rule.id, (r) => ({ id, when: { type: "any", rules: [r] }, cite: null, note: null })) }));
              reveal(id);
            }}
          >
            Put in a new group
          </Button>
        )}
        <Button
          size="sm"
          variant="danger"
          onClick={() => {
            edit((x) => ({ ...x, entry_when: removeRule(x.entry_when, rule.id) }));
            setOpen(null);
            if (parent) reveal(parent.id);
          }}
        >
          {isGroup ? "Remove group" : "Remove rule"}
        </Button>
      </div>
    </div>
  );
}

function CitePicker({ rule }: { rule: Rule }) {
  const { cards, edit } = useStudio();
  const [query, setQuery] = useState("");
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  const hits = (cards ?? []).filter((c) => c.id !== rule.cite && terms.every((t) => `${c.title} ${c.statement} ${c.namespace}`.toLowerCase().includes(t)));
  if (cards?.length === 0)
    return (
      <Button size="sm" onClick={() => openWith("library", { tab: "cards" })}>
        Write a rule card
      </Button>
    );
  return (
    <Popover label="Cite a rule card" width={400} trigger={<Button size="sm">{rule.cite ? "Change source" : "Cite a rule card"}</Button>}>
      {(close) => (
        <div className={s.cards}>
          <SearchInput label="Search rule cards" placeholder="Search rule cards" value={query} onChange={setQuery} />
          <ul className={s.cardList}>
            {hits.map((c) => (
              <li key={c.id}>
                <button
                  type="button"
                  className={s.card}
                  onClick={() => {
                    editRule(edit, rule.id, (r) => ({ ...r, cite: c.id }));
                    close();
                  }}
                >
                  <span className={s.cardTitle}>{c.title}</span>
                  <span className={s.cardText}>{c.statement}</span>
                  <span className={s.cardText}>{CARD_STATUS[c.status]}</span>
                </button>
              </li>
            ))}
          </ul>
          {hits.length === 0 && <p className={s.quiet}>{cards ? "No rule card matches." : "The rule cards could not be read. Open the library to see why."}</p>}
        </div>
      )}
    </Popover>
  );
}
