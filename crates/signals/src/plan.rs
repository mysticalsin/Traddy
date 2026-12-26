//! Entry, stop and target for a confirmed wave.
use crate::SignalEngine;
use traddy_domain::*;

#[derive(Debug, Clone, PartialEq)]
pub struct WavePlan {
    pub direction: Direction,
    pub entry: f64,
    pub stop: f64,
    pub target: f64,
    pub reward_r: f64,
}

impl SignalEngine {
    /// Entry, stop and target for the confirmed wave: stop beyond the correction, target the next opposing level
    /// at least `min_r` away or `min_r` itself. This is arithmetic, not permission: only `mark_proposed` checks
    /// that the rule cards are approved.
    pub fn plan(&self, min_r: f64) -> Option<WavePlan> {
        let wave = self.wave();
        if !matches!(wave.state, WaveState::WaveConfirmed | WaveState::PaperProposal) || !(min_r > 0.0 && min_r <= 1_000.0) {
            return None;
        }
        let leg = wave.leg.as_ref()?;
        let sign = leg.direction.sign();
        let entry = self.last_bar()?.c;
        let correction = self.inst.to_ticks(leg.correction_price?);
        // Rounded away from the entry, so the stop is never tighter than the rule says.
        let room = (self.atr_ticks(self.cfg.confirm_tf)? * 0.1).ceil().max(1.0) as i64;
        let stop = correction - sign * room;
        let risk = (entry - stop) * sign;
        if risk <= 0 || stop <= 0 {
            return None;
        }
        let least = (risk as f64 * min_r).ceil() as i64;
        let level = self.levels().iter().map(|l| (self.inst.to_ticks(l.price) - entry) * sign).filter(|d| *d >= least).min();
        let reward = level.unwrap_or(least);
        let target = entry + sign * reward;
        // A short target below zero is not a price.
        if target <= 0 {
            return None;
        }
        Some(WavePlan {
            direction: leg.direction,
            entry: self.inst.to_price(entry),
            stop: self.inst.to_price(stop),
            target: self.inst.to_price(target),
            reward_r: reward as f64 / risk as f64,
        })
    }
}
