import { useMemo, useState } from "react";
import { type GraphNode, useQuery } from "@/api";
import { GraphView } from "@/charts";
import { Button, type Column, DataTable, EmptyState, Panel, panelState, Panels, SearchInput, Segmented, Tag } from "@/kit";
import { useMedia } from "@/lib/hooks";
import { openWith } from "@/lib/handoff";
import { KIND, SHAPES, shapeOf } from "./kinds";
import s from "./memory.module.css";
import { NodeDetail } from "./NodeDetail";

/** The best connected come first. A map with more things than this is only a cloud; a table can hold them. */
const LIMIT = { map: 80, table: 1000 };

export interface Step {
  id: string;
  label: string;
}

/** How sources, rules, strategies, experiments, trades and ideas connect: as a map to walk, or as a table. */
export function Links({ trail, onTrail, selected, onSelect, onItem }: { trail: readonly Step[]; onTrail: (t: Step[]) => void; selected: string | null; onSelect: (id: string | null) => void; onItem: (id: string) => void }) {
  const focus = trail.at(-1) ?? null;
  // Trades, ideas and notes in the graph are memory items, and only the item knows which trade it came from.
  const items = useQuery("memory.list", { limit: 5000 });
  const narrow = useMedia("(max-width: 700px)");
  const [as, setAs] = useState<"map" | "table">("map");
  const graph = useQuery("memory.graph", { focus: focus?.id ?? null, limit: LIMIT[as] });
  const [find, setFind] = useState("");
  const g = graph.data;

  const drawn = useMemo(
    () =>
      g && {
        nodes: g.nodes.map((n) => ({ id: n.id, label: `${n.label.length > 34 ? `${n.label.slice(0, 33)}…` : n.label}${n.missing ? " (missing)" : ""}`, kind: shapeOf(n), detail: n.detail.length > 120 ? `${n.detail.slice(0, 119)}…` : n.detail })),
        links: g.links.map((l) => ({ source: l.from, target: l.to, label: l.label })),
      },
    [g],
  );
  const degree = useMemo(() => {
    const d = new Map<string, number>();
    for (const l of g?.links ?? []) for (const id of [l.from, l.to]) d.set(id, (d.get(id) ?? 0) + 1);
    return d;
  }, [g]);
  const columns: Column<GraphNode>[] = [
    { key: "name", header: "Name", width: 200, cell: (n) => n.label, value: (n) => n.label },
    { key: "kind", header: "Kind", width: 100, grow: 0, cell: (n) => KIND[n.kind], value: (n) => KIND[n.kind] },
    { key: "here", header: "State", width: 88, grow: 0, cell: (n) => (n.missing ? <Tag tone="warn">Missing</Tag> : "Here"), value: (n) => (n.missing ? 0 : 1) },
    { key: "links", header: "Links", numeric: true, width: 64, cell: (n) => degree.get(n.id) ?? 0, value: (n) => degree.get(n.id) ?? 0 },
  ];

  // The engine accepts a bare id as focus and answers with full ones.
  const byId = (id: string | null) => g?.nodes.find((n) => n.id === id) ?? g?.nodes.find((n) => id !== null && n.id.endsWith(`:${id}`));
  const node = byId(selected);
  const item = node && items.data?.find((i) => node.id.endsWith(`:${i.id}`));
  const missing = g?.nodes.filter((n) => n.missing).length ?? 0;
  const text = find.trim().toLowerCase();
  const rows = (g?.nodes ?? []).filter((n) => !text || `${n.label} ${KIND[n.kind]} ${n.detail}`.toLowerCase().includes(text));

  return (
    <Panels fill columns="minmax(0, 1fr) 336px">
      <Panel
        title={focus ? "Around one thing" : "Everything"}
        count={g?.nodes.length}
        actions={
          <>
            {as === "table" && <SearchInput label="Find in the table" placeholder="Find" value={find} onChange={setFind} />}
            <Segmented size="sm" label="Show as" value={as} onChange={setAs} options={[{ value: "map", label: "Map" }, { value: "table", label: "Table" }]} />
          </>
        }
        footer={
          g && g.nodes.length > 0 ? (
            <span>
              {missing > 0 ? `${missing} referred to but missing. ` : "Nothing is missing here. "}
              {g.truncated && `Only the ${g.nodes.length} best connected are shown. ${as === "map" ? "The table holds more. " : ""}Walk from one of them to see around it.`}
            </span>
          ) : undefined
        }
        state={panelState(graph, { failed: "The links could not be read", lines: 10 })}
      >
        {g && drawn && (
          <div className={s.graph}>
            {focus && (
              <nav aria-label="Path walked" className={s.trail}>
                <Button size="sm" variant="quiet" onClick={() => onTrail([])}>
                  Everything
                </Button>
                {trail.map((t, i) => (
                  <span key={i}>
                    <span aria-hidden>/</span>
                    {i === trail.length - 1 ? (
                      <b aria-current="location">{byId(t.id)?.label ?? t.label}</b>
                    ) : (
                      <Button size="sm" variant="quiet" onClick={() => onTrail(trail.slice(0, i + 1))}>
                        {t.label}
                      </Button>
                    )}
                  </span>
                ))}
              </nav>
            )}
            {g.nodes.length === 0 ? (
              focus ? (
                <EmptyState title="Nothing is linked to this" reason="It is not in the graph. It may have been deleted, or nothing refers to it yet." action={<Button onClick={() => onTrail([])}>Show everything</Button>} />
              ) : (
                <EmptyState
                  title="Nothing to connect yet"
                  reason="Sources, rule cards, strategies, experiments, trades and ideas appear here with the links between them."
                  action={<Button onClick={() => openWith("library", { tab: "cards" })}>Open the library</Button>}
                />
              )
            ) : as === "map" ? (
              <GraphView label="How things connect" hideTableButton height={narrow ? 360 : Math.max(420, Math.min(640, window.innerHeight - 330))} nodes={drawn.nodes} links={drawn.links} kinds={SHAPES} selected={node?.id ?? null} onSelect={onSelect} />
            ) : (
              <DataTable
                label="Things and their links"
                maxHeight={620}
                columns={columns}
                rows={rows}
                rowKey={(n) => n.id}
                selected={node?.id ?? null}
                onSelect={(n) => onSelect(n.id)}
                initialSort={{ key: "links", dir: "desc" }}
                empty={<EmptyState title="No match" reason="Use another word, or show everything." />}
              />
            )}
          </div>
        )}
      </Panel>
      <Panel title="Details" state={graph.loading ? { kind: "loading", lines: 4 } : null}>
        {g && g.nodes.length > 0 && <NodeDetail node={node} graph={g} item={item} focused={node !== undefined && node.id === byId(focus?.id ?? null)?.id} onPick={onSelect} onItem={onItem} onWalk={(n) => onTrail([...trail, { id: n.id, label: n.label }])} />}
      </Panel>
    </Panels>
  );
}
