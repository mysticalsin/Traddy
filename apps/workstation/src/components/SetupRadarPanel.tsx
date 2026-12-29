import React from "react";
import type { SetupRadarReport, SetupRadarRow } from "../types";

export interface SetupRadarPanelProps {
  radar: SetupRadarReport | null | undefined;
  activeSymbol: string;
  onSelectSymbol: (symbol: string) => void;
  onOpenInTerminal: (symbol: string) => void;
  onStagePaperOrder?: (row: SetupRadarRow) => void;
  onRefreshRadar?: () => void;
}

function tierTagClass(tier: SetupRadarRow["conviction_tier"]): string {
  switch (tier) {
    case "A_PLUS_GOD_MODE":
      return "tag ok mono";
    case "HIGH_CONFLUENCE":
      return "tag ok mono";
    case "WATCHLIST":
      return "tag warn mono";
    default:
      return "tag mono";
  }
}

export const SetupRadarPanel: React.FC<SetupRadarPanelProps> = ({
  radar,
  activeSymbol,
  onSelectSymbol,
  onOpenInTerminal,
  onStagePaperOrder,
  onRefreshRadar,
}) => {
  const rows = radar?.rows ?? [];
  const topRow =
    rows.find((r) => r.symbol === activeSymbol && r.blueprint) ||
    rows.find((r) => r.blueprint) ||
    rows[0] ||
    null;

  return (
    <div className="panel stack" data-testid="setup-radar-panel">
      <div className="panel-header">
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          <h2 className="panel-title">
            Unified 8-Script &ldquo;Unfair Edge&rdquo; Setup Radar
            <span className="panel-count">{rows.length}</span>
          </h2>
          {radar?.is_red_folder_blackout ? (
            <span className="tag err mono">RED-FOLDER BLACKOUT ACTIVE (CAP ≤35)</span>
          ) : radar?.next_red_event_countdown_secs != null ? (
            <span className="tag warn mono">
              NEXT RED EVENT T-{Math.max(1, Math.round(radar.next_red_event_countdown_secs / 60))}m
            </span>
          ) : (
            <span className="tag ok mono">MACRO WINDOW CLEAR</span>
          )}
        </div>
        <div className="row" style={{ gap: 6 }}>
          <span className="tag mono">CAUSAL O(N) · ZERO REPAINT</span>
          {onRefreshRadar && (
            <button className="btn small" onClick={onRefreshRadar}>
              Rescan Radar
            </button>
          )}
        </div>
      </div>

      {rows.length === 0 ? (
        <div className="text-muted" style={{ fontSize: 12 }}>
          Evaluating multi-symbol Tony VFI, Manipulation Zones, Sin NY 8:00 Box, ICC Sniper, Crystal Ball, and Sami Macro pillars…
        </div>
      ) : (
        <div className="table-wrap">
          <table className="compact-table">
            <thead>
              <tr>
                <th>Symbol</th>
                <th>Edge</th>
                <th>Conviction</th>
                <th>Tony VFI [3%]</th>
                <th>Manipulation / Sweep</th>
                <th>NY Box &amp; ICC Sniper</th>
                <th>Golden Fib + Crystal Ball</th>
                <th>Macro &amp; Fast-Edge</th>
                <th>Action</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const isSelected = r.symbol === activeSymbol;
                return (
                  <tr
                    key={r.symbol}
                    style={
                      isSelected
                        ? { background: "var(--surface-subtle, rgba(255,255,255,0.03))" }
                        : undefined
                    }
                  >
                    <td className="mono">
                      <button
                        type="button"
                        className="btn small mono"
                        style={{ fontWeight: 700 }}
                        onClick={() => onSelectSymbol(r.symbol)}
                      >
                        {r.symbol}
                      </button>
                      <div className="text-muted" style={{ fontSize: 10 }}>
                        {r.feed_mode === "LIVE_PUBLIC_DELAYED" ? "LIVE" : "SANDBOX"}
                      </div>
                    </td>
                    <td className="mono tnum">
                      <strong
                        className={
                          r.composite_edge_score >= 70
                            ? "text-pos"
                            : r.composite_edge_score >= 50
                              ? ""
                              : "text-muted"
                        }
                        style={{ fontSize: 14 }}
                      >
                        {r.composite_edge_score}
                      </strong>
                      <span className="text-muted">/100</span>
                    </td>
                    <td>
                      <span className={tierTagClass(r.conviction_tier)}>
                        {r.direction ? `${r.direction} · ` : ""}
                        {r.conviction_tier}
                      </span>
                      {r.blackout_capped && (
                        <div className="tag err mono" style={{ marginTop: 3 }}>
                          BLACKOUT CAP
                        </div>
                      )}
                    </td>
                    <td className="mono" style={{ fontSize: 11 }}>
                      {r.tony_vfi_badge}
                    </td>
                    <td className="mono" style={{ fontSize: 11 }}>
                      <div>{r.manipulation_badge}</div>
                      {r.orderflow_proximity_note && (
                        <div className="text-pos" style={{ fontSize: 10 }}>
                          {r.orderflow_proximity_note}
                        </div>
                      )}
                    </td>
                    <td className="mono" style={{ fontSize: 11 }}>
                      <div>{r.ny_box_badge}</div>
                      <div className="text-muted" style={{ fontSize: 10 }}>
                        {r.sniper_badge}
                      </div>
                    </td>
                    <td className="mono" style={{ fontSize: 11 }}>
                      <div>{r.golden_zone_fvg_badge}</div>
                      <div className="text-muted" style={{ fontSize: 10 }}>
                        {r.crystal_ball_summary}
                      </div>
                    </td>
                    <td className="mono" style={{ fontSize: 11 }}>
                      <div>{r.sami_macro_badge}</div>
                      {r.fast_edge_headline_badge && (
                        <div className="tag warn mono" style={{ marginTop: 2, fontSize: 9.5 }}>
                          {r.fast_edge_headline_badge}
                        </div>
                      )}
                      {r.mistake_shield_warnings.map((w, wi) => (
                        <div
                          key={wi}
                          className="text-warn"
                          style={{ fontSize: 10, marginTop: 2 }}
                        >
                          ⚠ {w}
                        </div>
                      ))}
                    </td>
                    <td>
                      <div className="row" style={{ gap: 4 }}>
                        <button
                          type="button"
                          className="btn small primary"
                          onClick={() => onOpenInTerminal(r.symbol)}
                        >
                          Chart
                        </button>
                        {r.blueprint && onStagePaperOrder && (
                          <button
                            type="button"
                            className="btn small"
                            onClick={() => onStagePaperOrder(r)}
                            title="Stage paper-only order via RiskGate"
                          >
                            Paper
                          </button>
                        )}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      {topRow?.blueprint && (
        <div
          className="ag-feature-card"
          style={{ marginTop: 4, display: "flex", justifyContent: "space-between", flexWrap: "wrap", gap: 10 }}
        >
          <div className="stack" style={{ gap: 3 }}>
            <div className="ag-feature-title mono">
              Execution Blueprint · {topRow.symbol} {topRow.blueprint.side} ({topRow.conviction_tier})
            </div>
            <div className="ag-feature-sub mono tnum">
              Entry <strong>{topRow.blueprint.entry}</strong> · Structural SL{" "}
              <span className="text-neg">{topRow.blueprint.structural_sl}</span> · TP1{" "}
              <span className="text-pos">{topRow.blueprint.tp1_price}</span> · TP2{" "}
              <span className="text-pos">{topRow.blueprint.tp2_price}</span> ·{" "}
              <strong>1:{topRow.blueprint.rr_ratio.toFixed(1)}R</strong> · Clamped Qty{" "}
              <strong>{topRow.blueprint.funded_headroom_clamped_qty}</strong> (Risk $
              {topRow.blueprint.risk_usd})
            </div>
            <div className="text-muted" style={{ fontSize: 11.5 }}>
              {topRow.blueprint.rationale}
            </div>
          </div>
          <div className="row" style={{ gap: 6, alignItems: "center" }}>
            <span className="tag ok mono">PAPER-ONLY RISKGATE</span>
            <button
              type="button"
              className="btn primary small"
              onClick={() => onOpenInTerminal(topRow.symbol)}
            >
              Inspect {topRow.symbol} Overlays
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
