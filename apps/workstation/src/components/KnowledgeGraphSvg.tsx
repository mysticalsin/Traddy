import React, { useState } from "react";

export interface KgNode {
  id: string;
  node_type: string;
  label: string;
  namespace: string;
  verified: boolean;
  locator?: string | null;
  acl_scope?: string;
  evidence_excerpt?: string | null;
  event_time_ms?: number | null;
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
  fromId: string;
  toId: string;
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
      case "Course":
        return 0;
      case "Lesson":
      case "NewsEvent":
      case "Instrument":
        return 1;
      case "Rule":
        return 2;
      case "Exception":
      case "StrategyVersion":
        return 3;
      case "Experiment":
      case "TradeExample":
      case "FailureMode":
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
  const width = PAD_X * 2 + (colCount - 1) * COL_PITCH + NODE_W + CHANNEL_W / 2;
  const maxRows = Math.max(1, ...Object.values(cols).map((l) => l.length));
  const height = Math.max(320, PAD_Y * 2 + (maxRows - 1) * ROW_PITCH + NODE_H + 16);

  const placedPills: Array<{ x: number; y: number; w: number; h: number }> = [];
  const edgeGeoms: KgEdgeGeom[] = edges
    .map((e, i) => {
      const a = pos[e.from_id];
      const b = pos[e.to_id];
      if (!a || !b) return null;
      const sameCol = a.col === b.col;
      const x1 = a.x + NODE_W;
      const y1 = a.y + NODE_H / 2;
      const x2 = sameCol ? b.x + NODE_W + 4 : b.x - 4;
      const y2 = b.y + NODE_H / 2;
      const span = Math.abs(b.col - a.col);

      const cx1 = sameCol ? x1 + CHANNEL_W * 0.72 : span > 1 ? x1 + (x2 - x1) * 0.35 : (x1 + x2) / 2;
      const cx2 = sameCol ? x2 + CHANNEL_W * 0.72 : span > 1 ? x1 + (x2 - x1) * 0.65 : (x1 + x2) / 2;
      const cy1 = !sameCol && span > 1 ? y1 + 38 : y1;
      const cy2 = !sameCol && span > 1 ? y2 + 38 : y2;

      const pathD = `M ${x1} ${y1} C ${cx1} ${cy1}, ${cx2} ${cy2}, ${x2} ${y2}`;
      const relLabel = e.relation.replace(/_/g, " ");
      const pillW = Math.min(76, Math.max(44, relLabel.length * 4.8 + 10));
      const pillH = 15;

      const tPos = !sameCol && span > 1 ? 0.85 : 0.5;
      const lx = sameCol
        ? a.x + NODE_W + CHANNEL_W / 2
        : span > 1
          ? b.x - CHANNEL_W / 2
          : (a.x + NODE_W + b.x) / 2;
      let ly = evalCubic(tPos, y1, cy1, cy2, y2);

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
        for (const offset of [-18, 18, -34, 34, -50, 50, -68, 68, -86, 86]) {
          if (ly + offset > 10 && !collides(lx, ly + offset)) {
            ly += offset;
            break;
          }
        }
      }
      placedPills.push({ x: lx, y: ly, w: pillW, h: pillH });

      return { key: i, fromId: e.from_id, toId: e.to_id, pathD, relLabel, lx, ly, pillW, pillH };
    })
    .filter((g): g is NonNullable<typeof g> => g !== null);

  return { NODE_W, NODE_H, width, height, pos, edgeGeoms };
}

const KG_STAGE_HEADERS: ReadonlyArray<{ col: number; label: string }> = [
  { col: 0, label: "01 · SOURCES & CURRICULA" },
  { col: 1, label: "02 · CONTEXT & LESSONS" },
  { col: 2, label: "03 · CANONICAL RULES" },
  { col: 3, label: "04 · EXCEPTIONS & IR" },
  { col: 4, label: "05 · EVIDENCE & OUTCOMES" },
];

function categoryDotFill(nodeType: string, verified: boolean): string {
  if (!verified) return "var(--warning)";
  switch (nodeType) {
    case "Rule":
    case "StrategyVersion":
      return "var(--positive)";
    case "Exception":
    case "FailureMode":
      return "var(--negative)";
    case "Experiment":
    case "TradeExample":
      return "var(--ink)";
    case "NewsEvent":
      return "var(--warning)";
    default:
      return "var(--ink-secondary)";
  }
}

