//! Runs one strategy bar by bar.
use crate::eval::{Scope, fmt_price};
use crate::indicators::TfState;
use crate::view::MarketView;
use crate::{describe, validate, walk};
use traddy_domain::*;
use traddy_signals::SignalEngine;

/// A stop closer than this is inside normal price noise and would be hit by the spread alone.
const MIN_STOP_TICKS: i64 = 2;

/// Evaluates one strategy bar by bar.
pub struct StrategyRunner {
    spec: StrategySpec,
    instrument: Instrument,
    /// One per bar length the strategy uses, shortest first.
    states: Vec<TfState>,
    /// Open time of the last strategy bar already judged.
    judged: Option<Ms>,
    last: Option<StrategySignal>,
}

impl StrategyRunner {
    /// `base_tf` is the bar length of the data. Fails when the strategy has errors or needs shorter bars.
    pub fn new(spec: StrategySpec, instrument: &Instrument, base_tf: Tf) -> ApiResult<Self> {
        let problems: Vec<String> = validate::validate_for_data(&spec, base_tf)
            .into_iter()
            .filter(|i| i.level == IssueLevel::Error)
            .map(|i| format!("{}: {}", i.at, i.message))
            .collect();
        if !problems.is_empty() {
            return Err(ApiError::invalid(format!("The strategy cannot run. {}", problems.join(" ")))
                .hint("Fix the errors listed in the strategy editor, then run it again."));
        }
        if !(instrument.tick_size.is_finite() && instrument.tick_size > 0.0) {
            return Err(ApiError::invalid(format!("{} has no usable tick size.", instrument.symbol))
                .hint("Correct the tick size in the instrument's settings."));
        }
        let mut states: Vec<TfState> = walk::all_tfs(&spec).into_iter().map(TfState::new).collect();
        walk::each(&spec.entry_when, &mut |r, _, _| {
            let Some(s) = walk::tf_of(&r.when).and_then(|tf| states.iter_mut().find(|s| s.tf == tf)) else { return };
            match r.when {
                Condition::MaSide { kind: MaKind::Ema, length, .. } => s.need_ema(length),
                Condition::MaCross { kind: MaKind::Ema, fast, slow, .. } => {
                    s.need_ema(fast);
                    s.need_ema(slow);
                }
                Condition::Rsi { length, .. } => s.need_rsi(length),
                _ => {}
            }
        });
        Ok(Self { spec, instrument: instrument.clone(), states, judged: None, last: None })
    }

    pub fn spec(&self) -> &StrategySpec {
        &self.spec
    }

    /// Call after `engine.on_bar(bar)`. Returns a signal when a `base_tf` bar of the strategy just closed and all
    /// conditions hold. The signal is actionable from the next bar.
    pub fn on_bar(&mut self, _bar: &Bar, engine: &SignalEngine, news: &NewsIndex) -> Option<StrategySignal> {
        self.step(engine, news)
    }

    /// Every rule's answer at the last closed bar.
    pub fn trace(&self, direction: Direction, engine: &SignalEngine, news: &NewsIndex) -> TraceReport {
        self.trace_view(direction, engine, news)
    }

    pub(crate) fn step(&mut self, market: &dyn MarketView, news: &NewsIndex) -> Option<StrategySignal> {
        for s in &mut self.states {
            s.feed(market.bars(s.tf), market.swings(s.tf), &self.instrument);
        }
        self.last = None;
        let tf = self.spec.base_tf;
        let bar = *self.states.iter().find(|s| s.tf == tf)?.last()?;
        if self.judged.is_some_and(|t| t >= bar.t) {
            return None;
        }
        self.judged = Some(bar.t);
        // A gap can leave a bar unfinished until much later. Its prices are then too old to act on.
        // (The day the clocks go forward is an hour short, so closing "early" is fine.)
        if market.clock() - (bar.t + tf.ms()) >= tf.ms() {
            return None;
        }
        let scope = self.scope(market, news);
        let holds = |d: Direction| self.allowed(d) && scope.rule(&self.spec.entry_when, d) == Some(true);
        let direction = match (holds(Direction::Long), holds(Direction::Short)) {
            (true, false) => Direction::Long,
            (false, true) => Direction::Short,
            // Both at once means the rules do not decide, and undecided is no trade.
            _ => return None,
        };
        self.last = self.signal(&scope, direction, &bar);
        self.last.clone()
    }

