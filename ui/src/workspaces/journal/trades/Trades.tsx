import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { Columns } from "@phosphor-icons/react/Columns";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Trade } from "@/api/types/Trade";
import { Button, Checkbox, DataTable, Drawer, EmptyState, IconButton, Panel, Popover, Split } from "@/kit";
import { zoneName } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { Money, useJournal } from "../shared";
import { BulkBar } from "./BulkBar";
import { allColumns, DEFAULT_COLUMNS, pickColumn } from "./columns";
import { Detail } from "./Detail";
import { Picked } from "./picked";
import s from "./Trades.module.css";

const byClose = { key: "closed", dir: "desc" } as const;

export function Trades({ trades, selected, onSelect, empty }: { trades: Trade[]; selected: string | null; onSelect: (id: string | null) => void; empty: ReactNode }) {
  const { zone, instrument, playbooks, accounts, narrow, list } = useJournal();
  const [chosen, setChosen] = useStored<string[]>("journal:columns", DEFAULT_COLUMNS);
  const [ids, setIds] = useState<ReadonlySet<string>>(new Set());
  const table = useRef<HTMLDivElement>(null);

  const all = useMemo(() => allColumns({ zone, instrument, playbooks, accounts }), [zone, playbooks, accounts, instrument]);
  const columns = useMemo(() => [pickColumn, ...all.filter((c) => chosen.includes(c.key))], [all, chosen]);

  const toggle = useCallback((id: string) => {
    setIds((now) => {
      const next = new Set(now);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }, []);
  // Only what is on screen can be picked, so nobody deletes a trade that a filter hides.
  const picked = useMemo(() => trades.filter((t) => ids.has(t.id)), [trades, ids]);
  const boxes = useMemo(() => ({ ids, toggle }), [ids, toggle]);

  const trade = trades.find((t) => t.id === selected) ?? null;
  // On a wide screen the page beside the table is never blank. Not while a new list is on its way: it may hold the trade asked for.
  useEffect(() => {
    if (!narrow && !trade && !list.waiting && trades[0]) onSelect(trades[0].id);
  }, [narrow, trade, trades, list.waiting, onSelect]);

  const grid = () => table.current?.querySelector<HTMLElement>('[role="grid"]') ?? null;
  /** The table keeps its own order and its own cursor, so the row it points at is read back from it. */
  const follow = () =>
    requestAnimationFrame(() => {
      const row = document.getElementById(grid()?.getAttribute("aria-activedescendant") ?? "");
      const id = row?.querySelector<HTMLElement>("[data-trade]")?.dataset.trade;
      if (id) onSelect(id);
    });
  const step = (key: "ArrowDown" | "ArrowUp") => {
    const el = grid();
    if (!el) return;
    el.focus();
    requestAnimationFrame(() => el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true })));
  };
  useHotkeys([
    { combo: "j", label: "Next trade", group: "Journal", run: () => step("ArrowDown") },
    { combo: "k", label: "Previous trade", group: "Journal", run: () => step("ArrowUp") },
    { combo: "x", label: "Pick or drop this trade", group: "Journal", run: () => trade && toggle(trade.id) },
  ]);

  const total = trades.reduce((sum, t) => sum + t.net_micros, 0);
  const move = (
    <span className={s.move}>
      <IconButton size="sm" label="Previous trade" shortcut="k" icon={<CaretLeft weight="light" size={16} />} onClick={() => step("ArrowUp")} />
      <IconButton size="sm" label="Next trade" shortcut="j" icon={<CaretRight weight="light" size={16} />} onClick={() => step("ArrowDown")} />
    </span>
  );
  const drop = (id: string) => {
    setIds((now) => new Set([...now].filter((x) => x !== id)));
    onSelect(null);
  };

  const pane = (
    <div className={s.pane} ref={table} aria-busy={list.waiting || undefined}>
      {picked.length > 0 ? (
        <BulkBar picked={picked} shown={trades.length} onAll={() => setIds(new Set(trades.map((t) => t.id)))} onClear={() => setIds(new Set())} />
      ) : (
        <div className={s.tools}>
          <span className={s.dim}>
            Net <Money micros={total} />. Times in {zoneName(zone)}.
          </span>
          <Button size="sm" variant="quiet" disabled={trades.length === 0} onClick={() => setIds(new Set(trades.map((t) => t.id)))}>
            Pick all
          </Button>
          <Popover
            label="Columns"
            side="bottom-end"
            width={320}
            trigger={
              <Button size="sm" variant="quiet" icon={<Columns weight="light" size={15} />}>
                Columns
              </Button>
            }
          >
            <div className={s.columns}>
              {all.map((c) => (
                <Checkbox key={c.key} label={c.header} checked={chosen.includes(c.key)} onChange={(on) => setChosen(on ? [...chosen, c.key] : chosen.filter((k) => k !== c.key))} />
              ))}
            </div>
            <Button size="sm" onClick={() => setChosen(DEFAULT_COLUMNS)}>
              Reset columns
            </Button>
          </Popover>
        </div>
      )}
      <div
        className={s.table}
        onKeyUp={(e) => e.target === grid() && /^(Arrow|Page|Home|End)/.test(e.key) && follow()}
        onKeyDown={(e) => e.target === grid() && !e.nativeEvent.isTrusted && follow()}
      >
        <DataTable fill label="Trades" columns={columns} rows={trades} rowKey={(t) => t.id} selected={selected} onSelect={(t) => onSelect(t.id)} initialSort={byClose} empty={empty} />
      </div>
    </div>
  );

  return (
    <Picked value={boxes}>
      {narrow ? (
        <>
          {pane}
          <Drawer open={trade !== null} onClose={() => onSelect(null)} title={trade ? `Trade in ${instrument(trade.instrument_id)?.symbol ?? trade.instrument_id}` : "Trade"} width={520}>
            {trade && <Detail key={trade.id} trade={trade} move={move} onGone={() => drop(trade.id)} />}
          </Drawer>
        </>
      ) : (
        <Split id="journal-trades" label="trade list" initial={60} min={35} max={72}>
          {pane}
          {trade ? (
            <Panel flush>
              <Detail key={trade.id} trade={trade} move={move} onGone={() => drop(trade.id)} />
            </Panel>
          ) : (
            <Panel>
              <EmptyState title="No trade open" reason="Choose a trade in the list to read it here." />
            </Panel>
          )}
        </Split>
      )}
    </Picked>
  );
}