export const KnowledgeGraphSvg: React.FC<{
  nodes: KgNode[];
  edges: KgEdge[];
  selectedNodeId?: string | null;
  highlightedIds?: Set<string>;
  highlightedNodeIds?: string[];
  onSelectNode?: (node: KgNode) => void;
}> = ({ nodes, edges, selectedNodeId = null, highlightedIds, highlightedNodeIds, onSelectNode }) => {
  const [zoomPct, setZoomPct] = useState<number>(100);
  const { NODE_W, NODE_H, width, height, pos, edgeGeoms } = computeKnowledgeGraphLayout(
    nodes,
    edges,
  );
  const effectiveHighlight =
    highlightedIds ?? (highlightedNodeIds && highlightedNodeIds.length > 0 ? new Set(highlightedNodeIds) : undefined);
  const hasHighlight = Boolean(effectiveHighlight && effectiveHighlight.size > 0);
  const maxColPresent = Math.max(4, ...Object.values(pos).map((p) => p.col));

  return (
    <div
      style={{
        border: "1px solid var(--border)",
        borderRadius: "var(--radius-inner)",
        background: "var(--surface-subtle)",
        overflow: "hidden",
      }}
    >
      <div
        className="row mono"
        style={{
          justifyContent: "space-between",
          padding: "6px 10px",
          borderBottom: "1px solid var(--line0)",
          background: "var(--surface-elevated)",
          fontSize: 11,
        }}
      >
        <div className="row" style={{ gap: 10 }}>
          <span className="text-muted">
            {nodes.length} entities · {edges.length} provenance edges
          </span>
          <span className="row" style={{ gap: 5 }}>
            <span className="ag-dot ok" />
            <span className="text-muted">Verified</span>
          </span>
          <span className="row" style={{ gap: 5 }}>
            <span className="ag-dot warn" />
            <span className="text-muted">Unverified</span>
          </span>
          <span className="row" style={{ gap: 5 }}>
            <span className="ag-dot danger" />
            <span className="text-muted">Exception / Veto</span>
          </span>
        </div>
        <div className="row" role="group" aria-label="Knowledge Graph Zoom Controls" style={{ gap: 4 }}>
          <button
            type="button"
            className="btn small"
            onClick={() => setZoomPct((z) => Math.max(70, z - 15))}
            title="Zoom out Knowledge Graph"
          >
            −
          </button>
          <span className="tag mono tnum" style={{ minWidth: 48, justifyContent: "center" }}>
            {zoomPct}%
          </span>
          <button
            type="button"
            className="btn small"
            onClick={() => setZoomPct((z) => Math.min(190, z + 15))}
            title="Zoom in Knowledge Graph"
          >
            +
          </button>
          <button
            type="button"
            className="btn small"
            onClick={() => setZoomPct(100)}
            disabled={zoomPct === 100}
            title="Reset Knowledge Graph zoom to 100%"
          >
            Reset
          </button>
        </div>
      </div>

      <div style={{ overflowX: "auto", overflowY: "hidden" }}>
        <svg
          width={`${zoomPct}%`}
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label="Course Provenance Knowledge Graph"
          style={{
            display: "block",
            width: `${zoomPct}%`,
            minWidth: zoomPct > 100 ? `${Math.round((width * zoomPct) / 100)}px` : undefined,
            height: "auto",
          }}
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
            <marker
              id="kg-arrow-active"
              viewBox="0 0 8 6"
              refX="7"
              refY="3"
              markerWidth="6"
              markerHeight="5"
              orient="auto"
            >
              <path d="M0,0 L8,3 L0,6 Z" fill="var(--positive)" />
            </marker>
            <filter id="kg-node-shadow" x="-6%" y="-8%" width="112%" height="124%">
              <feDropShadow dx="0" dy="2" stdDeviation="2.2" floodColor="#000000" floodOpacity="0.22" />
            </filter>
          </defs>

          {/* Subtle stage column headers positioned cleanly in top 24-unit margin */}
          {KG_STAGE_HEADERS.filter((s) => s.col <= maxColPresent).map((stage) => {
            const sx = 18 + stage.col * 308;
            return (
              <g key={stage.col} aria-hidden="true">
                <text
                  x={sx + 4}
                  y={14}
                  fill="var(--muted-dim)"
                  fontSize="8"
                  fontWeight="540"
                  letterSpacing="0.05em"
                  fontFamily="ui-monospace, SFMono-Regular, monospace"
                >
                  {stage.label}
                </text>
              </g>
            );
          })}

          {edgeGeoms.map((g) => {
            const onPath =
              hasHighlight &&
              Boolean(effectiveHighlight?.has(g.fromId) && effectiveHighlight?.has(g.toId));
            return (
              <g key={g.key} opacity={hasHighlight && !onPath ? 0.26 : 1}>
                <path
                  d={g.pathD}
                  fill="none"
                  stroke={onPath ? "var(--border-strong)" : "var(--border-strong)"}
                  strokeWidth={onPath ? "1.8" : "1.15"}
                  markerEnd={onPath ? "url(#kg-arrow-active)" : "url(#kg-arrow)"}
                />
                {onPath && (
                  <path
                    d={g.pathD}
                    className="kg-edge-flow"
                    fill="none"
                    stroke="var(--positive)"
                    strokeWidth="2.1"
                    strokeDasharray="5 5"
                    markerEnd="url(#kg-arrow-active)"
                  />
                )}
                <rect
                  x={g.lx - g.pillW / 2}
                  y={g.ly - g.pillH / 2}
                  width={g.pillW}
                  height={g.pillH}
                  rx="5"
                  fill="var(--surface)"
                  stroke={onPath ? "var(--positive)" : "var(--border)"}
                  strokeWidth={onPath ? "1.1" : "0.8"}
                />
                <text
                  x={g.lx}
                  y={g.ly + 2.5}
                  textAnchor="middle"
                  fill={onPath ? "var(--ink)" : "var(--muted)"}
                  fontSize="7.4"
                  fontFamily="ui-monospace, SFMono-Regular, monospace"
                >
                  {g.relLabel}
                </text>
              </g>
            );
          })}

          {nodes.map((n) => {
            const p = pos[n.id];
            if (!p) return null;
            const [line1, line2] = wrapLabel(n.label, 25);
            const isSelected = selectedNodeId === n.id;
            const isHighlighted = hasHighlight ? Boolean(effectiveHighlight?.has(n.id)) : true;
            const dotColor = categoryDotFill(n.node_type, n.verified);
            return (
              <g
                key={n.id}
                transform={`translate(${p.x}, ${p.y})`}
                opacity={isHighlighted ? 1 : 0.32}
                style={{ cursor: onSelectNode ? "pointer" : "default" }}
                onClick={() => onSelectNode?.(n)}
                role={onSelectNode ? "button" : undefined}
                tabIndex={onSelectNode ? 0 : undefined}
                onKeyDown={(e) => {
                  if (onSelectNode && (e.key === "Enter" || e.key === " ")) {
                    e.preventDefault();
                    onSelectNode(n);
                  }
                }}
              >
                <rect
                  width={NODE_W}
                  height={NODE_H}
                  rx="8"
                  fill={isSelected ? "var(--surface-elevated)" : "var(--surface)"}
                  filter="url(#kg-node-shadow)"
                  stroke={
                    isSelected
                      ? "var(--ink)"
                      : n.verified
                        ? "var(--border-strong)"
                        : "var(--warning)"
                  }
                  strokeWidth={isSelected ? "2" : "1.15"}
                  strokeDasharray={n.verified || isSelected ? undefined : "4 2"}
                />
                {/* Subtle top inner specular rim */}
                <line
                  x1="8"
                  y1="1.2"
                  x2={NODE_W - 8}
                  y2="1.2"
                  stroke="rgba(255, 255, 255, 0.09)"
                  strokeWidth="1"
                />
                {/* Entity-category status dot indicator */}
                <circle cx="12" cy="13" r="3" fill={dotColor} />
                <text
                  x="20"
                  y="15.5"
                  fill="var(--muted)"
                  fontSize="7.8"
                  fontFamily="ui-monospace, SFMono-Regular, monospace"
                >
                  {n.node_type.toUpperCase()} · {n.namespace}
                </text>
                <text
                  x="11"
                  y="30.5"
                  fill="var(--ink)"
                  fontSize="10"
                  fontWeight={isSelected ? "650" : "530"}
                >
                  <tspan x="11" dy="0">{line1}</tspan>
                  {line2 && <tspan x="11" dy="11.5">{line2}</tspan>}
                </text>
                <text
                  x="11"
                  y={NODE_H - 8}
                  fill={n.verified ? "var(--positive)" : "var(--warning)"}
                  fontSize="7.8"
                  fontFamily="ui-monospace, SFMono-Regular, monospace"
                >
                  {n.acl_scope === "PRIVATE_COURSE"
                    ? "PRIVATE ACL · VERIFIED"
                    : n.verified
                      ? "VERIFIED SOURCE"
                      : "PARTIAL / MISSING"}
                </text>
              </g>
            );
          })}
        </svg>
      </div>
    </div>
  );
};

