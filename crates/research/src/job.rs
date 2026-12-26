//! Runs an experiment in small units.
//!
//! The strategy under test is always the one in the configuration. A sweep is an exploration beside it: its
//! winner is reported, never silently put in the strategy's place, because the strategy's own hash is what a
//! person may later promote.
use crate::baseline::{RANDOM_SEEDS, average_random, frequency};
use crate::lane::{Lane, LaneConfig, Source};
use crate::layout::{Layout, Range, layout};
use crate::montecarlo::monte_carlo;
use crate::pass::drive;
use crate::record::{result_hash, setup_hash};
use crate::report::{join, lane_warnings, stats_of, variant};
use crate::sweep::{Tried, combinations, ranking, spec_for, summarise};
use crate::waves::Watcher;
use crate::{RunContext, RunOutput, gate, stress};
use std::collections::VecDeque;
use std::sync::Arc;
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_stats::{buckets, r_histogram, thin};
use traddy_strategy::{describe, without_rule};

/// Variants sharing one engine pass. More would save time but make a unit too long to feel responsive.
const CHUNK: usize = 16;
const MAX_TRADES: usize = 5_000;
const MAX_EQUITY: usize = 2_000;
/// The best cells also get a look at validation data, for display only.
const VALIDATED_CELLS: usize = 10;

#[derive(Debug, Clone, PartialEq)]
enum Task {
    /// The strategy itself on training and validation, in one pass over the data.
    Base,
    /// Sweep cells from this index on one fold's training window.
    FoldCells(usize, usize),
    FoldTest(usize),
    Cells(usize),
    CellValidation,
    Ablation(usize),
    Stress,
    Random(u64),
    Simple,
    Finish,
}

fn tasks(c: &ExperimentConfig) -> VecDeque<Task> {
    let cells = if c.sweep.is_empty() { 0 } else { c.sweep.iter().map(|a| a.values.len()).product() };
    let mut out = VecDeque::from([Task::Base]);
    for f in 0..c.walk_forward.as_ref().map_or(0, |w| w.folds as usize) {
        out.extend((0..cells).step_by(CHUNK).map(|i| Task::FoldCells(f, i)));
        out.push_back(Task::FoldTest(f));
    }
    out.extend((0..cells).step_by(CHUNK).map(Task::Cells));
    if cells > 0 {
        out.push_back(Task::CellValidation);
    }
    if c.ablation {
        out.extend((0..ablations(&c.strategy).len()).step_by(CHUNK / 2).map(Task::Ablation));
    }
    if c.cost_stress {
        out.push_back(Task::Stress);
    }
    if c.baselines {
        out.extend((0..RANDOM_SEEDS).step_by(CHUNK / 2).map(Task::Random));
        out.push_back(Task::Simple);
    }
    out.push_back(Task::Finish);
    out
}

pub fn task_count(c: &ExperimentConfig) -> u32 {
    tasks(c).len() as u32
}

/// The strategy with each single rule removed, with a sentence saying which.
fn ablations(spec: &StrategySpec) -> Vec<(String, StrategySpec)> {
    fn walk(rule: &Rule, out: &mut Vec<(String, String)>) {
        out.push((rule.id.clone(), describe(&rule.when)));
        match &rule.when {
            Condition::All { rules } | Condition::Any { rules } => rules.iter().for_each(|r| walk(r, out)),
            Condition::Not { rule } => walk(rule, out),
            _ => {}
        }
    }
    let mut rules = Vec::new();
    walk(&spec.entry_when, &mut rules);
    rules.into_iter().filter_map(|(id, text)| without_rule(spec, &id).map(|s| (text, s))).collect()
}

/// An experiment in progress. Work happens in small units so the interface stays responsive and can cancel.
pub struct Job {
    pub experiment: Experiment,
    /// Holds no bar from the holdout on, and no generator labels.
    ctx: RunContext,
    parts: Layout,
    tasks: VecDeque<Task>,
    total: u32,
    base: Vec<Lane>,
    joined: RunOutput,
    fold_cells: Vec<(SweepCell, PerfStats)>,
    fold_tests: Vec<RunOutput>,
    cells: Vec<Tried>,
    random: Vec<RunOutput>,
    report: ExperimentReport,
}

