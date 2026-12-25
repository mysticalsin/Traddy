import React from "react";

export interface KgNode {
  id: string;
  node_type: string;
  label: string;
  namespace: string;
  verified: boolean;
}

export interface KgEdge {
  from_id: string;
  to_id: string;
  relation: string;
}

export function wrapLabel(text: string, maxChars = 25): [string, string | null] {
  if (text.length <= maxChars) return [text, null];
  const words = text.split(/\s+/);
  let line1 = "";
  let line2 = "";
  for (const w of words) {
    if ((line1 ? `${line1} ${w}` : w).length <= maxChars) {
      line1 = line1 ? `${line1} ${w}` : w;
    } else {
      line2 = line2 ? `${line2} ${w}` : w;
    }
  }
  if (!line1) {
    return [text.slice(0, maxChars), text.slice(maxChars, maxChars * 2)];
  }
  if (line2.length > maxChars) {
    line2 = `${line2.slice(0, maxChars - 1)}…`;
  }
  return [line1, line2 || null];
}

function evalCubic(t: number, p0: number, p1: number, p2: number, p3: number): number {
  const u = 1 - t;
  return u * u * u * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t * p3;
}

export interface KgEdgeGeom {
  key: number;
  pathD: string;
  relLabel: string;
  lx: number;
  ly: number;
  pillW: number;
  pillH: number;
}

export function computeKnowledgeGraphLayout(nodes: KgNode[], edges: KgEdge[]) {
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

  const NODE_W = 190;
  const NODE_H = 66;
  const COL_PITCH = 308;
  const CHANNEL_W = COL_PITCH - NODE_W; // 118 SVG units -> >= 21 units whitespace on both sides of 76-unit pills
  const ROW_PITCH = 92;
  const PAD_X = 18;
  const PAD_Y = 24;

  const pos: Record<string, { x: number; y: number; col: number }> = {};
  for (const [colStr, list] of Object.entries(cols)) {
    const c = Number(colStr);
    list.forEach((n, idx) => {
      pos[n.id] = { x: PAD_X + c * COL_PITCH, y: PAD_Y + idx * ROW_PITCH, col: c };
    });
  }

  const colCount = Math.max(4, ...Object.keys(cols).map((k) => Number(k) + 1));
  const width = PAD_X * 2 + (colCount - 1) * COL_PITCH + NODE_W;
  const maxRows = Math.max(1, ...Object.values(cols).map((l) => l.length));
  const height = Math.max(320, PAD_Y * 2 + (maxRows - 1) * ROW_PITCH + NODE_H + 16);

  // Place edge relation pills with deterministic collision avoidance strictly centered in open inter-column channels
  const placedPills: Array<{ x: number; y: number; w: number; h: number }> = [];
  const edgeGeoms: KgEdgeGeom[] = edges
    .map((e, i) => {
      const a = pos[e.from_id];
      const b = pos[e.to_id];
      if (!a || !b) return null;
      const x1 = a.x + NODE_W;
      const y1 = a.y + NODE_H / 2;
      const x2 = b.x - 4;
      const y2 = b.y + NODE_H / 2;
      const span = Math.max(1, b.col - a.col);

      // Long-span edges arc cleanly beneath intermediate columns to avoid crossing boxes/labels
      const cx1 = span > 1 ? x1 + (x2 - x1) * 0.35 : (x1 + x2) / 2;
      const cx2 = span > 1 ? x1 + (x2 - x1) * 0.65 : (x1 + x2) / 2;
      const cy1 = span > 1 ? y1 + 38 : y1;
      const cy2 = span > 1 ? y2 + 38 : y2;

      const pathD = `M ${x1} ${y1} C ${cx1} ${cy1}, ${cx2} ${cy2}, ${x2} ${y2}`;
      const relLabel = e.relation.replace(/_/g, " ");
      const pillW = Math.min(76, Math.max(44, relLabel.length * 4.8 + 10));
      const pillH = 15;

      // Center pill horizontally inside the open inter-column channel before target column `b`
      // so pill edges keep >= 21 SVG units clearance from every node border on both left and right.
      const tPos = span > 1 ? 0.85 : 0.5;
      const lx = span > 1 ? b.x - CHANNEL_W / 2 : (a.x + NODE_W + b.x) / 2;
      let ly = evalCubic(tPos, y1, cy1, cy2, y2);

      // Deterministic collision de-confliction against BOTH already-placed pills AND all node bounding boxes
      const nodeRects = Object.values(pos);
      const collides = (cx: number, cy: number) =>
        placedPills.some(
          (p) => Math.abs(cx - p.x) < (pillW + p.w) / 2 + 6 && Math.abs(cy - p.y) < pillH + 5,
        ) ||
        nodeRects.some(
          (n) =>
            cx + pillW / 2 + 10 > n.x &&
            cx - pillW / 2 - 10 < n.x + NODE_W &&
            cy + pillH / 2 + 6 > n.y &&
            cy - pillH / 2 - 6 < n.y + NODE_H,
        );
      if (collides(lx, ly)) {
        for (const offset of [-18, 18, -34, 34, -50, 50, -68, 68]) {
          if (ly + offset > 10 && !collides(lx, ly + offset)) {
            ly += offset;
            break;
          }
        }
      }
      placedPills.push({ x: lx, y: ly, w: pillW, h: pillH });

      return { key: i, pathD, relLabel, lx, ly, pillW, pillH };
    })
    .filter((g): g is NonNullable<typeof g> => g !== null);

  return { NODE_W, NODE_H, width, height, pos, edgeGeoms };
}

