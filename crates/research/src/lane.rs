//! One simulated trader. The order of work on each bar is what keeps it honest:
//! 1. the broker fills orders sent at EARLIER closes, against this bar;
//! 2. the entry source looks at the bar that has now closed;
//! 3. stops are moved and new orders sent, which can only matter from the next bar.
use crate::{RunContext, RunOutput};
use traddy_broker::{BrokerEvent, PaperBroker};
use traddy_domain::*;
use traddy_signals::{SignalEngine, StateContext};
use traddy_strategy::StrategyRunner;

/// A trade idea in ticks, whoever had it.
#[derive(Debug, Clone, Copy)]
pub struct Idea {
    pub direction: Direction,
    pub entry: i64,
    pub stop: Option<i64>,
    pub target: Option<i64>,
}

/// Stop and target distance of a real signal in average true ranges, for baselines that copy the exits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub stop_atr: f64,
    pub target_atr: f64,
}

pub enum Source {
    Strategy(Box<StrategyRunner>),
    /// Coin-flip entries with chance `p` at each strategy bar while flat.
    Random { rng: Rng, p: f64, shapes: Vec<Shape>, side: SideFilter },
    /// Buys once and holds.
    Hold { done: bool },
    /// Always long above the 50-bar average and short below it.
    Trend { ema: Option<f64>, seen: u32 },
}

/// What was known when an entry was decided. Kept until the trade closes.
#[derive(Debug, Clone)]
struct Seen {
    opened_at: Ms,
    direction: Direction,
    regime: VolRegime,
    wave: Option<WaveState>,
    score: Option<f64>,
}

pub struct LaneConfig {
    pub from: Ms,
    pub to: Ms,
    pub costs: BrokerConfig,
    pub balance_micros: i64,
    /// Multiplies every spread, also those recorded in the bars.
    pub spread_factor: i32,
    /// Fills in wave state and evidence score. Costs time, so only where trades are shown.
    pub enrich: bool,
}

pub struct Lane {
    pub cfg: LaneConfig,
    pub out: RunOutput,
    /// Signals whose size rounded down to less than the smallest order.
    pub too_small: u32,
    /// Signals whose stop or target was on the wrong side of the entry.
    pub malformed: u32,
    /// Orders the broker would not take, typically because the spread already covered the stop, and one reason.
    pub refused: u32,
    pub refusal: String,
    /// Strategy-bar closes in range at which an entry was possible.
    pub flat_closes: u32,
    pub shapes: Vec<Shape>,
    pub faults: Vec<String>,
    source: Source,
    spec: StrategySpec,
    broker: PaperBroker,
    /// Data bars per strategy bar.
    ratio: u32,
    pending: Option<String>,
    pending_seen: Option<Seen>,
    seen: Vec<Seen>,
    opened: Vec<Ms>,
    bars_held: u32,
    risk_ticks: i64,
    /// A close is on its way; with latency it may take more than one bar and must not be sent twice.
    closing: bool,
    orders_sent: u32,
    done: bool,
}

/// Quantity steps so that a full stop-out, costs included, loses at most `risk_pct` of equity. Rounded down,
/// never above the largest order; 0 when even the smallest order would risk more.
pub fn size_steps(ins: &Instrument, equity_micros: i64, risk_pct: f64, stop_ticks: i64, price: f64, cost_per_step: i64) -> i64 {
    let per_step = ins.pnl_micros(stop_ticks, 1, price).abs().saturating_add(cost_per_step.max(0));
    let budget = equity_micros as f64 * risk_pct / 100.0;
    if per_step <= 0 || !budget.is_finite() || budget <= 0.0 {
        return 0;
    }
    let steps = ((budget / per_step as f64).floor() as i64).min(ins.to_steps(ins.max_qty));
    if steps < ins.to_steps(ins.min_qty).max(1) { 0 } else { steps }
}

impl Lane {
    pub fn new(ctx: &RunContext, spec: &StrategySpec, source: Source, cfg: LaneConfig) -> Self {
        let mut instrument = ctx.instrument.clone();
        let mut costs = cfg.costs.clone();
        instrument.typical_spread_ticks *= cfg.spread_factor as i64;
        costs.spread_ticks = costs.spread_ticks.map(|s| s * cfg.spread_factor as i64);
        let broker = PaperBroker::new(instrument, costs, cfg.balance_micros);
        let ratio = (spec.base_tf.minutes() / ctx.dataset.meta.base_tf.minutes()).max(1) as u32;
        let out = RunOutput {
            equity: vec![EquityPoint { t: cfg.from, equity_micros: cfg.balance_micros, drawdown_micros: 0 }],
            ..Default::default()
        };
        Self {
            cfg,
            out,
            too_small: 0,
            malformed: 0,
            refused: 0,
            refusal: String::new(),
            flat_closes: 0,
            shapes: Vec::new(),
            faults: Vec::new(),
            source,
            spec: spec.clone(),
            broker,
            ratio,
            pending: None,
            pending_seen: None,
            seen: Vec::new(),
            opened: Vec::new(),
            bars_held: 0,
            risk_ticks: 0,
            closing: false,
            orders_sent: 0,
            done: false,
        }
    }

