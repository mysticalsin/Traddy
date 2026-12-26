import { type KeyboardEvent, useRef } from "react";
import type { Query } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import { TF_SHORT } from "@/desk/words";
import { Button, Panel, panelState, ProvenanceTag } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./market.module.css";
import { Verdict } from "./Verdict";
import { count, period } from "./words";

/** Every stored market. Up and down move through the list. */
export function DatasetList({ query, selected, zone, onSelect, onImport }: { query: Query<DatasetMeta[]>; selected?: string; zone: string; onSelect: (id: string) => void; onImport?: () => void }) {
  const list = useRef<HTMLUListElement>(null);
  const onKeyDown = (e: KeyboardEvent) => {
    const rows = [...(list.current?.querySelectorAll("button") ?? [])];
    const i = rows.indexOf(document.activeElement as HTMLButtonElement);
    const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: rows.length - 1 }[e.key];
    if (i < 0 || to === undefined || !rows[to]) return;
    e.preventDefault();
    rows[to].focus();
  };
  return (
    <Panel
      title="Stored markets"
      count={query.data?.length}
      flush
      state={panelState(query, {
        failed: "The stored markets could not be read",
        lines: 8,
        isEmpty: (d) => d.length === 0,
        empty: { title: "Nothing stored yet", reason: "Imported price files and generated markets are kept here, each with its source and quality.", action: onImport && <Button onClick={onImport}>Import a price file</Button> },
      })}
    >
      <ul ref={list} className={s.sets} onKeyDown={onKeyDown}>
        {query.data?.map((d) => (
          <li key={d.id}>
            <button type="button" className={cx(s.set, d.id === selected && s.setOn)} aria-current={d.id === selected || undefined} onClick={() => onSelect(d.id)}>
              <span className={s.setName}>{d.name}</span>
              <Verdict verdict={d.verdict} />
              <span className={cx(s.setLines, "num")}>
                <span className={s.setLine}>
                  {d.instrument_id} {TF_SHORT[d.base_tf]}, {count(d.bars, "bar")}
                </span>
                <span className={s.setLine}>{period(d, zone)}</span>
              </span>
              <ProvenanceTag kind={d.provenance} />
            </button>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