fn empty_report() -> ExperimentReport {
    ExperimentReport {
        segments: vec![],
        walk_forward: vec![],
        walk_forward_total: None,
        equity: vec![],
        trades: vec![],
        baselines: vec![],
        ablation: vec![],
        cost_stress: vec![],
        sweep: None,
        monte_carlo: None,
        by_session: vec![],
        by_regime: vec![],
        by_month: vec![],
        r_histogram: vec![],
        false_wave_rate: None,
        rejected_setups: 0,
        rejected_that_would_have_won: None,
        warnings: vec![],
    }
}

/// Refuses to compare results from different data.
pub fn same_data(ctx: &RunContext, e: &Experiment) -> ApiResult<Layout> {
    if ctx.dataset.meta.content_hash != e.dataset_hash {
        return Err(ApiError::refused("The dataset has changed since this experiment was planned.")
            .hint("Plan a new experiment on the current data."));
    }
    if e.setup_hash.as_ref().is_some_and(|h| *h != setup_hash(ctx)) {
        return Err(ApiError::refused("The instrument's specification, the rule cards or the news calendar changed since this experiment was planned.")
            .hint("Plan a new experiment with the current settings, or restore the earlier ones."));
    }
    if hash_json(&e.config) != e.config_hash {
        return Err(ApiError::refused("The configuration of this experiment was edited after it was planned.")
            .hint("Plan a new experiment instead."));
    }
    layout(&ctx.dataset.bars, ctx.dataset.meta.base_tf, &e.config)
}

impl Job {
    pub fn new(ctx: RunContext, mut experiment: Experiment) -> ApiResult<Self> {
        let parts = same_data(&ctx, &experiment)?;
        let bars = &ctx.dataset.bars;
        let visible = bars[..bars.partition_point(|b| b.t < parts.holdout.0)].to_vec();
        let dataset = Arc::new(Dataset { meta: ctx.dataset.meta.clone(), quality: ctx.dataset.quality.clone(), bars: visible, truth: Vec::new() });
        let tasks = tasks(&experiment.config);
        experiment.report = None;
        experiment.result_hash = None;
        experiment.bars_processed = 0;
        Ok(Self {
            total: tasks.len() as u32,
            ctx: RunContext { dataset, ..ctx },
            parts,
            tasks,
            experiment,
            base: vec![],
            joined: RunOutput::default(),
            fold_cells: vec![],
            fold_tests: vec![],
            cells: vec![],
            random: vec![],
            report: empty_report(),
        })
    }

    /// Does up to `units` runs. True when finished, failed or canceled.
    pub fn advance(&mut self, units: u32, now: Ms) -> bool {
        if matches!(self.experiment.status, JobStatus::Done | JobStatus::Failed | JobStatus::Canceled) {
            return true;
        }
        self.experiment.status = JobStatus::Running;
        for _ in 0..units {
            let Some(task) = self.tasks.pop_front() else { break };
            if let Err(e) = self.work(&task) {
                self.experiment.status = JobStatus::Failed;
                self.experiment.finished_at = Some(now);
                self.experiment.error = Some(e.to_string());
                return true;
            }
            self.experiment.progress.done += 1;
        }
        self.experiment.progress = Progress {
            done: self.total - self.tasks.len() as u32,
            total: self.total,
            label: self.tasks.front().map_or_else(|| "Finished".into(), |t| self.label(t)),
        };
        if !self.tasks.is_empty() {
            return false;
        }
        self.experiment.report = Some(std::mem::replace(&mut self.report, empty_report()));
        self.experiment.status = JobStatus::Done;
        self.experiment.finished_at = Some(now);
        self.experiment.result_hash = Some(result_hash(&self.experiment));
        self.experiment.gate = gate(&self.experiment, 0);
        true
    }

    fn label(&self, task: &Task) -> String {
        let cells = self.experiment.config.sweep.iter().map(|a| a.values.len()).product::<usize>();
        let span = |i: usize| format!("combinations {} to {} of {cells}", i + 1, (i + CHUNK).min(cells));
        match task {
            Task::Base => "Training and validation".into(),
            Task::FoldCells(f, i) => format!("Fold {}: {}", f + 1, span(*i)),
            Task::FoldTest(f) => format!("Fold {}: test", f + 1),
            Task::Cells(i) => format!("Sweep: {}", span(*i)),
            Task::CellValidation => "Sweep: validation of the best".into(),
            Task::Ablation(_) => "Leaving out one rule at a time".into(),
            Task::Stress => "Higher costs".into(),
            Task::Random(_) => "Random entries".into(),
            Task::Simple => "Buy and hold, trend following".into(),
            Task::Finish => "Shuffling trades and breakdowns".into(),
        }
    }

