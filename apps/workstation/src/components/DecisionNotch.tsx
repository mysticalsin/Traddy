import React, { useState } from "react";
import { Sparkles } from "lucide-react";
import { MicroBarMeter } from "./AgentlyPrimitives";

/**
 * Floating bottom-centre Decision Notch: a glanceable capsule of the current deterministic
 * confluence posture. Expands upward into a tray with abstention reasons and evidence-group
 * strengths. Purely presentational over `/api/overview`; it never triggers execution.
 */

interface DecisionNotchProps {
  overview: any;
  onAskCopilot: () => void;
  onOpenTerminal: () => void;
}

function humanize(raw: unknown): string {
  return String(raw ?? "")
    .toLowerCase()
    .split("_")
    .map((w) => (w === "tf" ? "TF" : w ? w[0]!.toUpperCase() + w.slice(1) : ""))
    .join(" ");
}

export const DecisionNotch: React.FC<DecisionNotchProps> = ({ overview, onAskCopilot, onOpenTerminal }) => {
  const [expanded, setExpanded] = useState(false);
  const snap = overview?.snapshot;
  if (!snap?.confluence) return null;

  const posture: string = snap.confluence.posture || "WAIT";
  const tone = posture === "PAPER_CANDIDATE" ? "ok" : posture === "ABSTAIN_VETO" ? "danger" : "warn";
  const score = Number(snap.confluence.diagnostic_score ?? 0);
  const reasons: string[] = snap.confluence.abstention_reasons || [];
  const groups: any[] = snap.confluence.group_scores || [];
  const maxStrength = Math.max(0.01, ...groups.map((g: any) => Number(g.deduplicated_strength || 0)));

  return (
    <div className="ag-notch-dock">
      {expanded && (
        <div className="ag-notch-tray" role="region" aria-label="Decision details">
          <div className="row" style={{ justifyContent: "space-between", marginBottom: 8 }}>
            <span className="kpi-label">
              {snap.symbol} · {humanize(snap.wave_state)}
            </span>
            <span className="text-muted mono" style={{ fontSize: 10.5 }}>
              Diagnostic, not a probability
            </span>
          </div>
          {groups.length > 0 && (
            <div className="stack" style={{ gap: 6, marginBottom: 10 }}>
              {groups.slice(0, 6).map((g: any) => (
                <MicroBarMeter
                  key={g.group}
                  label={humanize(g.group)}
                  value={Number(g.deduplicated_strength || 0)}
                  max={maxStrength}
                  rightLabel={Number(g.deduplicated_strength || 0).toFixed(2)}
                />
              ))}
            </div>
          )}
          {reasons.length > 0 ? (
            <ul style={{ margin: "0 0 10px", paddingLeft: 16, fontSize: 12, color: "var(--ink-secondary)" }}>
              {reasons.slice(0, 4).map((r) => (
                <li key={r}>{r}</li>
              ))}
            </ul>
          ) : (
            <p className="text-muted" style={{ fontSize: 12, margin: "0 0 10px" }}>
              No abstention reasons. Paper-only review still required.
            </p>
          )}
          <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
            <button className="btn small" onClick={onOpenTerminal}>
              Open Terminal
            </button>
            <button className="btn small" onClick={onAskCopilot}>
              <Sparkles size={12} /> Ask Copilot <span className="kbd mono">⌘J</span>
            </button>
          </div>
        </div>
      )}
      <button
        className="ag-notch-pill"
        onClick={() => setExpanded((e) => !e)}
        aria-expanded={expanded}
        aria-label={`Decision posture ${humanize(posture)}, diagnostic score ${score.toFixed(2)}`}
      >
        <span className={`ag-dot ${tone}`} />
        <strong>{humanize(posture)}</strong>
        <span className="text-muted tnum">{score.toFixed(2)}</span>
        <span className="text-muted">·</span>
        <span className="text-muted">{snap.symbol}</span>
      </button>
    </div>
  );
};