    pub fn strategy(ctx: &RunContext, spec: &StrategySpec, cfg: LaneConfig) -> ApiResult<Self> {
        let runner = StrategyRunner::new(spec.clone(), &ctx.instrument, ctx.dataset.meta.base_tf)?;
        Ok(Self::new(ctx, spec, Source::Strategy(Box::new(runner)), cfg))
    }

    pub fn spec(&self) -> &StrategySpec {
        &self.spec
    }

    /// One closed bar, after the engine has seen it. `next` is the open time of the following bar, if any.
    pub fn step(&mut self, bar: &Bar, next: Option<Ms>, engine: &SignalEngine, ctx: &RunContext) {
        if self.done {
            return;
        }
        let tf = ctx.dataset.meta.base_tf;
        let now = bar.t + tf.ms();
        let active = bar.t >= self.cfg.from && bar.t < self.cfg.to;
        if active {
            let mut priced = *bar;
            priced.s = priced.s.saturating_mul(self.cfg.spread_factor);
            let events = self.broker.on_bar(&priced, tf);
            self.absorb(events, ctx);
        }
        let flat = self.broker.positions().is_empty() && self.pending.is_none();
        let closes = self.spec.base_tf.open_of(now) == now || self.ratio == 1;
        let idea = self.look(bar, closes, flat && active, engine, ctx);
        if !active {
            return;
        }
        let last = next.is_none_or(|t| t >= self.cfg.to);
        self.out.bars += 1;
        if !self.broker.positions().is_empty() {
            self.out.bars_in_position += 1;
            self.bars_held += 1;
            if !last {
                self.manage(bar, now, engine, ctx);
            }
        }
        self.flat_closes += u32::from(flat && closes);
        if let Some(idea) = idea {
            self.out.signals += 1;
            if !last {
                self.act(idea, now, engine, ctx);
            }
        }
        if last {
            let events = self.broker.settle(ExitReason::SessionEnd);
            self.absorb(events, ctx);
            (self.out.entry_orders, self.out.filled_entries) = self.broker.entry_counts();
            self.done = true;
        }
        self.mark(now, last);
    }

    /// Equity is stored only when it changed; flat stretches carry their last value.
    fn mark(&mut self, now: Ms, force: bool) {
        let equity = self.broker.account().equity_micros;
        if force || self.out.equity.last().is_none_or(|p| p.equity_micros != equity) {
            self.out.equity.push(EquityPoint { t: now, equity_micros: equity, drawdown_micros: self.broker.account().drawdown_micros });
        }
    }

    fn look(&mut self, bar: &Bar, closes: bool, flat: bool, engine: &SignalEngine, ctx: &RunContext) -> Option<Idea> {
        let ins = &ctx.instrument;
        match &mut self.source {
            Source::Strategy(runner) => runner.on_bar(bar, engine, &ctx.news).map(|s| Idea {
                direction: s.direction,
                entry: ins.to_ticks(s.entry),
                stop: Some(ins.to_ticks(s.stop)),
                target: Some(ins.to_ticks(s.target)),
            }),
            Source::Random { rng, p, shapes, side } => {
                if !closes || !flat || shapes.is_empty() || rng.f64() >= *p {
                    return None;
                }
                let atr = engine.atr(self.spec.base_tf)? / ins.tick_size;
                let shape = shapes[rng.below(shapes.len() as u64) as usize];
                let direction = match side {
                    SideFilter::Long => Direction::Long,
                    SideFilter::Short => Direction::Short,
                    SideFilter::Both if rng.below(2) == 0 => Direction::Long,
                    SideFilter::Both => Direction::Short,
                };
                let ticks = |x: f64| ((x * atr).round() as i64).max(1) * direction.sign();
                Some(Idea { direction, entry: bar.c, stop: Some(bar.c - ticks(shape.stop_atr)), target: Some(bar.c + ticks(shape.target_atr)) })
            }
            Source::Hold { done } => {
                if *done || !flat {
                    return None;
                }
                *done = true;
                Some(Idea { direction: Direction::Long, entry: bar.c, stop: None, target: None })
            }
            Source::Trend { ema, seen } => {
                if !closes {
                    return None;
                }
                let c = bar.c as f64;
                let e = ema.map_or(c, |e| e + (c - e) * 2.0 / 51.0);
                *ema = Some(e);
                *seen += 1;
                if *seen < 50 || c == e {
                    return None;
                }
                let direction = if c > e { Direction::Long } else { Direction::Short };
                let held = self.broker.positions().first().map(|p| p.direction);
                (held != Some(direction)).then_some(Idea { direction, entry: bar.c, stop: None, target: None })
            }
        }
    }

