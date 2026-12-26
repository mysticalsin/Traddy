import { useMemo, useState } from "react";
import { type DocumentSummary, type Query, type Source } from "@/api";
import { Button, type Column, DataTable, EmptyState, ErrorState, errorText, Row, Segmented, SkeletonLines, Tag } from "@/kit";
import { useWidth } from "../drawings/Plate";
import { absent, plural, SOURCE_STATUS, sourceIsHere } from "../model";
import { blankSource, SourceDrawer } from "./SourceDrawer";
import s from "./sources.module.css";

type Which = "all" | "absent" | "here";
interface Line {
  source: Source;
  here: boolean;
  documents: number;
}
const COLUMNS: Column<Line>[] = [
  { key: "title", header: "Source", width: 220, grow: 2, cell: (l) => l.source.title, value: (l) => l.source.title },
  { key: "namespace", header: "Author", width: 130, cell: (l) => l.source.namespace, value: (l) => l.source.namespace },
  { key: "kind", header: "Kind", width: 90, grow: 0, cell: (l) => l.source.kind, value: (l) => l.source.kind },
  {
    key: "status",
    header: "Status",
    width: 140,
    grow: 0,
    cell: (l) => (l.here ? "Imported" : <Tag tone="warn">{l.source.status === "imported" ? "No document" : SOURCE_STATUS[l.source.status]}</Tag>),
    value: (l) => (l.here ? "imported" : l.source.status),
  },
  { key: "documents", header: "Documents", numeric: true, width: 96, cell: (l) => l.documents, value: (l) => l.documents },
  { key: "todo", header: "What is absent, and what to do", width: 320, grow: 3, cell: (l) => absent(l.source, l.here) },
];

/** On a narrow screen the drawer tells the rest. */
const NARROW = COLUMNS.filter((c) => c.key === "title" || c.key === "status").map((c) => (c.key === "title" ? { ...c, width: 150 } : c));

/** Every source that is known to exist, above all the ones that are not here. */
export function SourcesTab({
  sources,
  documents,
  open,
  onOpen,
  onImport,
  onDocument,
  onPack,
}: {
  sources: Query<Source[]>;
  documents: readonly DocumentSummary[];
  open: string | null;
  onOpen: (id: string | null) => void;
  onImport: (sourceId: string) => void;
  onDocument: (id: string) => void;
  onPack: () => void;
}) {
  const [box, width] = useWidth();
  const [which, setWhich] = useState<Which>("all");
  const lines = useMemo<Line[]>(
    () =>
      (sources.data ?? []).map((x) => ({
        source: x,
        here: sourceIsHere(x, documents),
        documents: documents.filter((d) => d.source_id === x.id || x.document_ids.includes(d.id)).length,
      })),
    [sources.data, documents],
  );
  const fresh = useMemo(blankSource, []);
  const gone = lines.filter((l) => !l.here).length;
  const shown = lines.filter((l) => which === "all" || l.here === (which === "here"));
  const names = [...new Set(lines.map((l) => l.source.namespace))].sort();
  const selected = open === "new" ? fresh : (sources.data?.find((x) => x.id === open) ?? null);
  const drawer = <SourceDrawer source={selected} documents={documents} namespaces={names} onClose={() => onOpen(null)} onImport={onImport} onDocument={onDocument} />;

  if (sources.error && !sources.data)
    return (
      <div className={s.pad}>
        <ErrorState title="The sources could not be read" detail={errorText(sources.error)} onRetry={sources.refetch} />
      </div>
    );
  if (!sources.data)
    return (
      <div className={s.pad} aria-busy="true">
        <SkeletonLines lines={7} />
      </div>
    );
  if (lines.length === 0)
    return (
      <div className={s.pad}>
        <EmptyState
          title="No sources listed"
          reason="List every course, manual and recording you learned from, also the ones you no longer have. What is missing has to be visible before anything can be called complete."
          action={
            <>
              <Button variant="primary" onClick={() => onOpen("new")}>
                Add a source
              </Button>
              <Button onClick={onPack}>Load a specification pack</Button>
            </>
          }
        />
        {drawer}
      </div>
    );
  return (
    <div className={s.fill}>
      <div className={s.bar}>
        <p className={s.sum}>
          {gone === 0 ? "Every listed source is here." : <strong>{`${plural(gone, "source")} of ${lines.length} ${gone === 1 ? "is" : "are"} not here.`}</strong>}
        </p>
        <Row gap={2} wrap>
          <Segmented
            size="sm"
            label="Show"
            value={which}
            onChange={setWhich}
            options={[
              { value: "all", label: "All" },
              { value: "absent", label: "Not here" },
              { value: "here", label: "Here" },
            ]}
          />
          <Button onClick={() => onOpen("new")}>Add a source</Button>
        </Row>
      </div>
      <div className={s.table} ref={box}>
        <DataTable
          fill
          label="Sources"
          columns={width > 0 && width < 640 ? NARROW : COLUMNS}
          rows={shown}
          rowKey={(l) => l.source.id}
          selected={open}
          onSelect={(l) => onOpen(l.source.id)}
          initialSort={{ key: "status", dir: "desc" }}
          empty={
            <EmptyState
              title={which === "here" ? "No source is here yet" : "Nothing is absent"}
              reason={which === "here" ? "The list holds only sources whose text has not been imported." : "The text of every listed source has been imported."}
              action={<Button onClick={() => setWhich("all")}>Show all sources</Button>}
            />
          }
        />
      </div>
      {drawer}
    </div>
  );
}
