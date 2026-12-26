import { DownloadSimple } from "@phosphor-icons/react/DownloadSimple";
import { FileArrowUp } from "@phosphor-icons/react/FileArrowUp";
import { X } from "@phosphor-icons/react/X";
import { useCallback, useMemo, useRef, useState } from "react";
import { useQuery } from "@/api";
import { Button, EmptyState, ExportDialog, Panel, panelState, Tabs, toast, Workspace } from "@/kit";
import { openWith, useHandoff } from "@/lib/handoff";
import { useNow } from "@/lib/hooks";
import { useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { Coach } from "./Coach";
import { tradesCsv } from "./export";
import { FilterBar } from "./FilterBar";
import { ImportDialog } from "./ImportDialog";
import s from "./index.module.css";
import { EVERYTHING, isFiltered, toFilter, tradingDate, type View } from "./model";
import { Overview } from "./overview/Overview";
import { Playbooks } from "./Playbooks";
import { type JournalApi, JournalProvider, useKept, useWidth } from "./shared";
import { Trades } from "./trades/Trades";
import { trades as tradesWord } from "./words";

type Tab = "report" | "trades" | "coach" | "playbooks";
const TABS = [
  { key: "report", label: "Overview" },
  { key: "trades", label: "Trades" },
  { key: "coach", label: "Coach" },
  { key: "playbooks", label: "Playbooks" },
] as const;

export default function Journal() {
  const [tab, setTab] = useStored<Tab>("journal:tab", "report");
  const [stored, store] = useStored<View>("journal:filter", EVERYTHING);
  // A filter saved by an older version may lack a field.
  const view = useMemo(() => ({ ...EVERYTHING, ...stored }), [stored]);
  const [focus, setFocus] = useState<{ title: string; ids: ReadonlySet<string> } | null>(null);
  const [tradeId, setTradeId] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [drafting, setDrafting] = useState(0);
  const search = useRef<HTMLInputElement>(null);
  const [frame, width] = useWidth<HTMLDivElement>();
  const zone = useDisplayZone();
  const today = tradingDate(useNow(60_000));

  const filter = useMemo(() => toFilter(view, today), [view, today]);
  const list = useKept(useQuery("journal.list", filter));
  const playbooks = useQuery("journal.playbooks", {});
  const instruments = useQuery("instruments.list", {});
  const accounts = useQuery("accounts.list", {});

  const setView = useCallback((patch: Partial<View>) => store({ ...view, ...patch }), [store, view]);
  const clearView = useCallback(() => store(EVERYTHING), [store]);
  const showTrades = useCallback(
    (patch?: Partial<View>) => {
      if (patch) setView(patch);
      setFocus(null);
      setTab("trades");
    },
    [setView, setTab],
  );

  // Kept the same between renders, so the trade table does not redraw thousands of cells for nothing.
  const known = instruments.data;
  const instrument = useCallback((id: string) => known?.find((i) => i.id === id), [known]);
  const books = useMemo(() => playbooks.data ?? [], [playbooks.data]);
  const people = useMemo(() => accounts.data ?? [], [accounts.data]);

  const api: JournalApi = {
    view,
    setView,
    clearView,
    filter,
    list,
    playbooks: books,
    accounts: people,
    instrument,
    zone,
    today,
    narrow: (width ?? 1200) <= 860,
    openTrade: (id) => {
      setFocus(null);
      setTradeId(id);
      setTab("trades");
    },
    showTrades,
    showOnly: (title, ids) => {
      setFocus({ title, ids: new Set(ids) });
      setTradeId(null);
      setTab("trades");
    },
    startImport: () => setImporting(true),
  };

  useHandoff("journal", (note) => {
    if (note.tab) setTab(note.tab);
    if (note.tradeId) {
      // The trade must be in the list, whatever the filter was.
      clearView();
      api.openTrade(note.tradeId);
    }
    if (note.action === "import") setImporting(true);
  });

  const shown = useMemo(() => {
    const all = list.data?.trades ?? [];
    return tab === "trades" && focus ? all.filter((t) => focus.ids.has(t.id)) : all;
  }, [list.data, tab, focus]);

  const startExport = () => (shown.length > 0 ? setExporting(true) : toast("There are no trades to export with these filters.", "info"));
  useCommands("Journal", [
    ...TABS.map((t) => ({ id: `tab-${t.key}`, label: `Show journal ${t.label.toLowerCase()}`, run: () => setTab(t.key) })),
    { id: "unreviewed", label: "Show trades without a review", keywords: "todo open", run: () => showTrades({ ...EVERYTHING, review: "open" }) },
    { id: "import", label: "Import a broker statement", keywords: "csv metatrader tradingview", run: () => setImporting(true) },
    { id: "export", label: "Export these trades as CSV", run: startExport },
    { id: "playbook", label: "Write a new playbook", run: () => (setTab("playbooks"), setDrafting((n) => n + 1)) },
    { id: "clear", label: "Clear journal filters", run: clearView },
  ]);
  useHotkeys([{ combo: "/", label: "Search trades", group: "Journal", run: () => search.current?.focus() }]);

  const empty = list.data !== undefined && list.data.total === 0;
  const csv = useMemo(() => (exporting ? tradesCsv(shown, books) : ""), [exporting, shown, books]);

  const noMatch = (
    <EmptyState
      title="No trade matches these filters"
      reason={`The journal holds ${tradesWord(list.data?.total ?? 0)}. Remove a filter to see more of them.`}
      action={
        <Button
          variant="primary"
          onClick={() => {
            clearView();
            setFocus(null);
          }}
        >
          {isFiltered(view) ? "Clear filters" : "Show every trade"}
        </Button>
      }
    />
  );

  return (
    <JournalProvider value={api}>
      <div ref={frame} className={s.frame}>
        <Workspace
          title="Journal"
          subtitle="Every trade, and what it taught"
          actions={
            <>
              <Button icon={<FileArrowUp weight="light" size={16} />} onClick={() => setImporting(true)}>
                Import statement
              </Button>
              <Button icon={<DownloadSimple weight="light" size={16} />} disabled={shown.length === 0} onClick={startExport}>
                Export trades
              </Button>
            </>
          }
          toolbar={
            <>
              <div className={s.tabs}>
                <Tabs label="Journal" value={tab} onChange={setTab} items={TABS} />
                {list.data && !empty && (
                  <span className={s.count} role="status">
                    <b className="num">{shown.length.toLocaleString("en-US")}</b> of {list.data.total.toLocaleString("en-US")}
                    <span className={s.unit}> {list.data.total === 1 ? "trade" : "trades"}</span>
                  </span>
                )}
              </div>
              {!empty && (
                <FilterBar
                  search={search}
                  extra={
                    tab === "trades" &&
                    focus && (
                      <span className={s.focus}>
                        <span>Coach: {focus.title}</span>
                        <button type="button" aria-label="Show trades beyond this finding" onClick={() => setFocus(null)}>
                          <X weight="light" size={13} aria-hidden />
                        </button>
                      </span>
                    )
                  }
                />
              )}
            </>
          }
        >
          <div className={s.body} role="tabpanel" aria-label={TABS.find((t) => t.key === tab)?.label} aria-busy={list.waiting || undefined}>
            {tab === "playbooks" ? (
              <Playbooks query={playbooks} draft={drafting} />
            ) : list.data === undefined ? (
              <Panel state={panelState(list, { failed: "The journal could not be read", lines: 8 })} />
            ) : empty ? (
              <div className={s.start}>
                <EmptyState
                  title="No trades yet"
                  reason="A trade is written down here by itself when a paper or replay position closes, with its plan, its cost and the state of the market. Trades you made elsewhere can come from a broker statement."
                  action={
                    <>
                      <Button variant="primary" onClick={() => openWith("replay", { tab: "sessions", action: "new" })}>
                        Start a replay
                      </Button>
                      <Button onClick={() => setImporting(true)}>Import a statement</Button>
                    </>
                  }
                />
              </div>
            ) : shown.length === 0 && tab !== "trades" ? (
              <div className={s.start}>
                {noMatch}
              </div>
            ) : tab === "report" ? (
              <Overview />
            ) : tab === "coach" ? (
              <Coach />
            ) : (
              <Trades trades={shown} selected={tradeId} onSelect={setTradeId} empty={noMatch} />
            )}
          </div>
        </Workspace>
      </div>
      <ImportDialog open={importing} onClose={() => setImporting(false)} />
      <ExportDialog open={exporting} onClose={() => setExporting(false)} title={`Export ${tradesWord(shown.length)}`} filename="traddy-trades.csv" mime="text/csv" text={csv} />
    </JournalProvider>
  );
}