    /// Sends an entry for an idea, unless a rule forbids it.
    fn act(&mut self, idea: Idea, now: Ms, engine: &SignalEngine, ctx: &RunContext) {
        let trend = matches!(self.source, Source::Trend { .. });
        if self.pending.is_some() {
            return;
        }
        if let Some(p) = self.broker.positions().first() {
            // One position at a time. Only the always-in baseline turns around.
            if !trend {
                return;
            }
            let id = p.id.clone();
            if let Err(e) = self.broker.close(&id, None, ExitReason::Manual, now) {
                self.fault(e.message);
            }
        }
        let managed = matches!(self.source, Source::Strategy(_) | Source::Random { .. });
        if let Some(max) = self.spec.management.max_trades_per_day.filter(|_| managed) {
            let day = trading_day_start(now);
            if self.opened.iter().rev().take_while(|t| **t >= day).count() as u32 >= max {
                return;
            }
        }
        let ins = &ctx.instrument;
        let price = ins.to_price(idea.entry);
        let equity = self.broker.account().equity_micros;
        let steps = if let Some(stop) = idea.stop {
            let risk = (idea.entry - stop) * idea.direction.sign();
            if risk <= 0 || idea.target.is_some_and(|t| (t - idea.entry) * idea.direction.sign() <= 0) {
                self.malformed += 1;
                return;
            }
            size_steps(ins, equity, self.spec.risk_pct, risk, price, self.broker.estimate_cost(ins.qty_step, price))
        } else {
            // Without a stop there is no risk to size from: hold about one times equity, at least one order.
            let per_step = ins.notional_micros(price, 1).max(1);
            (equity / per_step).clamp(ins.to_steps(ins.min_qty).max(1), ins.to_steps(ins.max_qty).max(1))
        };
        if steps <= 0 {
            self.too_small += 1;
            return;
        }
        let (kind, order_price, expires) = match (&self.spec.entry, &self.source) {
            (EntryRule::Limit { expires_bars, .. }, Source::Strategy(_)) => (OrderType::Limit, Some(price), Some(expires_bars.saturating_mul(self.ratio))),
            (EntryRule::Stop { expires_bars, .. }, Source::Strategy(_)) => (OrderType::Stop, Some(price), Some(expires_bars.saturating_mul(self.ratio))),
            _ => (OrderType::Market, None, None),
        };
        self.orders_sent += 1;
        let request = OrderRequest {
            client_key: format!("e{}", self.orders_sent),
            side: Side::of(idea.direction),
            kind,
            qty: ins.to_qty(steps),
            price: order_price,
            stop_loss: idea.stop.map(|s| ins.to_price(s)),
            take_profit: idea.target.map(|t| ins.to_price(t)),
            expires_bars: expires,
            setup: Some(self.spec.name.clone()),
            note: None,
            proposal_id: None,
        };
        match self.broker.submit(&request, now) {
            Ok((order, _)) if order.state.is_open() => {
                self.pending = Some(order.id);
                self.pending_seen = Some(self.see(idea.direction, now, engine, ctx));
                if let (Some(stop), Some(target), Some(atr)) = (idea.stop, idea.target, engine.atr(self.spec.base_tf)) {
                    let atr = atr / ins.tick_size;
                    if atr > 0.0 {
                        self.shapes.push(Shape {
                            stop_atr: (idea.entry - stop).abs() as f64 / atr,
                            target_atr: (target - idea.entry).abs() as f64 / atr,
                        });
                    }
                }
            }
            Ok((order, _)) => self.refuse(order.reject_reason.unwrap_or_default()),
            Err(e) => self.refuse(e.message),
        }
    }

    fn refuse(&mut self, why: String) {
        self.refused += 1;
        self.refusal = why;
    }

    fn see(&self, direction: Direction, now: Ms, engine: &SignalEngine, ctx: &RunContext) -> Seen {
        let mut seen = Seen { opened_at: 0, direction, regime: engine.volatility().regime, wave: None, score: None };
        if self.cfg.enrich {
            let state = StateContext {
                dataset_id: ctx.dataset.meta.id.clone(),
                provenance: ctx.dataset.meta.provenance,
                now,
                live: false,
                max_quote_age_ms: None,
                news: ctx.news.context(now, ctx.signals.news_blackout_min),
                correlations: Vec::new(),
                blockers: Vec::new(),
            };
            seen.wave = Some(engine.wave().state);
            seen.score = Some(engine.evidence(Some(direction), &state).score);
        }
        seen
    }