    fn lane_config(&self, range: Range) -> LaneConfig {
        let c = &self.experiment.config;
        LaneConfig { from: range.0, to: range.1, costs: c.costs.clone(), balance_micros: c.starting_balance_micros, spread_factor: 1, enrich: false }
    }

    fn pass(&mut self, mut lanes: Vec<Lane>, watcher: Option<&mut Watcher>) -> Vec<Lane> {
        let bars = drive(&self.ctx, &mut lanes, watcher);
        self.experiment.bars_processed = self.experiment.bars_processed.saturating_add(bars);
        lanes
    }

    fn stats(&self, out: &RunOutput) -> PerfStats {
        stats_of(out, self.experiment.config.starting_balance_micros, self.experiment.config.seed)
    }

    /// Two lanes per variant, training then validation, joined afterwards. The gap between them stays empty.
    fn on_both(&mut self, make: impl Fn(&Self, Range) -> ApiResult<Vec<Lane>>) -> ApiResult<Vec<RunOutput>> {
        let mut lanes = make(self, self.parts.train)?;
        let k = lanes.len();
        lanes.extend(make(self, self.parts.validation)?);
        let lanes = self.pass(lanes, None);
        let balance = self.experiment.config.starting_balance_micros;
        Ok((0..k).map(|i| join(&[("train", &lanes[i].out), ("validation", &lanes[k + i].out)], balance)).collect())
    }

    /// Results of sweep cells `first..` on one window.
    fn sweep_cells(&mut self, first: usize, window: Range) -> ApiResult<Vec<(Vec<f64>, RunOutput, PerfStats)>> {
        let c = &self.experiment.config;
        let combos: Vec<Vec<f64>> = combinations(&c.sweep).into_iter().skip(first).take(CHUNK).collect();
        let lanes = combos.iter().map(|v| self.cell_lane(v, window)).collect::<ApiResult<Vec<_>>>()?;
        let lanes = self.pass(lanes, None);
        Ok(combos
            .into_iter()
            .zip(lanes)
            .map(|(v, l)| {
                let stats = self.stats(&l.out);
                (v, l.out, stats)
            })
            .collect())
    }

    fn cell_lane(&self, values: &[f64], window: Range) -> ApiResult<Lane> {
        let c = &self.experiment.config;
        let spec = spec_for(&c.strategy, &c.sweep, values).map_err(ApiError::invalid)?;
        Lane::strategy(&self.ctx, &spec, self.lane_config(window))
    }

