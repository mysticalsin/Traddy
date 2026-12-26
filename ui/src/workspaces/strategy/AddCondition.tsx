import { Plus } from "@phosphor-icons/react/Plus";
import { type KeyboardEvent, useId, useMemo, useState } from "react";
import type { Condition } from "@/api/types/Condition";
import { Button, Popover, SearchInput } from "@/kit";
import { cx } from "@/lib/cx";
import { insertRule, freshId } from "./tree";
import { useStudio } from "./context";
import s from "./AddCondition.module.css";
import { type Family, KINDS } from "./vocabulary";

interface Item {
  id: string;
  name: string;
  about: string;
  words: string;
  family: Family;
  make: () => Condition;
}

/** Adds a condition to a group, from a list that can be searched by name or by what a trader calls it. */
export function AddCondition({ groupId, label = "Add a condition", families, triggerId }: { groupId: string; label?: string; families?: readonly Family[]; triggerId?: string }) {
  return (
    <Popover
      label={label}
      width={400}
      trigger={
        <Button size="sm" variant="quiet" icon={<Plus size={14} />} id={triggerId}>
          {label}
        </Button>
      }
    >
      {(close) => <Picker groupId={groupId} families={families} close={close} />}
    </Popover>
  );
}

function Picker({ groupId, families, close }: { groupId: string; families?: readonly Family[]; close: () => void }) {
  const { spec, edit, reveal } = useStudio();
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const listId = useId();

  const all = useMemo<Item[]>(() => {
    const kinds: Item[] = Object.entries(KINDS).map(([id, k]) => ({ id, name: k.name, about: k.about, words: k.words, family: k.family, make: () => k.make(spec.base_tf) }));
    const groups: Item[] = [
      { id: "any", name: "At least one of", about: "A group that holds when any of its conditions holds", words: "or group either", family: "Groups", make: () => ({ type: "any", rules: [] }) },
      { id: "none", name: "None of", about: "A group that holds when none of its conditions holds", words: "not group never unless avoid", family: "Groups", make: () => ({ type: "not", rule: { id: "", when: { type: "any", rules: [] } } }) },
      { id: "all", name: "All of", about: "A group that holds when every condition in it holds", words: "and group together", family: "Groups", make: () => ({ type: "all", rules: [] }) },
    ];
    return [...kinds, ...groups].filter((k) => !families || families.includes(k.family));
  }, [spec.base_tf, families]);
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  const hits = all.filter((k) => terms.every((t) => `${k.name} ${k.about} ${k.words} ${k.family}`.toLowerCase().includes(t)));
  const active = Math.min(at, hits.length - 1);

  const add = (item: Item) => {
    const id = freshId(spec.entry_when, item.id.replaceAll("_", "-"));
    let when = item.make();
    if (when.type === "not") when = { type: "not", rule: { ...when.rule, id: `${id}-any`, cite: null, note: null } };
    edit((x) => ({ ...x, entry_when: insertRule(x.entry_when, groupId, { id, when, cite: null, note: null }) }));
    close();
    reveal(id);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const to = { ArrowDown: active + 1, ArrowUp: active - 1 }[e.key];
    if (to !== undefined) {
      e.preventDefault();
      setAt((to + hits.length) % Math.max(1, hits.length));
      document.getElementById(`${listId}-${(to + hits.length) % Math.max(1, hits.length)}`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && hits[active] && e.target instanceof HTMLInputElement) {
      e.preventDefault();
      add(hits[active]);
    }
  };

  return (
    <div className={s.root} onKeyDown={onKeyDown}>
      <SearchInput
        label="Search conditions"
        placeholder="Try trend, rejection or news"
        value={query}
        onChange={(q) => {
          setQuery(q);
          setAt(0);
        }}
      />
      <p className="visually-hidden" role="status">
        {hits.length === 0 ? "No condition matches" : `${hits.length} conditions. ${hits[active]?.name} is chosen; Enter adds it.`}
      </p>
      <div className={s.list}>
        {hits.map((k, i) => (
          <div key={k.id}>
            {k.family !== hits[i - 1]?.family && <h4 className={s.family}>{k.family}</h4>}
            <button type="button" tabIndex={-1} id={`${listId}-${i}`} className={cx(s.item, i === active && s.active)} onClick={() => add(k)} onPointerMove={() => i !== at && setAt(i)}>
              <span className={s.name}>{k.name}</span>
              <span className={s.about}>{k.about}</span>
            </button>
          </div>
        ))}
        {hits.length === 0 && <p className={s.none}>No condition matches “{query}”. A strategy can only use conditions the engine can check.</p>}
      </div>
    </div>
  );
}