    /// Moves stops (only ever tighter) and applies the time stop, from what this close shows.
    fn manage(&mut self, bar: &Bar, now: Ms, engine: &SignalEngine, ctx: &RunContext) {
        if !matches!(self.source, Source::Strategy(_) | Source::Random { .. }) {
            return;
        }
        if self.closing {
            return;
        }
        let Some(p) = self.broker.positions().first() else { return };
        let (ins, m, sign) = (&ctx.instrument, &self.spec.management, p.direction.sign());
        if let Some(bars) = m.time_stop_bars.filter(|b| self.bars_held >= b.saturating_mul(self.ratio)) {
            let id = p.id.clone();
            if bars > 0 {
                self.closing = true;
                if let Err(e) = self.broker.close(&id, None, ExitReason::TimeStop, now) {
                    self.fault(e.message);
                }
                return;
            }
        }
        let entry = ins.to_ticks(p.avg_price);
        let current = p.stop_loss.map(|s| ins.to_ticks(s));
        // "Better" compares in the trade's direction, so one rule serves long and short.
        let better = |a: i64, b: Option<i64>| b.is_none_or(|b| (a - b) * sign > 0);
        let mut stop = current;
        if let Some(r) = m.breakeven_at_r {
            let best = if sign > 0 { bar.h } else { bar.l };
            let reached = self.risk_ticks > 0 && ((best - entry) * sign) as f64 >= r * self.risk_ticks as f64;
            // A stop beyond the market would be a disguised market exit, so price must still be past the entry.
            if reached && (bar.c - entry) * sign > 0 && better(entry, stop) {
                stop = Some(entry);
            }
        }
        if let (Some(k), Some(atr)) = (m.trail_atr, engine.atr(self.spec.base_tf)) {
            let candidate = bar.c - ((k * atr / ins.tick_size).round() as i64).max(1) * sign;
            if better(candidate, stop) {
                stop = Some(candidate);
            }
        }
        if stop != current {
            let (id, target) = (p.id.clone(), p.take_profit);
            if let Err(e) = self.broker.modify(&id, None, stop.map(|s| ins.to_price(s)), target, now) {
                self.fault(e.message);
            }
        }
    }

    fn absorb(&mut self, events: Vec<BrokerEvent>, ctx: &RunContext) {
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                BrokerEvent::Opened(p) => {
                    self.opened.push(p.opened_at);
                    self.bars_held = 0;
                    self.closing = false;
                    let ins = &ctx.instrument;
                    self.risk_ticks = p.stop_loss.map_or(0, |s| (ins.to_ticks(p.avg_price) - ins.to_ticks(s)).abs());
                    if let Some(mut seen) = self.pending_seen.take() {
                        seen.opened_at = p.opened_at;
                        self.seen.push(seen);
                    }
                }
                BrokerEvent::Closed(trade) => {
                    let trade = self.enrich(*trade, ctx);
                    self.out.trades.push(trade);
                }
                BrokerEvent::Halted(why) => self.fault(why),
                BrokerEvent::Order(_) | BrokerEvent::Fill(_) => {}
            }
        }
        if let Some(id) = &self.pending
            && !self.broker.orders().iter().rev().find(|o| o.id == *id).is_some_and(|o| o.state.is_open())
        {
            self.pending = None;
            self.pending_seen = None;
        }
    }

    fn enrich(&mut self, mut t: Trade, ctx: &RunContext) -> Trade {
        t.source = TradeSource::Backtest;
        t.provenance = ctx.dataset.meta.provenance;
        t.dataset_id = Some(ctx.dataset.meta.id.clone());
        t.market_session = session_at(t.entry_at);
        t.news_minutes = ctx.news.minutes_to_nearest(t.entry_at);
        if t.setup.is_none() {
            t.setup = Some(self.spec.name.clone());
        }
        if let Some(i) = self.seen.iter().position(|s| s.opened_at == t.entry_at && s.direction == t.direction) {
            // Partial closes share one entry, so the note stays until another position replaces it.
            let s = &self.seen[i];
            (t.regime, t.wave_state, t.evidence_score) = (s.regime, s.wave, s.score);
            self.seen.drain(..i);
        }
        t
    }

    fn fault(&mut self, why: String) {
        if self.faults.len() < 5 && !self.faults.contains(&why) {
            self.faults.push(why);
        }
    }
}
