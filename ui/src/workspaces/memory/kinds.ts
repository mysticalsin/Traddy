import type { GraphNode, NodeKind } from "@/api";

export const KIND: Record<NodeKind, string> = {
  instructor: "Author",
  source: "Source",
  document: "Document",
  rule: "Rule",
  strategy: "Strategy",
  experiment: "Experiment",
  instrument: "Market",
  event: "News event",
  memory: "Memory",
  trade: "Trade",
  hypothesis: "Idea",
};

/** The chart has eight shapes, so related kinds share one. What is missing gets a shape of its own. */
export const SHAPES = [
  { id: "origin", label: "Author, source or document" },
  { id: "rule", label: "Rule" },
  { id: "strategy", label: "Strategy" },
  { id: "experiment", label: "Experiment" },
  { id: "trade", label: "Trade" },
  { id: "hypothesis", label: "Idea" },
  { id: "missing", label: "Missing" },
  { id: "context", label: "Market, event or note" },
];

export function shapeOf(n: GraphNode): string {
  if (n.missing) return "missing";
  if (n.kind === "instructor" || n.kind === "source" || n.kind === "document") return "origin";
  return SHAPES.some((s) => s.id === n.kind) ? n.kind : "context";
}

/** Node ids are "kind:id". */
export const plainId = (n: GraphNode): string => n.id.slice(n.id.indexOf(":") + 1);
