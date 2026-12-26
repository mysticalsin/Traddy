import React from "react";

/**
 * MAE vs MFE excursion scatter (in R). Each dot is one trade with both excursions
 * recorded; wins render sage, losses coral. Trades lacking excursion data are counted
 * but not plotted, so the chart never implies coverage it does not have.
 */

export interface ExcursionPoint {
  id: string;
  mae_r: number | null;
  mfe_r: number | null;
  r_multiple: number | null;
}

export const MaeMfeScatter: React.FC<{ trades: ReadonlyArray<ExcursionPoint>; height?: number }> = ({
  trades,
  height = 180,
}) => {
  const pts = trades.filter(
    (t) => t.mae_r !== null && t.mfe_r !== null && Number.isFinite(t.mae_r) && Number.isFinite(t.mfe_r),
  );
  const missing = trades.length - pts.length;
  if (pts.length === 0) {
    return (
      <p className="text-muted" style={{ fontSize: 12, margin: 0 }}>
        No trades with recorded MAE/MFE excursions in the current filter.
      </p>
    );
  }
  const W = 360;
  const H = height;
  const pad = 26;
  const maxMae = Math.max(0.5, ...pts.map((p) => Math.abs(Number(p.mae_r))));
  const maxMfe = Math.max(0.5, ...pts.map((p) => Math.abs(Number(p.mfe_r))));
  const x = (v: number) => pad + (Math.abs(v) / maxMae) * (W - pad * 1.5);
  const y = (v: number) => H - pad - (Math.abs(v) / maxMfe) * (H - pad * 1.6);

  return (
    <div className="stack" style={{ gap: 4 }}>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        width="100%"
        height={H}
        role="img"
        aria-label={`MAE versus MFE scatter of ${pts.length} trades`}
        style={{ display: "block" }}
      >
        <line x1={pad} y1={H - pad} x2={W - pad / 2} y2={H - pad} stroke="var(--border-strong)" />
        <line x1={pad} y1={pad / 2} x2={pad} y2={H - pad} stroke="var(--border-strong)" />
        <line
          x1={x(1)}
          y1={pad / 2}
          x2={x(1)}
          y2={H - pad}
          stroke="var(--border)"
          strokeDasharray="3 3"
        />
        <text x={x(1) + 3} y={pad / 2 + 9} fontSize="9" fill="var(--ink-tertiary, var(--ink-secondary))">
          1R stop
        </text>
        <text x={W - pad / 2} y={H - 8} fontSize="9.5" textAnchor="end" fill="var(--ink-secondary)">
          MAE |R| →
        </text>
        <text x={4} y={pad / 2 + 2} fontSize="9.5" fill="var(--ink-secondary)">
          MFE R
        </text>
        {pts.map((p) => {
          const win = Number(p.r_multiple ?? 0) >= 0;
          return (
            <circle
              key={p.id}
              cx={x(Number(p.mae_r))}
              cy={y(Number(p.mfe_r))}
              r={3.2}
              fill={win ? "var(--positive)" : "var(--negative)"}
              fillOpacity={0.72}
            >
              <title>{`${p.id}: MAE ${p.mae_r}R · MFE ${p.mfe_r}R · result ${p.r_multiple ?? "—"}R`}</title>
            </circle>
          );
        })}
      </svg>
      <span className="text-muted mono" style={{ fontSize: 10.5 }}>
        {pts.length} trades plotted{missing > 0 ? ` · ${missing} without excursion data` : ""}
      </span>
    </div>
  );
};
