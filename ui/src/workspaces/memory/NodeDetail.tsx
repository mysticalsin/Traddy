import type { Graph, GraphNode, MemoryItem } from "@/api";
import { Button, EmptyState, Row, Tag } from "@/kit";
import { openWith } from "@/lib/handoff";
import { KIND, plainId } from "./kinds";
import s from "./memory.module.css";

/** The workspace where a node can be opened, when there is one. */
function opener(n: GraphNode, item: MemoryItem | undefined, onItem: (id: string) => void): { label: string; run: () => void } | null {
  const id = plainId(n);
  if (item) return { label: "Open item", run: () => onItem(item.id) };
  switch (n.kind) {
    case "source":
      return { label: "Open sources in the library", run: () => openWith("library", { tab: "sources" }) };
    case "document":
      return n.missing ? { label: "Import it in the library", run: () => openWith("library", { tab: "documents", action: "import" }) } : { label: "Open document", run: () => openWith("library", { tab: "documents", documentId: id }) };
    case "rule":
      return n.missing ? { label: "Open rule cards", run: () => openWith("library", { tab: "cards" }) } : { label: "Open rule card", run: () => openWith("library", { tab: "cards", cardId: id }) };
    case "strategy":
      return n.missing ? null : { label: "Open strategy", run: () => openWith("strategy", { strategyId: id }) };
    case "experiment":
      return { label: "Open experiment", run: () => openWith("backtest", { tab: "experiments", experimentId: id }) };
    case "instrument":
      return { label: "Open instruments", run: () => openWith("market", { tab: "instruments" }) };
    case "event":
      return { label: "Open measured impact", run: () => openWith("news", { tab: "impact", eventName: n.label }) };
    case "hypothesis":
      return { label: "Open beliefs", run: () => openWith("news", { tab: "beliefs" }) };
    default:
      return null;
  }
}

export function NodeDetail({
  node: n,
  graph,
  item,
  focused,
  onPick,
  onWalk,
  onItem,
}: {
  node: GraphNode | undefined;
  graph: Graph;
  item: MemoryItem | undefined;
  focused: boolean;
  onPick: (id: string) => void;
  onWalk: (n: GraphNode) => void;
  onItem: (id: string) => void;
}) {
  if (!n) {
    const missing = graph.nodes.filter((x) => x.missing);
    return (
      <div className={s.detail}>
        <EmptyState title="Pick something" reason="Its links and the way to open it appear here. On the map, the arrow keys walk between things and Enter picks one." />
        {missing.length > 0 && (
          <section>
            <h3 className={s.subhead}>Referred to, but not here</h3>
            <NodeList nodes={missing.slice(0, 12)} onPick={onPick} />
            {missing.length > 12 && <p className={s.note}>{missing.length - 12} more in the table view.</p>}
          </section>
        )}
      </div>
    );
  }
  const open = opener(n, item, onItem);
  const links = graph.links.flatMap((l) => {
    const other = graph.nodes.find((x) => x.id === (l.from === n.id ? l.to : l.to === n.id ? l.from : null));
    return other ? [{ other, label: l.label, out: l.from === n.id }] : [];
  });
  return (
    <div className={s.detail}>
      <div>
        <p className={s.note}>{KIND[n.kind]}</p>
        <h3 className={s.nodeName}>{n.label}</h3>
      </div>
      {n.missing && (
        <p className={s.warnText}>
          <Tag tone="warn">Missing</Tag> {n.detail || "It is referred to, but its contents are not here."}
        </p>
      )}
      {!n.missing && n.detail && n.detail !== n.label && <p>{n.detail}</p>}
      <Row gap={2} wrap>
        {!focused && (
          <Button variant="primary" onClick={() => onWalk(n)}>
            Walk from here
          </Button>
        )}
        {open && <Button onClick={open.run}>{open.label}</Button>}
        {item?.bank === "paper_trades" && item.source_ref && <Button onClick={() => openWith("journal", { tradeId: item.source_ref! })}>Open trade</Button>}
      </Row>
      <section>
        <h3 className={s.subhead}>{links.length === 0 ? "Nothing is linked to it" : links.length === 1 ? "1 link" : `${links.length} links`}</h3>
        <ul className={s.links}>
          {links.map((l, i) => (
            <li key={i}>
              <button type="button" onClick={() => onPick(l.other.id)}>
                <span className={s.note}>{l.out ? l.label : `${l.label}, from`}</span>
                <span className={s.linkName}>
                  {l.other.label}
                  {l.other.missing && <span className={s.warnText}> (missing)</span>}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

function NodeList({ nodes, onPick }: { nodes: readonly GraphNode[]; onPick: (id: string) => void }) {
  return (
    <ul className={s.links}>
      {nodes.map((x) => (
        <li key={x.id}>
          <button type="button" onClick={() => onPick(x.id)}>
            <span className={s.note}>{KIND[x.kind]}</span>
            <span className={s.linkName}>{x.label}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
