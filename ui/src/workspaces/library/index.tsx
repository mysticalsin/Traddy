import { useCallback, useMemo, useRef, useState } from "react";
import { useQuery } from "@/api";
import { Button, Tabs, toast, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useCommands } from "@/shell/commands";
import { DocumentsTab, type DocView } from "./documents/DocumentsTab";
import { group, isApproved, plural, waiting } from "./model";
import { ProofSheet } from "./rules/ProofSheet";
import { RulesTab } from "./rules/RulesTab";
import { Unlocked } from "./rules/Unlocked";
import { CoverageTab } from "./sources/CoverageTab";
import { PackDialog } from "./sources/PackDialog";
import { SourcesTab } from "./sources/SourcesTab";

type Tab = "cards" | "documents" | "sources" | "coverage";
/** What the rules tab shows: the list, one proof sheet, a review that walks through several, or the moment it all counts. */
type RuleView = { kind: "list" } | { kind: "sheet"; id: string } | { kind: "walk"; ids: string[]; at: number; done: Set<string> } | { kind: "unlocked" };

export default function Library() {
  const [tab, setTab] = useState<Tab>("cards");
  const [rule, setRule] = useState<RuleView>({ kind: "list" });
  const [doc, setDoc] = useState<DocView>({ kind: "none" });
  const [query, setQuery] = useState("");
  const [source, setSource] = useState<string | null>(null);
  const [pack, setPack] = useState(false);
  const search = useRef<HTMLInputElement>(null);

  const cards = useQuery("library.cards", {});
  const documents = useQuery("library.documents", {});
  const sources = useQuery("library.sources", {});
  const all = useMemo(() => cards.data ?? [], [cards.data]);
  const g = useMemo(() => group(all), [all]);
  const left = waiting(g);

  const openRule = useCallback((id: string) => {
    setTab("cards");
    setRule({ kind: "sheet", id });
  }, []);
  const openDoc = useCallback((id: string, passageId: string | null = null) => {
    setTab("documents");
    setDoc({ kind: "read", id, passageId });
  }, []);
  const openImport = useCallback((sourceId?: string) => {
    setSource(null);
    setTab("documents");
    setDoc({ kind: "import", sourceId });
  }, []);
  const read = () => {
    setTab("documents");
    setDoc({ kind: "none" });
  };
  const review = () => {
    setTab("cards");
    const first = left[0];
    if (!first) return setRule({ kind: "list" });
    setRule({ kind: "walk", ids: left.map((c) => c.id), at: 0, done: new Set() });
  };
  const find = () => {
    setTab("documents");
    requestAnimationFrame(() => search.current?.focus());
  };

  useHandoff("library", (n) => {
    if (n.cardId) return openRule(n.cardId);
    if (n.documentId) return openDoc(n.documentId);
    if (n.action === "import") return openImport();
    if (n.tab) setTab(n.tab);
  });
  useHotkeys([
    { combo: "/", label: "Search all passages", group: "Library", run: find },
    { combo: "i", label: "Import text", group: "Library", run: () => openImport() },
  ]);
  useCommands("Library", [
    ...(left.length > 0
      ? [
          {
            id: "library-review",
            label: `Review the ${left.length === 1 ? "last rule" : `${left.length} rules`} waiting for approval`,
            keywords: "approve sign wave definitions",
            run: review,
          },
        ]
      : []),
    { id: "library-search", label: "Search all passages", keywords: "find quote document library", combo: "/", run: find },
    { id: "library-import", label: "Import text into the library", keywords: "document transcript markdown csv notes", combo: "i", run: () => openImport() },
    { id: "library-pack", label: "Load a specification pack", keywords: "folder import sources", run: () => setPack(true) },
    { id: "library-source", label: "Add a source", keywords: "course manual recording missing", run: () => (setTab("sources"), setSource("new")) },
    { id: "library-coverage", label: "Show what the library is missing", keywords: "coverage gaps", run: () => setTab("coverage") },
    ...g.all.map((c) => ({ id: `rule-${c.id}`, label: `Open the rule “${c.title}”`, keywords: c.namespace, run: () => openRule(c.id) })),
  ]);

  const step = (done?: string) => {
    if (rule.kind !== "walk") return;
    const seen = new Set(rule.done);
    if (done) seen.add(done);
    const at = rule.at + 1;
    if (at < rule.ids.length) return setRule({ ...rule, at, done: seen });
    setRule({ kind: "list" });
    toast(
      seen.size === 0 ? "The review is over. No rule was decided." : `The review is over. ${plural(seen.size, "rule")} decided, ${rule.ids.length - seen.size} skipped.`,
      "info",
    );
  };

  const openId = rule.kind === "sheet" ? rule.id : rule.kind === "walk" ? rule.ids[rule.at] : undefined;
  const card = openId ? all.find((c) => c.id === openId) : undefined;
  const backToList = () => setRule({ kind: "list" });

  return (
    <Workspace
      title="Library"
      subtitle="Nothing becomes a rule until a person approves it"
      actions={
        <>
          <Button onClick={() => setPack(true)}>Load a specification pack</Button>
          <Button onClick={() => openImport()}>Import text</Button>
        </>
      }
      toolbar={
        <Tabs
          label="Library"
          value={tab}
          onChange={(t) => {
            setTab(t);
            if (t === "cards" && tab === "cards") backToList();
          }}
          items={[
            { key: "cards", label: "Rules", count: cards.data?.length },
            { key: "documents", label: "Documents", count: documents.data?.length },
            { key: "sources", label: "Sources", count: sources.data?.length },
            { key: "coverage", label: "Coverage" },
          ]}
        />
      }
    >
      {tab === "cards" &&
        (rule.kind === "unlocked" ? (
          <Unlocked cards={all} onMirror={openRule} onBack={backToList} />
        ) : card ? (
          <ProofSheet
            card={card}
            cards={all}
            documents={documents.data}
            walk={rule.kind === "walk" ? rule : null}
            onOpen={openRule}
            onBack={backToList}
            onDecided={(done) => {
              const others = [...g.required, ...(g.mirror ? [g.mirror] : [])].filter((c) => c.id !== done.id);
              const ready = isApproved(done) && done.gates_proposals && g.required.every((c) => c.id === done.id || isApproved(c));
              if (ready && others.length > 0) return setRule({ kind: "unlocked" });
              step(done.id);
            }}
            onSkip={() => step()}
            onDocument={openDoc}
            onRead={read}
          />
        ) : (
          <RulesTab cards={cards} onOpen={openRule} onReview={review} onRead={read} />
        ))}
      {tab === "documents" && (
        <DocumentsTab
          documents={documents}
          cards={all}
          sources={sources.data ?? []}
          view={doc}
          onView={setDoc}
          query={query}
          onQuery={setQuery}
          searchRef={search}
          onRule={openRule}
          onPack={() => setPack(true)}
        />
      )}
      {tab === "sources" && (
        <SourcesTab
          sources={sources}
          documents={documents.data ?? []}
          open={source}
          onOpen={setSource}
          onImport={openImport}
          onDocument={(id) => (setSource(null), openDoc(id))}
          onPack={() => setPack(true)}
        />
      )}
      {tab === "coverage" && (
        <CoverageTab
          cards={all}
          sources={sources.data ?? []}
          documents={documents.data ?? []}
          onRule={openRule}
          onSource={(id) => {
            setTab("sources");
            setSource(id);
          }}
          onDocument={openDoc}
          onPack={() => setPack(true)}
        />
      )}
      <PackDialog
        open={pack}
        onClose={() => setPack(false)}
        onSources={() => {
          setPack(false);
          setTab("sources");
        }}
        onDocuments={() => {
          setPack(false);
          read();
        }}
      />
    </Workspace>
  );
}
