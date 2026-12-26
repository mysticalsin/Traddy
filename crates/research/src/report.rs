//! Turning raw runs into statistics, and joining runs over separate ranges into one.
use crate::lane::Lane;
use crate::significance::difference;
use crate::{RunContext, RunOutput};
use traddy_domain::*;
use traddy_stats::{PerfInput, perf};

pub fn stats_of(out: &RunOutput, balance_micros: i64, seed: u64) -> PerfStats {
    perf(
        &out.trades,
        &PerfInput {
            starting_balance_micros: balance_micros,
            equity: out.equity.clone(),
            bars_total: Some(out.bars),
            bars_in_position: Some(out.bars_in_position),
            entry_orders: Some(out.entry_orders),
            filled_entries: Some(out.filled_entries),
            seed,
        },
    )
}

/// Puts runs over consecutive ranges end to end, as if profits had been carried over (sizes were not
/// recomputed). Trade ids get the range name in front so they stay unique.
pub fn join(parts: &[(&str, &RunOutput)], balance_micros: i64) -> RunOutput {
    let mut all = RunOutput::default();
    let (mut carried, mut peak) = (0i64, balance_micros);
    for (name, p) in parts {
        all.trades.extend(p.trades.iter().cloned().map(|mut t| {
            t.id = format!("{name}-{}", t.id);
            t
        }));
        for e in &p.equity {
            let equity = e.equity_micros.saturating_add(carried);
            peak = peak.max(equity);
            all.equity.push(EquityPoint { t: e.t, equity_micros: equity, drawdown_micros: peak - equity });
        }
        carried = all.equity.last().map_or(carried, |e| e.equity_micros - balance_micros);
        all.signals += p.signals;
        all.bars += p.bars;
        all.bars_in_position += p.bars_in_position;
        all.entry_orders += p.entry_orders;
        all.filled_entries += p.filled_entries;
        all.rejected.extend(p.rejected.iter().cloned());
    }
    all
}

pub fn rs(trades: &[Trade]) -> Vec<f64> {
    trades.iter().filter_map(|t| t.r).filter(|r| r.is_finite()).collect()
}

pub fn variant(name: &str, detail: String, out: &RunOutput, base: &RunOutput, balance_micros: i64, seed: u64) -> VariantResult {
    VariantResult {
        name: name.into(),
        detail,
        stats: stats_of(out, balance_micros, seed),
        delta_r: difference(&rs(&out.trades), &rs(&base.trades), seed),
    }
}

/// What a reader must know before trusting numbers from these runs.
pub fn lane_warnings(ctx: &RunContext, lanes: &[&Lane]) -> Vec<String> {
    let mut out = Vec::new();
    let meta = &ctx.dataset.meta;
    if meta.provenance == Provenance::Synthetic {
        out.push("The data is synthetic. Results show that the machinery works and say nothing about a real market.".into());
    }
    if ctx.dataset.quality.verdict != QualityVerdict::Usable {
        out.push("The data has quality problems. See its quality report before trusting these results.".into());
    }
    if ctx.instrument.verified_at.is_none() {
        out.push(format!("Tick value, spread and commission of {} have not been checked against your broker.", ctx.instrument.symbol));
    }
    // A strategy without swings or waves does not rest on their definitions.
    let (swings, waves) = lanes.iter().map(|l| traddy_strategy::structure(l.spec())).fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1));
    let rests_on = |card: &str| waves || (swings && card == traddy_signals::RULE_SWING);
    let missing: Vec<&str> = ctx.signals.required.iter().filter(|r| rests_on(r) && !ctx.signals.approved.contains(r)).map(String::as_str).collect();
    if !missing.is_empty() {
        out.push(format!("These rule cards are still drafts: {}.", missing.join(", ")));
    }
    if let (Some(a), Some(b)) = (lanes.iter().map(|l| l.cfg.from).min(), lanes.iter().map(|l| l.cfg.to).max())
        && !(ctx.news.covers(a) && ctx.news.covers(b - 1))
    {
        out.push("No economic calendar covers the whole period, so news filters and news minutes are incomplete.".into());
    }
    let small: u32 = lanes.iter().map(|l| l.too_small).sum();
    if small > 0 {
        out.push(format!("{small} signals were skipped because the smallest order would have risked more than allowed."));
    }
    let malformed: u32 = lanes.iter().map(|l| l.malformed).sum();
    if malformed > 0 {
        out.push(format!("{malformed} signals were skipped because their stop or target was on the wrong side of the entry."));
    }
    let refused: u32 = lanes.iter().map(|l| l.refused).sum();
    if let Some(last) = lanes.iter().rev().find(|l| l.refused > 0) {
        out.push(format!("The paper broker refused {refused} orders, for example: {}", last.refusal));
    }
    for f in lanes.iter().flat_map(|l| &l.faults) {
        let line = format!("The paper broker reported: {f}");
        if !out.contains(&line) {
            out.push(line);
        }
    }
    out
}
