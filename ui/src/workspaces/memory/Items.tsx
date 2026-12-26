import { useState } from "react";
import { type Bank, type MemoryItem, type MemoryStats, type Query, useAction, useQuery } from "@/api";
import { Button, type Column, ConfirmDialog, DataTable, errorText, KeyValue, Panel, panelState, Panels, Tag, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useMedia } from "@/lib/hooks";
import { ItemDetail } from "./ItemDetail";
import { BANKS, bankName, FILLED_FOR_YOU, fromTool, plural } from "./labels";
import s from "./memory.module.css";

const LIMIT = 1000;

export function Items({
  stats,
  zone,
  symbol,
  bank,
  onBank,
  selected,
  onSelect,
  onAdd,
  onGraph,
}: {
  stats: Query<MemoryStats>;
  zone: string;
  symbol: (id: string) => string;
  bank: Bank | null;
  onBank: (b: Bank | null) => void;
  selected: string | null;
  onSelect: (id: string | null) => void;
  onAdd: () => void;
  onGraph: (id: string) => void;
}) {
  const items = useQuery("memory.list", { bank, limit: LIMIT });
  const forget = useAction("memory.delete");
  const [asking, setAsking] = useState<{ item: MemoryItem } | { bank: Bank } | null>(null);
  const item = items.data?.find((i) => i.id === selected);
  const byHand = bank === null || !FILLED_FOR_YOU.includes(bank);
  const about = BANKS.find((b) => b.id === bank);
  const numbers = stats.data?.banks.find((b) => b.bank === bank);
  const total = bank === null ? stats.data?.total : numbers?.items;

  // The text matters most, so it gets the room; bank and market are also in the details.
  const tight = useMedia("(max-width: 1200px)");
  const columns: Column<MemoryItem>[] = [
    { key: "known", header: "Known since", width: tight ? 104 : 128, grow: 0, cell: (i) => <span className="num">{formatDate(i.known_at, zone)}</span>, value: (i) => i.known_at },
    ...(bank === null && !tight ? [{ key: "bank", header: "Bank", width: 124, grow: 0, cell: (i: MemoryItem) => bankName(i.bank), value: (i: MemoryItem) => bankName(i.bank) }] : []),
    { key: "text", header: "Item", width: 170, grow: 1, cell: (i) => (fromTool(i) ? <><Tag>From a tool</Tag> {i.text}</> : i.text) },
    ...(tight ? [] : [{ key: "market", header: "Market", width: 84, grow: 0, cell: (i: MemoryItem) => (i.instrument_id ? symbol(i.instrument_id) : "–"), value: (i: MemoryItem) => i.instrument_id ?? null }]),
    { key: "r", header: "Result", numeric: true, width: 76, cell: (i) => <span className={cx((i.outcome_r ?? 0) < 0 && s.loss)}>{formatR(i.outcome_r)}</span>, value: (i) => i.outcome_r ?? null },
  ];

  const close = () => {
    setAsking(null);
    forget.clear();
  };
  const confirm = async () => {
    if (!asking) return;
    const done = await forget.run("item" in asking ? { id: asking.item.id } : { bank: asking.bank });
    if (!done) return;
    if ("item" in asking) onSelect(null);
    toast("item" in asking ? "Forgotten" : `${bankName(asking.bank)} is empty`, "done");
    setAsking(null);
  };

  return (
    <Panels fill columns={tight ? "176px minmax(0, 1fr) 300px" : "216px minmax(0, 1fr) 336px"}>
      <Panel title="Banks" flush state={panelState(stats, { failed: "The banks could not be read", lines: 8 })}>
        <ul className={s.banks}>
          {[{ id: null, name: "All items" }, ...BANKS].map((b) => (
            <li key={b.id ?? "all"}>
              <button type="button" className={s.bank} aria-current={b.id === bank || undefined} onClick={() => onBank(b.id)}>
                {b.name}
                <span className="num">{(b.id === null ? stats.data?.total : stats.data?.banks.find((x) => x.bank === b.id)?.items) ?? 0}</span>
              </button>
            </li>
          ))}
        </ul>
      </Panel>
      <Panel
        title={bank === null ? "All items" : bankName(bank)}
        count={total}
        flush
        actions={
          bank !== null &&
          (numbers?.items ?? 0) > 0 && (
            <Button size="sm" variant="quiet" onClick={() => setAsking({ bank })}>
              Forget this bank
            </Button>
          )
        }
        footer={items.data && total !== undefined && total > items.data.length ? `Showing the newest ${items.data.length.toLocaleString("en-US")} of ${total.toLocaleString("en-US")}. Recall searches all of them.` : undefined}
        state={panelState(items, {
          failed: "The items could not be read",
          lines: 10,
          isEmpty: (d) => d.length === 0,
          empty: {
            title: bank === null ? "Memory is empty" : `Nothing in ${bankName(bank).toLowerCase()}`,
            reason:
              bank === "paper_trades"
                ? `${about?.holds} They arrive when a simulated trade closes, never by hand.`
                : byHand === false
                  ? `${about?.holds} They arrive from the library, never by hand.`
                  : `${about?.holds ?? "Paper trades, turned-down setups and your own notes are remembered here."} Nothing has been recorded yet.`,
            action:
              bank === "paper_trades" ? (
                <Button onClick={() => openWith("replay", { action: "new" })}>Start a replay</Button>
              ) : byHand ? (
                <Button onClick={onAdd}>Add an observation</Button>
              ) : (
                <Button onClick={() => openWith("library", { tab: bank === "approved_rules" ? "cards" : "documents" })}>Open the library</Button>
              ),
          },
        })}
      >
        {items.data && (
          <DataTable fill key={bank ?? "all"} label={bank === null ? "All items" : bankName(bank)} columns={columns} rows={items.data} rowKey={(i) => i.id} selected={selected} onSelect={(i) => onSelect(i.id)} initialSort={{ key: "known", dir: "desc" }} />
        )}
      </Panel>
      {item ? (
        <Panel
          title="Item"
          actions={
            <Button size="sm" variant="quiet" onClick={() => onSelect(null)}>
              Close
            </Button>
          }
        >
          <ItemDetail item={item} zone={zone} symbol={symbol} onGraph={onGraph} onForget={() => setAsking({ item })} />
        </Panel>
      ) : (
        <Panel title={bank === null ? "About memory" : "About this bank"}>
          <div className={s.detail}>
            {selected && items.data && <p className={s.warnText}>That item is no longer here, or is older than the newest {LIMIT.toLocaleString("en-US")}.</p>}
            <p>{about?.holds ?? "Banks stay apart, so an idea can never pass itself off as a rule. Pick an item to read all of it."}</p>
            {stats.data && (
              <KeyValue
                items={
                  numbers
                    ? [
                        { label: "Oldest", value: formatDateTime(numbers.oldest, zone) },
                        { label: "Newest", value: formatDateTime(numbers.newest, zone) },
                      ]
                    : [
                        { label: "Items", value: stats.data.total.toLocaleString("en-US") },
                        { label: "Open questions", value: stats.data.open_hypotheses.toLocaleString("en-US") },
                        { label: "Search index", value: stats.data.index_version },
                        { label: "Dimensions", value: String(stats.data.index_dimensions) },
                      ]
                }
              />
            )}
          </div>
        </Panel>
      )}
      <ConfirmDialog
        open={asking !== null}
        onClose={close}
        onConfirm={() => void confirm()}
        danger
        busy={forget.busy}
        title={asking && "bank" in asking ? `Forget everything in ${bankName(asking.bank).toLowerCase()}?` : "Forget this item?"}
        confirmLabel={asking && "bank" in asking ? `Forget ${plural(numbers?.items ?? 0, "item")}` : "Forget item"}
        cancelLabel="Keep"
      >
        <p>
          {asking && "bank" in asking
            ? "This cannot be undone. Trades, documents and rules themselves stay where they are. Export memory first if you may want it back."
            : "This cannot be undone. The trade or document it came from stays."}
        </p>
        {forget.error && (
          <p className={s.problem} role="alert">
            <strong>Not forgotten.</strong> {errorText(forget.error)}
          </p>
        )}
      </ConfirmDialog>
    </Panels>
  );
}