    fn work(&mut self, task: &Task) -> ApiResult<()> {
        let config = self.experiment.config.clone();
        let (balance, seed) = (config.starting_balance_micros, config.seed);
        match task {
            Task::Base => {
                let (train, validation) = (self.parts.train, self.parts.validation);
                let lanes = [train, validation]
                    .into_iter()
                    .map(|r| Lane::strategy(&self.ctx, &config.strategy, LaneConfig { enrich: true, ..self.lane_config(r) }))
                    .collect::<ApiResult<Vec<_>>>()?;
                let mut watcher = Watcher::new(vec![train, validation], self.ctx.instrument.tick_size);
                self.base = self.pass(lanes, Some(&mut watcher));
                for (name, lane) in ["train", "validation"].into_iter().zip(&self.base) {
                    self.report.segments.push(SegmentResult { name: name.into(), from: lane.cfg.from, to: lane.cfg.to, stats: self.stats(&lane.out) });
                }
                self.joined = join(&[("train", &self.base[0].out), ("validation", &self.base[1].out)], balance);
                self.report.false_wave_rate = watcher.false_wave_rate(&self.ctx);
                self.report.rejected_that_would_have_won = watcher.missed_winners(&self.ctx);
                self.report.rejected_setups = watcher.rejected.len() as u32;
                self.report.warnings = lane_warnings(&self.ctx, &self.base.iter().collect::<Vec<_>>());
            }
            Task::FoldCells(f, first) => {
                let window = self.parts.folds[*f].train;
                for (values, out, stats) in self.sweep_cells(*first, window)? {
                    self.fold_cells.push((Tried::new(values, &out, &stats).cell, stats));
                }
            }
            Task::FoldTest(f) => {
                let fold = self.parts.folds[*f].clone();
                let cells = std::mem::take(&mut self.fold_cells);
                let best = ranking(&cells.iter().map(|c| &c.0).collect::<Vec<_>>()).first().copied();
                let lane = match best {
                    Some(b) => {
                        self.report.walk_forward.push(SegmentResult {
                            name: format!("fold {} train", f + 1),
                            from: fold.train.0,
                            to: fold.train.1,
                            stats: cells[b].1.clone(),
                        });
                        self.cell_lane(&cells[b].0.values, fold.test)?
                    }
                    None => {
                        if !cells.is_empty() {
                            self.report.warnings.push(format!("Fold {}: no combination had enough training trades, so the strategy was tested as written.", f + 1));
                        }
                        Lane::strategy(&self.ctx, &config.strategy, self.lane_config(fold.test))?
                    }
                };
                let out = self.pass(vec![lane], None).remove(0).out;
                self.report.walk_forward.push(SegmentResult { name: format!("fold {} test", f + 1), from: fold.test.0, to: fold.test.1, stats: self.stats(&out) });
                self.fold_tests.push(out);
            }
            Task::Cells(first) => {
                let window = self.parts.train;
                for (values, out, stats) in self.sweep_cells(*first, window)? {
                    self.cells.push(Tried::new(values, &out, &stats));
                }
            }
            Task::CellValidation => {
                let mut sweep = summarise(&config.sweep, std::mem::take(&mut self.cells), self.experiment.prior_trials.unwrap_or(0), seed);
                let top: Vec<usize> = ranking(&sweep.cells.iter().collect::<Vec<_>>()).into_iter().take(VALIDATED_CELLS).collect();
                let lanes = top.iter().map(|i| self.cell_lane(&sweep.cells[*i].values, self.parts.validation)).collect::<ApiResult<Vec<_>>>()?;
                for (i, lane) in top.iter().zip(self.pass(lanes, None)) {
                    let found = self.stats(&lane.out).expectancy_r;
                    sweep.cells[*i].validation_n = found.as_ref().map(|e| e.n);
                    sweep.cells[*i].validation_r = found.map(|e| e.value);
                }
                self.report.sweep = Some(sweep);
            }
            Task::Ablation(first) => {
                let some: Vec<_> = ablations(&config.strategy).into_iter().skip(*first).take(CHUNK / 2).collect();
                let outs = self.on_both(|j, r| some.iter().map(|(_, s)| Lane::strategy(&j.ctx, s, j.lane_config(r))).collect())?;
                for ((text, _), out) in some.iter().zip(&outs) {
                    self.report.ablation.push(variant(&format!("Without: {text}"), "The strategy with this rule removed.".into(), out, &self.joined, balance, seed));
                }
            }
            Task::Stress => {
                let all = stress::variants(&config.costs);
                let outs = self.on_both(|j, r| {
                    all.iter()
                        .map(|v| {
                            let cfg = LaneConfig { costs: v.costs.clone(), spread_factor: v.spread_factor, ..j.lane_config(r) };
                            Lane::strategy(&j.ctx, &config.strategy, cfg)
                        })
                        .collect()
                })?;
                for (v, out) in all.iter().zip(&outs) {
                    self.report.cost_stress.push(variant(v.name, v.detail.into(), out, &self.joined, balance, seed));
                }
            }
            Task::Random(first) => {
                let p = frequency(&self.base);
                let shapes: Vec<_> = self.base.iter().flat_map(|l| l.shapes.iter().copied()).collect();
                let seeds = *first..(*first + CHUNK as u64 / 2).min(RANDOM_SEEDS);
                let outs = self.on_both(|j, r| {
                    Ok(seeds
                        .clone()
                        .map(|k| {
                            // Each seed and range gets its own stream, away from the seeds of the bootstraps.
                            let rng = Rng::new(seed ^ 0x7a6d_0000).fork(k * 2 + u64::from(r == j.parts.validation));
                            let source = Source::Random { rng, p, shapes: shapes.clone(), side: config.strategy.side };
                            Lane::new(&j.ctx, &config.strategy, source, j.lane_config(r))
                        })
                        .collect())
                })?;
                self.random.extend(outs);
            }
            Task::Simple => {
                let outs = self.on_both(|j, r| {
                    let lane = |s| Lane::new(&j.ctx, &config.strategy, s, j.lane_config(r));
                    Ok(vec![lane(Source::Hold { done: false }), lane(Source::Trend { ema: None, seen: 0 })])
                })?;
                let random = average_random(&std::mem::take(&mut self.random), &self.joined, balance, seed);
                let idle = RunOutput { bars: self.joined.bars, ..Default::default() };
                let size = "Size is about one times equity.";
                let b = &mut self.report.baselines;
                b.push(variant("No trades", "Staying out costs nothing.".into(), &idle, &self.joined, balance, seed));
                b.push(variant("Buy and hold", format!("One long position per part, held to its end. {size}"), &outs[0], &self.joined, balance, seed));
                b.push(random);
                let trend = format!("Always long above and short below the 50-bar exponential average on {}. {size}", config.strategy.base_tf.label());
                b.push(variant("Always in the trend", trend, &outs[1], &self.joined, balance, seed));
            }
            Task::Finish => self.finish(&config),
        }
        Ok(())
    }

