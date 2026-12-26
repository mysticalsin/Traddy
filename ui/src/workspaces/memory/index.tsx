import { DownloadSimple } from "@phosphor-icons/react/DownloadSimple";
import { ArrowsClockwise } from "@phosphor-icons/react/ArrowsClockwise";
import { DotsThree } from "@phosphor-icons/react/DotsThree";
import { useCallback, useRef, useState } from "react";
import { type Bank, type TextFile, useAction, useQuery } from "@/api";
import { Button, errorText, ExportDialog, IconButton, Menu, Tabs, toast, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { isHidden } from "@/lib/session";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { AddItem } from "./AddItem";
import { Items } from "./Items";
import { plural } from "./labels";
import { Links, type Step } from "./Links";
import { Patterns } from "./Patterns";
import { Recall } from "./Recall";
import s from "./memory.module.css";

type Tab = "recall" | "items" | "patterns" | "graph";

export default function Memory() {
  const zone = useDisplayZone();
  const [tab, setTab] = useState<Tab>("recall");
  const stats = useQuery("memory.stats", {});
  const instruments = useQuery("instruments.list", {});
  const status = useQuery("system.status", {});
  const rebuild = useAction("memory.rebuild");
  const exported = useAction("memory.export", { quiet: true });
  const [bank, setBank] = useState<Bank | null>(null);
  const [itemId, setItemId] = useState<string | null>(null);
  const [trail, setTrail] = useState<Step[]>([]);
  const [nodeId, setNodeId] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [file, setFile] = useState<TextFile | null>(null);
  const question = useRef<HTMLInputElement>(null);

  const markets = instruments.data ?? [];
  const symbol = (id: string) => markets.find((i) => i.id === id)?.symbol ?? id;
  const active = status.data?.active_session;
  // A blind session hides its dates, so its clock is not offered.
  const clock = active && active.kind === "replay" && !isHidden(active) ? active.clock : null;

  const openItem = (id: string) => {
    setBank(null);
    setItemId(id);
    setTab("items");
  };
  const showInGraph = useCallback((id: string) => {
    setTrail([{ id, label: "This item" }]);
    setNodeId(id);
    setTab("graph");
  }, []);

  useHandoff("memory", (note) => {
    if (note.itemId) openItem(note.itemId);
    else if (note.focus) showInGraph(note.focus);
    else if (note.tab) setTab(note.tab);
  });

  const ask = () => {
    setTab("recall");
    // The field exists only once its tab is drawn.
    window.setTimeout(() => question.current?.focus(), 0);
  };
  const doRebuild = async () => {
    const r = await rebuild.run({});
    if (r) toast(`Search index rebuilt over ${plural(r.total, "item")}`, "done");
  };
  const doExport = async () => {
    const f = await exported.run({});
    if (f) setFile(f);
  };

  useHotkeys([
    { combo: "/", label: "Ask memory", group: "Memory", run: ask },
    { combo: "n", label: "Add an observation", group: "Memory", run: () => setAdding(true) },
  ]);
  useCommands("Memory", [
    { id: "memory-ask", label: "Ask memory", keywords: "recall search as of", combo: "/", run: ask },
    { id: "memory-add", label: "Add an observation", keywords: "note idea retain", combo: "n", run: () => setAdding(true) },
    { id: "memory-items", label: "Browse memory by bank", run: () => setTab("items") },
    { id: "memory-patterns", label: "Review open questions", keywords: "hypotheses reflect patterns", run: () => setTab("patterns") },
    { id: "memory-graph", label: "Open the graph", keywords: "links sources rules", run: () => setTab("graph") },
    { id: "memory-export", label: "Export memory", run: () => void doExport() },
    { id: "memory-rebuild", label: "Rebuild the search index", run: () => void doRebuild() },
  ]);

  const failure = rebuild.error ?? exported.error;
  return (
    <Workspace
      title="Memory"
      subtitle="What was seen, and when it was known"
      actions={
        <>
          <Button onClick={() => setAdding(true)}>Add an observation</Button>
          <Menu
            label="More for memory"
            trigger={<IconButton label="More for memory" busy={rebuild.busy || exported.busy} icon={<DotsThree weight="light" size={20} />} />}
            items={[
              { label: "Export every item", icon: <DownloadSimple weight="light" size={16} />, onSelect: () => void doExport() },
              { label: "Rebuild search index", icon: <ArrowsClockwise weight="light" size={16} />, onSelect: () => void doRebuild() },
            ]}
          />
        </>
      }
      toolbar={
        <Tabs
          label="Memory"
          value={tab}
          onChange={setTab}
          items={[
            { key: "recall", label: "Recall" },
            { key: "items", label: "Items", count: stats.data?.total },
            { key: "patterns", label: "Patterns", count: stats.data?.open_hypotheses },
            { key: "graph", label: "Graph" },
          ]}
        />
      }
    >
      {failure && (
        <p className={s.problemBar} role="alert">
          <strong>{rebuild.error ? "The index was not rebuilt." : "Memory was not exported."}</strong> {errorText(failure)}
        </p>
      )}
      {/* Recall stays mounted, so a question survives a look at another tab. */}
      <div className={s.recallHost} hidden={tab !== "recall"}>
        <Recall key={clock === null ? "none" : "clock"} zone={zone} instruments={markets} symbol={symbol} total={stats.data?.total} sessionClock={clock} onOpen={openItem} onAdd={() => setAdding(true)} input={question} />
      </div>
      {tab === "items" && (
        <Items
          stats={stats}
          zone={zone}
          symbol={symbol}
          bank={bank}
          onBank={(b) => {
            setBank(b);
            setItemId(null);
          }}
          selected={itemId}
          onSelect={setItemId}
          onAdd={() => setAdding(true)}
          onGraph={showInGraph}
        />
      )}
      {tab === "patterns" && <Patterns zone={zone} symbol={symbol} onGraph={showInGraph} />}
      {tab === "graph" && <Links trail={trail} onTrail={setTrail} selected={nodeId} onSelect={setNodeId} onItem={openItem} />}
      {adding && <AddItem open onClose={() => setAdding(false)} bank={bank} zone={zone} instruments={markets} onAdded={openItem} />}
      {file && <ExportDialog open onClose={() => setFile(null)} title="Export memory" filename={file.name} mime={file.mime} text={file.content} />}
    </Workspace>
  );
}
