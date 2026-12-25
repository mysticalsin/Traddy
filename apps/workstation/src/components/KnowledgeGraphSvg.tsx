import React from "react";

interface KgNode {
  id: string;
  node_type: string;
  label: string;
  namespace: string;
  verified: boolean;
}

interface KgEdge {
  from_id: string;
  to_id: string;
  relation: string;
}

export const KnowledgeGraphSvg: React.FC<{
  nodes: KgNode[];
  edges: KgEdge[];
}> = ({ nodes, edges }) => {
  // Deterministic layered horizontal layout by node_type column
  const colFor = (t: string) => {
    switch (t) {
      case "Instructor":
        return 0;
      case "Lesson":
      case "NewsEvent":
        return 1;
      case "Rule":
        return 2;
      case "Exception":
      case "StrategyVersion":
        return 3;
      default:
        return 4;
    }
  };

  const cols: Record<number, KgNode[]> = {};
  for (const n of nodes) {
    const c = colFor(n.node_type);
    cols[c] = cols[c] || [];
    cols[c]!.push(n);
  }

  const pos: Record<string, { x: number; y: number }> = {};
  for (const [colStr, list] of Object.entries(cols)) {
    const c = Number(colStr);
    list.forEach((n, idx) => {
      pos[n.id] = { x: 20 + c * 205, y: 26 + idx * 78 };
    });
  }

  const width = 1040;
  const maxRows = Math.max(1, ...Object.values(cols).map((l) => l.length));
  const height = Math.max(260, maxRows * 82 + 24);

  return (
    <div style={{ overflowX: "auto", border: "1px solid var(--border)", background: "var(--surface-subtle)" }}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Course Provenance Knowledge Graph">
        {edges.map((e, i) => {
          const a = pos[e.from_id];
          const b = pos[e.to_id];
          if (!a || !b) return null;
          const x1 = a.x + 168;
          const y1 = a.y + 24;
          const x2 = b.x;
          const y2 = b.y + 24;
          return (
            <g key={i}>
              <line x1={x1} y1={y1} x2={x2} y2={y2} stroke="var(--border-strong)" strokeWidth="1.2" />
              <text
                x={(x1 + x2) / 2}
                y={(y1 + y2) / 2 - 4}
                textAnchor="middle"
                fill="var(--muted)"
                fontSize="8.5"
                fontFamily="ui-monospace, monospace"
              >
                {e.relation}
              </text>
            </g>
          );
        })}
        {nodes.map((n) => {
          const p = pos[n.id];
          if (!p) return null;
          return (
            <g key={n.id} transform={`translate(${p.x}, ${p.y})`}>
              <rect
                width="168"
                height="50"
                rx="3"
                fill="var(--surface)"
                stroke={n.verified ? "var(--ink)" : "var(--warning)"}
                strokeWidth={n.verified ? "1.2" : "1"}
                strokeDasharray={n.verified ? undefined : "4 2"}
              />
              <text x="8" y="15" fill="var(--muted)" fontSize="8.5" fontFamily="ui-monospace, monospace">
                {n.node_type.toUpperCase()} · {n.namespace}
              </text>
              <text x="8" y="31" fill="var(--ink)" fontSize="10" fontWeight="500">
                {n.label.slice(0, 26)}
              </text>
              <text x="8" y="43" fill={n.verified ? "var(--positive)" : "var(--warning)"} fontSize="8.5" fontFamily="ui-monospace, monospace">
                {n.verified ? "VERIFIED SOURCE" : "PARTIAL / MISSING"}
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
};