    fn scope<'a>(&'a self, market: &'a dyn MarketView, news: &'a NewsIndex) -> Scope<'a> {
        Scope { states: &self.states, base_tf: self.spec.base_tf, instrument: &self.instrument, market, news }
    }

    fn allowed(&self, d: Direction) -> bool {
        match self.spec.side {
            SideFilter::Both => true,
            SideFilter::Long => d == Direction::Long,
            SideFilter::Short => d == Direction::Short,
        }
    }

    fn atr(&self, tf: Tf) -> Option<f64> {
        self.states.iter().find(|s| s.tf == tf)?.atr()
    }

    /// Prices for a trade, or nothing when any part of it cannot be worked out. All arithmetic is in ticks
    /// counted in the trade direction, so longs and shorts share one formula.
    fn signal(&self, scope: &Scope, direction: Direction, bar: &Bar) -> Option<StrategySignal> {
        let sign = direction.sign();
        let s = sign as f64;
        // Rounds away from (`up`) or towards the losing side, in the trade's own direction.
        let up = |x: f64| (x - 1e-6).ceil() as i64;
        let down = |x: f64| (x + 1e-6).floor() as i64;
        let close = bar.c as f64 * s;
        let base_atr = || self.atr(self.spec.base_tf);
        let offset = |k: f64| if k == 0.0 { Some(0.0) } else { Some(k * base_atr()?) };
        let entry = match self.spec.entry {
            EntryRule::Market {} => bar.c * sign,
            EntryRule::Limit { offset_atr, .. } => down(close - offset(offset_atr)?),
            EntryRule::Stop { offset_atr, .. } => up(close + offset(offset_atr)?),
        };
        let beyond = |price: f64, buffer: f64, atr: Option<f64>| -> Option<i64> {
            let room = if buffer == 0.0 { 0.0 } else { buffer * atr? };
            Some(down((self.instrument.to_ticks(price) * sign) as f64 - room))
        };
        let stop = match self.spec.stop {
            StopRule::Atr { tf, multiple } => down(entry as f64 - multiple * self.atr(tf)?),
            StopRule::Swing { tf, buffer_atr } => {
                let kind = if sign > 0 { SwingKind::Low } else { SwingKind::High };
                let clock = scope.market.clock();
                let swing = scope.market.swings(tf).iter().rev().find(|w| w.kind == kind && w.confirmed_at <= clock)?;
                beyond(swing.price, buffer_atr, self.atr(tf))?
            }
            StopRule::WaveCorrection { buffer_atr } => {
                let leg = scope.market.wave().leg.as_ref().filter(|l| l.direction == direction)?;
                beyond(leg.correction_price?, buffer_atr, scope.market.wave_atr().map(|a| a / self.instrument.tick_size))?
            }
        };
        let risk = entry - stop;
        if risk < MIN_STOP_TICKS {
            return None;
        }
        let r = match self.spec.target {
            TargetRule::RMultiple { r } | TargetRule::NextLevel { min_r: r } => r,
        };
        let plain = entry + up(r * risk as f64).max(1);
        let target = match self.spec.target {
            TargetRule::RMultiple { .. } => plain,
            TargetRule::NextLevel { .. } => scope
                .market
                .levels()
                .iter()
                .filter(|l| l.status != LevelStatus::Broken && l.invalidated_at.is_none() && l.created_at <= scope.market.clock())
                .map(|l| self.instrument.to_ticks(l.price) * sign)
                .filter(|t| *t >= plain)
                .min()
                .unwrap_or(plain),
        };
        let (entry, stop, target) = (entry * sign, stop * sign, target * sign);
        if entry <= 0 || stop <= 0 || target <= 0 {
            return None;
        }
        let mut rule_ids = Vec::new();
        scope.passing(&self.spec.entry_when, direction, &mut rule_ids);
        Some(StrategySignal {
            at: scope.market.clock(),
            direction,
            entry: self.instrument.to_price(entry),
            stop: self.instrument.to_price(stop),
            target: self.instrument.to_price(target),
            rule_ids,
        })
    }

    pub(crate) fn trace_view(&self, direction: Direction, market: &dyn MarketView, news: &NewsIndex) -> TraceReport {
        let scope = self.scope(market, news);
        let at = market.clock();
        let mut rules = Vec::new();
        walk::each(&self.spec.entry_when, &mut |r, depth, _| {
            let pass = scope.rule(r, direction);
            let observed = match &r.when {
                Condition::All { rules } | Condition::Any { rules } => {
                    let n = rules.iter().filter(|c| scope.rule(c, direction) == Some(true)).count();
                    format!("{n} of {} hold.", rules.len())
                }
                Condition::Not { .. } => match pass {
                    Some(true) => "The rule inside does not hold.".into(),
                    Some(false) => "The rule inside holds.".into(),
                    None => "The rule inside has no answer yet.".into(),
                },
                leaf => scope.leaf(leaf, direction, true).observed,
            };
            rules.push(RuleTrace {
                rule_id: r.id.clone(),
                label: describe::describe_for(&r.when, direction),
                depth: depth - 1,
                pass: pass == Some(true),
                observed,
            });
        });
        let signal = self.last.clone().filter(|s| s.at == at && s.direction == direction);
        if let Some(s) = &signal
            && let Some(first) = rules.first_mut()
        {
            let p = |x: f64| fmt_price(&self.instrument, x / self.instrument.tick_size);
            first.observed = format!("{} Entry {}, stop {}, target {}.", first.observed, p(s.entry), p(s.stop), p(s.target));
        }
        TraceReport { at, direction, fired: signal.is_some(), rules, signal }
    }
}
