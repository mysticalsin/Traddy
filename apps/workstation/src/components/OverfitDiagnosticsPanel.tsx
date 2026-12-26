import React from "react";
import { RingGauge, DivergingBar } from "./AgentlyPrimitives";

/**
 * Overfitting diagnostics for a nested walk-forward evolution run:
 * Deflated Sharpe Ratio (Bailey & López de Prado 2014), CSCV Probability of Backtest
 * Overfitting (Bailey et al. 2017) with its logit histogram, and walk-forward efficiency.
 *
 * Renders only fields the supervisor actually returned; when a report is absent the
 * corresponding gauge states that it was not computed rather than showing a placeholder value.
 */

interface OverfitDiagnosticsPanelProps {
  evolution: any;
}

const fmt = (v: unknown, d = 3) => (Number.isFinite(Number(v)) ? Number(v).toFixed(d) : "—");

export const OverfitDiagnosticsPanel: React.FC<OverfitDiagnosticsPanelProps> = ({ evolution }) => {
  const dsr = evolution?.deflated_sharpe;
  const pbo = evolution?.cscv_pbo;
  const wf = evolution?.walk_forward_stability;
  if (!dsr && !pbo && !wf) return null;

  const bins: any[] = pbo?.logit_histogram || [];
  const maxFreq = Math.max(1e-9, ...bins.map((b) => Number(b.frequency || 0)));
  const folds: any[] = wf?.fold_matrix || [];
  const maxAbsOos = Math.max(0.01, ...folds.map((f) => Math.abs(Number(f.oos_expectancy_r || 0))));

  const pboVal = Number(pbo?.pbo ?? NaN);
  const pboTone = !Number.isFinite(pboVal) ? "ink" : pboVal < 0.2 ? "ok" : pboVal < 0.5 ? "warn" : "danger";
  const dsrVal = Number(dsr?.deflated_sharpe_dsr ?? NaN);
  const wfe = Number(wf?.walk_forward_efficiency_wfe ?? NaN);

  return (
    <div className="panel stack" aria-label="Overfitting diagnostics">
      <div className="panel-header">
        <h2 className="panel-title">Overfitting Diagnostics · DSR · CSCV PBO · WF Stability</h2>
        <span className={`tag mono ${pbo?.overfit_verdict === "ROBUST" ? "ok" : "warn"}`}>
          {pbo?.overfit_verdict || "RESEARCH ONLY"}
        </span>
      </div>
      <div className="grid-3" style={{ alignItems: "start" }}>
        <div className="stack" style={{ alignItems: "center", gap: 6 }}>
          <RingGauge
            value={Number.isFinite(dsrVal) ? dsrVal * 100 : 0}
            max={100}
            tone={!dsr ? "ink" : dsr.passes_dsr_95 ? "ok" : "warn"}
            centerLabel={dsr ? fmt(dsrVal, 2) : "n/a"}
            sublabel="Deflated Sharpe"
          />
          <span className="text-muted mono" style={{ fontSize: 10.5, textAlign: "center" }}>
            {dsr
              ? `PSR ${fmt(dsr.probabilistic_sharpe_psr, 2)} · SR ${fmt(dsr.observed_sharpe)} vs SR₀ ${fmt(
                  dsr.benchmark_sr0,
                )} · ${dsr.num_trials} trials · n=${dsr.sample_size}`
              : "Not computed for this run"}
          </span>
        </div>
        <div className="stack" style={{ alignItems: "center", gap: 6 }}>
          <RingGauge
            value={Number.isFinite(pboVal) ? pboVal * 100 : 0}
            max={100}
            tone={pboTone}
            centerLabel={pbo ? `${(pboVal * 100).toFixed(0)}%` : "n/a"}
            sublabel="Prob. of Overfit"
          />
          <span className="text-muted mono" style={{ fontSize: 10.5, textAlign: "center" }}>
            {pbo
              ? `${pbo.num_candidates} candidates · S=${pbo.num_partitions} · ${pbo.num_combinations} combos · P(OOS loss) ${fmt(
                  pbo.prob_oos_loss,
                  2,
                )}`
              : "Not computed for this run"}
          </span>
        </div>
        <div className="stack" style={{ alignItems: "center", gap: 6 }}>
          <RingGauge
            value={Number.isFinite(wfe) ? Math.max(0, Math.min(1.5, wfe)) * (100 / 1.5) : 0}
            max={100}
            tone={!wf ? "ink" : wfe >= 0.5 ? "ok" : wfe >= 0 ? "warn" : "danger"}
            centerLabel={wf ? fmt(wfe, 2) : "n/a"}
            sublabel="WF Efficiency"
          />
          <span className="text-muted mono" style={{ fontSize: 10.5, textAlign: "center" }}>
            {wf
              ? `${wf.positive_oos_folds}/${wf.total_folds} positive OOS folds · consistency ${fmt(
                  wf.oos_is_consistency_score,
                  2,
                )}`
              : "Not computed for this run"}
          </span>
        </div>
      </div>

      {(bins.length > 0 || folds.length > 0) && (
        <div className="grid-2">
          {bins.length > 0 && (
            <div className="stack" style={{ gap: 6 }}>
              <span className="kpi-label">CSCV OOS rank logit distribution (λ &lt; 0 ⇒ overfit)</span>
              <div
                role="img"
                aria-label={`PBO logit histogram, median ${fmt(pbo?.median_logit, 2)}`}
                style={{ display: "flex", alignItems: "flex-end", gap: 2, height: 72 }}
              >
                {bins.map((b) => (
                  <div
                    key={`${b.bin_low}`}
                    title={`[${fmt(b.bin_low, 2)}, ${fmt(b.bin_high, 2)}): ${b.count}`}
                    style={{
                      flex: 1,
                      height: `${Math.max(2, (Number(b.frequency || 0) / maxFreq) * 100)}%`,
                      background: Number(b.bin_center) < 0 ? "var(--negative)" : "var(--positive)",
                      opacity: 0.8,
                      borderRadius: 2,
                    }}
                  />
                ))}
              </div>
              <span className="text-muted mono" style={{ fontSize: 10.5 }}>
                median λ {fmt(pbo?.median_logit, 2)} · OOS degradation slope {fmt(pbo?.oos_degradation_slope, 3)}
              </span>
            </div>
          )}
          {folds.length > 0 && (
            <div className="stack" style={{ gap: 6 }}>
              <span className="kpi-label">Out-of-sample expectancy by fold (R)</span>
              {folds.slice(0, 8).map((f) => (
                <DivergingBar
                  key={f.fold_index}
                  label={`Fold ${f.fold_index}`}
                  sublabel={`IS ${fmt(f.is_expectancy_r, 2)}R · ${f.oos_trades} OOS trades`}
                  value={Number(f.oos_expectancy_r || 0)}
                  maxAbs={maxAbsOos}
                  rightLabel={`${fmt(f.oos_expectancy_r, 2)}R`}
                />
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