export const KnowledgeGraphSvg: React.FC<{
  nodes: KgNode[];
  edges: KgEdge[];
}> = ({ nodes, edges }) => {
  const { NODE_W, NODE_H, width, height, pos, edgeGeoms } = computeKnowledgeGraphLayout(
    nodes,
    edges,
  );

  return (
    <div style={{ overflowX: "auto", border: "1px solid var(--border)", background: "var(--surface-subtle)" }}>
      <svg
        width="100%"
        viewBox={`0 0 ${width} ${height}`}
        role="img"
        aria-label="Course Provenance Knowledge Graph"
        style={{ display: "block", width: "100%", height: "auto" }}
      >
        <defs>
          <marker
            id="kg-arrow"
            viewBox="0 0 8 6"
            refX="7"
            refY="3"
            markerWidth="6"
            markerHeight="5"
            orient="auto"
          >
            <path d="M0,0 L8,3 L0,6 Z" fill="var(--muted)" />
          </marker>
        </defs>

        {edgeGeoms.map((g) => (
          <g key={g.key}>
            <path
              d={g.pathD}
              fill="none"
              stroke="var(--border-strong)"
              strokeWidth="1.2"
              markerEnd="url(#kg-arrow)"
            />
            <rect
              x={g.lx - g.pillW / 2}
              y={g.ly - g.pillH / 2}
              width={g.pillW}
              height={g.pillH}
              rx="2"
              fill="var(--surface-subtle)"
              stroke="var(--border)"
              strokeWidth="0.7"
            />
            <text
              x={g.lx}
              y={g.ly + 2.5}
              textAnchor="middle"
              fill="var(--muted)"
              fontSize="7.5"
              fontFamily="ui-monospace, monospace"
            >
              {g.relLabel}
            </text>
          </g>
        ))}

        {nodes.map((n) => {
          const p = pos[n.id];
          if (!p) return null;
          const [line1, line2] = wrapLabel(n.label, 25);
          return (
            <g key={n.id} transform={`translate(${p.x}, ${p.y})`}>
              <rect
                width={NODE_W}
                height={NODE_H}
                rx="3"
                fill="var(--surface)"
                stroke={n.verified ? "var(--ink)" : "var(--warning)"}
                strokeWidth={n.verified ? "1.2" : "1"}
                strokeDasharray={n.verified ? undefined : "4 2"}
              />
              <text x="10" y="15" fill="var(--muted)" fontSize="8" fontFamily="ui-monospace, monospace">
                {n.node_type.toUpperCase()} · {n.namespace}
              </text>
              <text x="10" y="30" fill="var(--ink)" fontSize="10" fontWeight="500">
                <tspan x="10" dy="0">{line1}</tspan>
                {line2 && <tspan x="10" dy="12">{line2}</tspan>}
              </text>
              <text
                x="10"
                y={NODE_H - 9}
                fill={n.verified ? "var(--positive)" : "var(--warning)"}
                fontSize="8"
                fontFamily="ui-monospace, monospace"
              >
                {n.verified ? "VERIFIED SOURCE" : "PARTIAL / MISSING"}
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
};
