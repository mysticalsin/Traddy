import React from "react";
import { RingGauge, MicroBarMeter } from "./AgentlyPrimitives";

/**
 * Causal microstructure footprint (last 20 closed M5 bars). Delta is an OHLCV
 * close-location-value PROXY, not exchange tick data, so the whole panel is labelled
 * RESEARCH HYPOTHESIS and never feeds execution.
 */

interface MicrostructurePanelProps {
  micro: any;
}

const n = (v: unknown, d = 2) => (Number.isFinite(Number(v)) ? Number(v).toFixed(d) : "—");

export const MicrostructurePanel: React.FC<MicrostructurePanelProps> = ({ micro }) => {
  if (!micro) return null;
  const bins: any[] = micro.bins || [];
  const maxVol = Math.max(1e-9, ...bins.map((b) => Number(b.buy_vol || 0) + Number(b.sell_vol || 0)));
  const vpin = Number(micro.vpin_toxicity_0_1 || 0);
  const absorption = Number(micro.absorption_score || 0);
  const ordered = [...bins].sort((a, b) => Number(b.price_low) - Number(a.price_low));

  return (
    <div className="panel stack" aria-label="Microstructure footprint">
      <div className="panel-header">
        <h2 className="panel-title">Microstructure Footprint · CVD · Value Area · VPIN</h2>
        <span className="tag warn mono">RESEARCH HYPOTHESIS · {micro.delta_estimation_method || "OHLCV_CLV_PROXY"}</span>
      </div>
      <div className="grid-2" style={{ alignItems: "start" }}>
        <div className="stack" style={{ gap: 10 }}>
          <div className="row" style={{ gap: 18, justifyContent: "center", flexWrap: "wrap" }}>
            <RingGauge
              value={vpin * 100}
              max={100}
              size={96}
              tone={vpin >= 0.7 ? "danger" : vpin >= 0.4 ? "warn" : "ok"}
              centerLabel={n(vpin)}
              sublabel="VPIN toxicity"
            />
            <RingGauge
              value={Math.max(0, Math.min(1, absorption)) * 100}
              max={100}
              size={96}
              tone="ink"
              centerLabel={n(absorption)}
              sublabel="Absorption"
            />
          </div>
          <div className="stack" style={{ gap: 4, fontSize: 12 }}>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="text-muted">CVD (20 bars)</span>
              <span className={`mono tnum ${Number(micro.cvd_20) >= 0 ? "text-pos" : "text-neg"}`}>{n(micro.cvd_20, 1)}</span>
            </div>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="text-muted">CVD slope · last bar Δ</span>
              <span className="mono tnum">
                {n(micro.cvd_slope, 3)} · {n(micro.last_bar_delta, 1)}
              </span>
            </div>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="text-muted">POC · VAH · VAL</span>
              <span className="mono tnum">
                {n(micro.poc_price)} · {n(micro.vah_price)} · {n(micro.val_price)}
              </span>
            </div>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="text-muted">Stacked imbalances</span>
              <span className="mono tnum">{micro.stacked_imbalance_count ?? 0}</span>
            </div>
            <div className="row" style={{ justifyContent: "space-between" }}>
              <span className="text-muted">Price/CVD divergence</span>
              <span className={`mono ${micro.price_cvd_divergence ? "text-warn" : "text-muted"}`}>
                {micro.price_cvd_divergence || "None"}
              </span>
            </div>
          </div>
        </div>
        <div className="stack" style={{ gap: 4, maxHeight: 260, overflow: "auto" }}>
          <span className="kpi-label">Volume-at-price (buy vs sell proxy)</span>
          {ordered.length === 0 ? (
            <span className="text-muted" style={{ fontSize: 12 }}>No closed bars in window.</span>
          ) : (
            ordered.map((b) => {
              const tot = Number(b.buy_vol || 0) + Number(b.sell_vol || 0);
              const isPoc = Number(micro.poc_price) >= Number(b.price_low) && Number(micro.poc_price) <= Number(b.price_high);
              return (
                <MicroBarMeter
                  key={`${b.price_low}`}
                  label={<span className="mono">{n(b.price_low)}</span>}
                  value={tot}
                  max={maxVol}
                  tone={b.diagonal_buy_imbalance ? "ok" : b.diagonal_sell_imbalance ? "danger" : isPoc ? "warn" : "ink"}
                  rightLabel={<span className="mono tnum">Δ {n(b.delta, 0)}{isPoc ? " · POC" : ""}</span>}
                />
              );
            })
          )}
        </div>
      </div>
    </div>
  );
};