    fn finish(&mut self, config: &ExperimentConfig) {
        let (balance, seed) = (config.starting_balance_micros, config.seed);
        if !self.fold_tests.is_empty() {
            let names: Vec<String> = (1..=self.fold_tests.len()).map(|i| format!("fold{i}")).collect();
            let parts: Vec<(&str, &RunOutput)> = names.iter().map(String::as_str).zip(&self.fold_tests).collect();
            self.report.walk_forward_total = Some(self.stats(&join(&parts, balance)));
        }
        let trades = std::mem::take(&mut self.joined.trades);
        let r = &mut self.report;
        r.monte_carlo = config.monte_carlo.as_ref().and_then(|m| monte_carlo(&trades, balance, m, seed));
        r.by_session = buckets(&trades, |t| vec![(code(&t.market_session), session_label(t.market_session).into())], seed);
        r.by_regime = buckets(&trades, |t| vec![(code(&t.regime), regime_label(t.regime).into())], seed);
        r.by_month = buckets(
            &trades,
            |t| {
                let month = iso_date(trading_date(t.exit_at))[..7].to_string();
                vec![(month.clone(), month)]
            },
            seed,
        );
        r.by_month.sort_by(|a, b| a.key.cmp(&b.key));
        r.r_histogram = r_histogram(&trades);
        r.equity = thin(&self.joined.equity, MAX_EQUITY);
        let tested = r.walk_forward_total.as_ref().or(r.segments.last().map(|s| &s.stats)).map_or(0, |s| s.n);
        if tested < 100 {
            r.warnings.push(format!("Only {tested} out-of-sample trades. At least 100 are needed before the averages mean much."));
        }
        if !config.sweep.is_empty() {
            r.warnings.push("Every part except the sweep and the walk-forward uses the strategy as written, not the sweep's winner. Walk-forward picks its values again on each fold's training window.".into());
        }
        r.trades = trades;
        if r.trades.len() > MAX_TRADES {
            r.warnings.push(format!("The list holds the first {MAX_TRADES} of {} trades. The statistics cover all of them.", r.trades.len()));
            r.trades.truncate(MAX_TRADES);
        }
    }
}

/// The name an enum has on the wire, so breakdown keys match filters elsewhere.
fn code<T: serde::Serialize>(x: &T) -> String {
    serde_json::to_value(x).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

fn session_label(s: SessionName) -> &'static str {
    match s {
        SessionName::Asia => "Asia",
        SessionName::London => "London",
        SessionName::NewYork => "New York",
        SessionName::LondonNewYork => "London and New York",
        SessionName::OffHours => "Off hours",
        SessionName::Closed => "Closed",
    }
}

fn regime_label(r: VolRegime) -> &'static str {
    match r {
        VolRegime::Quiet => "Quiet",
        VolRegime::Normal => "Normal",
        VolRegime::Elevated => "Elevated",
        VolRegime::Extreme => "Extreme",
        VolRegime::Unknown => "Unknown",
    }
}
