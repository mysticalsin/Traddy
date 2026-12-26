//! The part of a session that changes: account, orders, proposals and events. It is worked out from bars and
//! actions alone, so running the same ones again gives the same result.
use super::record::*;
use super::world::World;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use traddy_broker::{BrokerEvent, PaperBroker};
use traddy_domain::*;
use traddy_risk::Breaker;
use traddy_signals::{SignalConfig, SignalEngine};
use traddy_strategy::StrategyRunner;

const KEEP_EVENTS: usize = 200;
const KEEP_POINTS: usize = 480;
/// Older proposals remain in the review log and in the state hash.
const KEEP_PROPOSALS: usize = 30;

/// What never changes in a session.
pub(crate) struct Setup {
    pub id: String,
    pub live: bool,
    pub dataset_id: String,
    pub provenance: Provenance,
    pub tf: Tf,
    pub config: SessionConfig,
    /// The contract the books are kept in, as it was at the start.
    pub instrument: Instrument,
    pub spec: Option<StrategySpec>,
    pub first: usize,
    pub start: usize,
}

/// Engines that only look at prices. Nothing a trader does changes them, apart from the marks.
pub(crate) struct Signals {
    pub engine: SignalEngine,
    pub runner: Option<StrategyRunner>,
}

impl Signals {
    pub fn new(setup: &Setup, instrument: &Instrument, config: &SignalConfig) -> ApiResult<Signals> {
        let runner = setup.spec.clone().map(|s| StrategyRunner::new(s, instrument, setup.tf)).transpose()?;
        Ok(Signals { engine: SignalEngine::new(instrument, setup.tf, config.clone()), runner })
    }

    pub fn feed(&mut self, bar: &Bar, news: &NewsIndex) -> (Vec<WaveTransition>, Option<StrategySignal>) {
        let moves = self.engine.on_bar(bar);
        let signal = self.runner.as_mut().and_then(|r| r.on_bar(bar, &self.engine, news));
        (moves, signal)
    }
}

/// The market when an order was placed, for the journal.
#[derive(Debug, Clone)]
struct Seen {
    regime: VolRegime,
    wave: WaveState,
    score: f64,
    news_minutes: Option<i32>,
}

/// How a strategy's position is looked after.
#[derive(Debug, Clone, Default)]
struct Care {
    bars: u32,
    risk_ticks: i64,
    closing: bool,
}

#[derive(Clone)]
pub(crate) struct Core {
    pub setup: Arc<Setup>,
    pub facts: Facts,
    pub news: Arc<NewsIndex>,
    pub account: Option<Arc<AccountFacts>>,
    /// Bars used so far, counted from the start of the dataset.
    pub done: usize,
    pub clock: Ms,
    /// Real time of the last action or arrival. Only live sessions use it, for the age of prices.
    pub now: Ms,
    pub last: Option<Bar>,
    pub broker: PaperBroker,
    pub breaker: Breaker,
    pub proposals: Vec<Arc<Proposal>>,
    proposed: u32,
    pub trades: Vec<Arc<Trade>>,
    seen: BTreeMap<String, Seen>,
    care: BTreeMap<String, Care>,
    pub events: VecDeque<SessionEvent>,
    seq: u32,
    points: Vec<EquityPoint>,
    stride: usize,
    ticks: usize,
    /// Bars after which a proposal was made for the current wave.
    pub marks: Vec<usize>,
    /// Hash over everything that ever happened, each step including the one before.
    trail: String,
    pub status: SessionStatus,
    in_blackout: bool,
    /// First thing since the last look that a trader may want to stop for.
    pub noticed: Option<String>,
    pub needs_decision: Option<String>,
}

impl Core {
    pub fn new(setup: Arc<Setup>, facts: Facts, news: Arc<NewsIndex>, account: Option<Arc<AccountFacts>>) -> Core {
        let broker = PaperBroker::new(setup.instrument.clone(), setup.config.broker.clone(), setup.config.starting_balance_micros);
        Core {
            done: setup.first,
            clock: 0,
            now: 0,
            last: None,
            broker,
            breaker: Breaker::default(),
            proposals: Vec::new(),
            proposed: 0,
            trades: Vec::new(),
            seen: BTreeMap::new(),
            care: BTreeMap::new(),
            events: VecDeque::new(),
            seq: 0,
            points: Vec::new(),
            stride: 1,
            ticks: 0,
            marks: Vec::new(),
            trail: String::new(),
            status: SessionStatus::Active,
            in_blackout: false,
            noticed: None,
            needs_decision: None,
            setup,
            facts,
            news,
            account,
        }
    }

    // ---- bars --------------------------------------------------------------------------------------------------

    /// One closed bar. Orders made before it can fill in it; whatever is decided here can fill from the next bar on.
    pub fn bar(&mut self, bar: &Bar, sig: &mut Signals, w: &mut World) -> ApiResult<()> {
        let (moves, signal) = sig.feed(bar, &self.news);
        self.done += 1;
        self.clock = bar.t + self.setup.tf.ms();
        self.last = Some(*bar);
        if self.done <= self.setup.start {
            return Ok(());
        }
        let closed = self.trades.len();
        let happened = self.broker.on_bar(bar, self.setup.tf);
        self.absorb(happened, w)?;
        for m in &moves {
            self.wave_event(m);
        }
        self.manage(bar, sig);
        self.expire();
        self.watch_news();
        // A closed trade uses up a firm's limits, which only the full check knows.
        self.guard(sig, self.account.is_some() && self.trades.len() > closed);
        if moves.iter().any(|m| m.to == WaveState::WaveConfirmed) && sig.runner.is_none() {
            self.propose_wave(sig, w)?;
        }
        if let Some(s) = signal {
            self.propose_signal(&s, sig, w)?;
        }
        self.point();
        Ok(())
    }

    fn wave_event(&mut self, m: &WaveTransition) {
        let side = m.direction.map_or("", |d| if d == Direction::Long { "Long wave: " } else { "Short wave: " });
        let (title, how) = match m.to {
            WaveState::IndicationCandidate => ("possible indication", Severity::Info),
            WaveState::IndicationConfirmed => ("indication confirmed", Severity::Info),
            WaveState::CorrectionPending => ("waiting for the correction", Severity::Info),
            WaveState::CorrectionObserved => ("correction seen", Severity::Info),
            WaveState::ContinuationPending => ("waiting for the continuation", Severity::Info),
            WaveState::WaveConfirmed => ("wave confirmed", Severity::Good),
            WaveState::PaperProposal => ("paper proposal made", Severity::Good),
            WaveState::Abstain => ("standing aside", Severity::Warn),
            WaveState::RangeOrNoise | WaveState::Unknown => ("looking for a new wave", Severity::Info),
        };
        self.event("wave", format!("{side}{title}"), m.reason.clone(), how, None);
    }

    /// What the broker reports, turned into events, trades and memory.
    pub fn absorb(&mut self, happened: Vec<BrokerEvent>, w: &mut World) -> ApiResult<()> {
        for e in happened {
            match e {
                BrokerEvent::Order(o) => {
                    self.log(&o);
                    self.order_event(&o);
                }
                BrokerEvent::Fill(f) => {
                    self.log(&f);
                    let verb = if f.side == Side::Buy { "Bought" } else { "Sold" };
                    let title = format!("{verb} {} {} at {}", f.qty, self.setup.instrument.qty_label, f.price);
                    self.event("fill", title, f.reason.clone(), Severity::Info, Some(f.order_id.clone()));
                }
                BrokerEvent::Opened(p) => {
                    self.log(&p);
                    if p.proposal_id.is_some() && self.setup.spec.is_some() {
                        let i = &self.setup.instrument;
                        let risk_ticks = p.stop_loss.map_or(0, |s| (i.to_ticks(p.avg_price) - i.to_ticks(s)).abs());
                        self.care.insert(p.id.clone(), Care { bars: 0, risk_ticks, closing: false });
                    }
                }
                BrokerEvent::Closed(t) => self.closed(*t, w)?,
                BrokerEvent::Halted(why) => {
                    self.log(&why);
                    self.status = SessionStatus::Halted;
                    self.breaker.on_fault(&why, self.clock);
                    self.event("risk", "Session halted".into(), format!("{why} Nothing new can be opened. Closing still works."), Severity::Bad, None);
                }
            }
        }
        Ok(())
    }

    fn order_event(&mut self, o: &Order) {
        if !matches!(o.role, OrderRole::Entry | OrderRole::Close) {
            return;
        }
        let (word, how) = match o.state {
            OrderState::Canceled => ("cancelled", Severity::Info),
            OrderState::Expired => ("expired", Severity::Info),
            OrderState::Rejected => ("rejected", Severity::Warn),
            OrderState::Unknown => ("in an unknown state", Severity::Bad),
            _ => return,
        };
        let why = o.reject_reason.clone().or_else(|| o.history.last().map(|h| h.note.clone())).unwrap_or_default();
        self.event("order", format!("Order {} {word}", o.id), why, how, Some(o.id.clone()));
    }

    fn closed(&mut self, mut t: Trade, w: &mut World) -> ApiResult<()> {
        let seen = self.broker.orders().iter().find(|o| o.role == OrderRole::Entry && o.position_id.as_deref() == Some(t.id.as_str())).and_then(|o| self.seen.get(&o.id));
        if let Some(s) = seen {
            t.regime = s.regime;
            t.wave_state = Some(s.wave);
            t.evidence_score = Some(s.score);
            t.news_minutes = s.news_minutes;
        }
        self.care.remove(&t.id);
        let position = t.id.clone();
        t.id = format!("{}-{}", self.setup.id, t.id);
        t.source = TradeSource::Paper;
        t.provenance = self.setup.provenance;
        t.session_id = Some(self.setup.id.clone());
        t.account_id = self.setup.config.account_id.clone();
        t.dataset_id = Some(self.setup.dataset_id.clone());
        t.market_session = session_at(t.entry_at);
        self.breaker.on_trade(t.net_micros, self.clock);
        self.log(&t);
        let r = t.r.map_or(String::new(), |r| format!(" ({r:+.2} R)"));
        let how = if t.net_micros > 0 { Severity::Good } else if t.net_micros < 0 { Severity::Bad } else { Severity::Info };
        let side = if t.direction == Direction::Long { "long" } else { "short" };
        let detail = format!("The {side} from {} was closed at {}: {}.", t.entry_price, t.exit_price, exit_word(t.exit_reason));
        self.event("trade", format!("Trade closed: {:+.2}{r}", t.net_micros as f64 / 1e6), detail, how, Some(position));
        let trip = self.breaker.view(self.clock);
        if trip.tripped {
            self.event("risk", "Circuit breaker tripped".into(), trip.reason.unwrap_or_default(), Severity::Bad, None);
        }
        // The journal and memory name the market, so a blind session's trades arrive there when it is finished.
        if !self.setup.config.blind {
            w.trade(&self.setup, &t)?;
        }
        self.trades.push(Arc::new(t));
        Ok(())
    }

    /// Break-even, trailing stop and time stop of the strategy. A stop only ever moves closer.
    fn manage(&mut self, bar: &Bar, sig: &Signals) {
        let Some(spec) = self.setup.spec.clone() else { return };
        let ratio = (spec.base_tf.minutes() / self.setup.tf.minutes()).max(1) as u32;
        let (i, m) = (&self.setup.instrument.clone(), &spec.management);
        for p in self.broker.positions().to_vec() {
            let Some(care) = self.care.get_mut(&p.id) else { continue };
            // The bar it opened in is not one it was held for.
            if p.opened_at < bar.t {
                care.bars += 1;
            }
            if care.closing {
                continue;
            }
            if m.time_stop_bars.is_some_and(|n| n > 0 && care.bars >= n.saturating_mul(ratio)) {
                care.closing = self.broker.close(&p.id, None, ExitReason::TimeStop, self.clock).is_ok();
                self.event("order", "Time stop".into(), "The position was held as long as the strategy allows and is being closed.".into(), Severity::Info, Some(p.id));
                continue;
            }
            let sign = p.direction.sign();
            let entry = i.to_ticks(p.avg_price);
            let current = p.stop_loss.map(|s| i.to_ticks(s));
            let better = |a: i64, b: Option<i64>| b.is_none_or(|b| (a - b) * sign > 0);
            let mut stop = current;
            if let Some(r) = m.breakeven_at_r {
                let best = if sign > 0 { bar.h } else { bar.l };
                let reached = care.risk_ticks > 0 && ((best - entry) * sign) as f64 >= r * care.risk_ticks as f64;
                if reached && (bar.c - entry) * sign > 0 && better(entry, stop) {
                    stop = Some(entry);
                }
            }
            if let (Some(k), Some(atr)) = (m.trail_atr, sig.engine.atr(spec.base_tf)) {
                let candidate = bar.c - ((k * atr / i.tick_size).round() as i64).max(1) * sign;
                if better(candidate, stop) {
                    stop = Some(candidate);
                }
            }
            if stop != current
                && let Some(s) = stop
                && self.broker.modify(&p.id, None, Some(i.to_price(s)), None, self.clock).is_ok()
            {
                self.log(&(&p.id, s));
                self.event("order", format!("Stop moved to {}", i.to_price(s)), "The strategy moved the protective stop closer.".into(), Severity::Info, Some(p.id));
            }
        }
    }

    fn watch_news(&mut self) {
        let Some(window) = self.facts.limits.news_blackout_min.filter(|w| *w > 0) else {
            self.in_blackout = false;
            return;
        };
        let near = self.news.near(self.clock, window, window, Impact::High).cloned();
        if let Some(e) = near.as_ref().filter(|_| !self.in_blackout) {
            self.event("news", format!("News window: {}", e.title), format!("No new trade within {window} minutes of this release."), Severity::Warn, Some(e.event_id.clone()));
        }
        self.in_blackout = near.is_some();
    }

    /// Waiting entries would open risk later without anyone looking, so they are cancelled as soon as they no longer
    /// fit the limits. `changed` means that a limit or another fact is new.
    pub fn guard(&mut self, sig: &Signals, changed: bool) {
        if self.waiting().next().is_none() {
            return;
        }
        if !(changed || self.in_blackout || self.breaker.view(self.clock).tripped || self.broker.halted().is_some() || self.overspent()) {
            return;
        }
        for o in self.waiting().cloned().collect::<Vec<_>>() {
            let d = self.gate(&again(&o, o.price, o.stop_loss), Some(&o.id), sig, self.now);
            if d.allowed {
                continue;
            }
            if let Ok(o) = self.broker.cancel(&o.id, self.clock) {
                self.log(&o);
                let why = d.reasons.first().cloned().unwrap_or_default();
                self.event("risk", format!("Waiting order {} cancelled", o.id), why, Severity::Warn, Some(o.id));
            }
        }
    }

    fn point(&mut self) {
        let a = self.broker.account();
        let p = EquityPoint { t: self.clock, equity_micros: a.equity_micros, drawdown_micros: a.drawdown_micros };
        if self.ticks.is_multiple_of(self.stride) {
            self.points.push(p);
        }
        self.ticks += 1;
        if self.points.len() >= KEEP_POINTS {
            let mut keep = false;
            self.points.retain(|_| {
                keep = !keep;
                keep
            });
            self.stride *= 2;
        }
    }

    pub fn equity(&self) -> Vec<EquityPoint> {
        let a = self.broker.account();
        let mut out = self.points.clone();
        if out.last().is_none_or(|p| p.t < self.clock) {
            out.push(EquityPoint { t: self.clock, equity_micros: a.equity_micros, drawdown_micros: a.drawdown_micros });
        }
        out
    }

    // ---- actions -------------------------------------------------------------------------------------------------

    /// Applies one recorded action. The same call serves the first time and every replay.
    pub fn apply(&mut self, action: &Action, at: Ms, sig: &Signals, w: &mut World) -> ApiResult<Option<OrderOutcome>> {
        self.now = at;
        let mut outcome = None;
        match action {
            Action::Limits { limits } => {
                self.facts.limits = limits.clone();
                self.told("risk", "Risk limits changed", "The new limits apply from here on.");
                self.guard(sig, true);
            }
            Action::Kill { kill } => {
                self.facts.kill = kill.clone();
                if kill.engaged {
                    self.told("risk", "Kill switch engaged", "Nothing new can be opened. Closing still works.");
                    self.block_pending("The kill switch was engaged.");
                } else {
                    self.told("risk", "Kill switch released", "New orders are checked again as usual.");
                }
                self.guard(sig, true);
            }
            Action::Rules { rules } => {
                self.facts.rules = rules.clone();
                self.told("system", "Rule cards changed", "Approvals and engine numbers were read again.");
            }
            Action::Instrument { instrument } => {
                self.facts.instrument = instrument.as_ref().clone();
                let text = if self.contract_changed() {
                    "Its numbers differ from the ones this session keeps its books in, so nothing new can be opened here. Start a new session to use them."
                } else {
                    "The numbers used for money are the same."
                };
                self.told("data", "Instrument details changed", text);
                self.guard(sig, true);
            }
            Action::News { hash } => {
                self.facts.news = hash.clone();
                self.news = w.news(hash)?;
                self.told("news", "News calendar changed", "The release schedule was read again.");
                self.watch_news();
                self.guard(sig, true);
            }
            Action::Account { hash } => {
                self.facts.account = hash.clone();
                self.account = w.account(hash.as_deref())?;
                self.told("risk", "Funded account changed", "The account's rules and results were read again.");
                self.guard(sig, true);
            }
            Action::Arrived => {}
            Action::Order { order } => outcome = Some(self.place(order, sig)),
            Action::Cancel { target } => {
                let o = self.broker.cancel(target, self.clock)?;
                self.log(&o);
                self.event("order", format!("Order {} cancelled", o.id), "Cancelled on request.".into(), Severity::Info, Some(o.id));
            }
            Action::Modify { target, price, stop, take } => self.modify(target, *price, *stop, *take, sig)?,
            Action::Close { target, qty } => {
                let o = self.broker.close(target, *qty, ExitReason::Manual, self.clock)?;
                self.log(&o);
                self.event("order", format!("Closing {} {}", o.qty, self.setup.instrument.qty_label), "The position closes at the next bar.".into(), Severity::Info, Some(target.clone()));
            }
            Action::Flatten => {
                let why = if self.facts.kill.engaged { ExitReason::KillSwitch } else { ExitReason::Manual };
                let happened = self.broker.flatten(why, self.clock);
                self.absorb(happened, w)?;
                self.event("order", "Flatten".into(), "Every waiting entry was cancelled and every position closes at the next bar.".into(), Severity::Warn, None);
            }
            Action::Decide { proposal, approve, reason, by } => self.decide(proposal, *approve, reason.clone(), by, sig)?,
            Action::Note { title, detail } => self.event("system", title.clone(), detail.clone(), Severity::Info, None),
            Action::Finish => {
                let happened = self.broker.settle(ExitReason::SessionEnd);
                self.absorb(happened, w)?;
                self.block_pending("The session ended.");
                self.status = SessionStatus::Finished;
                let mut detail = "Open positions were settled at the last known price.".to_string();
                if self.setup.config.blind {
                    for t in &self.trades {
                        w.trade(&self.setup, t)?;
                    }
                    detail += " The market and the real dates are shown from now on, and its trades are in the journal.";
                }
                self.event("system", "Session finished".into(), detail, Severity::Info, None);
            }
        }
        Ok(outcome)
    }

    fn told(&mut self, kind: &str, title: &str, detail: &str) {
        self.event(kind, title.into(), detail.into(), Severity::Info, None);
    }

    /// Runs the gate and hands the order to the simulated broker.
    pub fn place(&mut self, order: &OrderRequest, sig: &Signals) -> OrderOutcome {
        let risk = self.gate(order, None, sig, self.now);
        if !risk.allowed {
            let why = risk.reasons.join(" ");
            self.event("risk", "Order refused".into(), why.clone(), Severity::Warn, order.proposal_id.clone());
            return OrderOutcome { accepted: false, order: None, risk, duplicate: false, message: format!("The order was refused. {why}") };
        }
        match self.broker.submit(order, self.clock) {
            Ok((o, duplicate)) => {
                self.log(&o);
                let ctx = self.context(self.now, Vec::new());
                let seen = Seen {
                    regime: sig.engine.volatility().regime,
                    wave: sig.engine.wave().state,
                    score: sig.engine.evidence(Some(order.side.direction()), &ctx).score,
                    news_minutes: self.news.minutes_to_nearest(self.clock),
                };
                self.seen.insert(o.id.clone(), seen);
                let side = if o.side == Side::Buy { "Buy" } else { "Sell" };
                let at = o.price.map_or("at the next open".into(), |p| format!("at {p}"));
                self.event("order", format!("{side} {} {} {at}", o.qty, self.setup.instrument.qty_label), "The simulated order is waiting for a later bar.".into(), Severity::Info, Some(o.id.clone()));
                let message = "The simulated order was accepted. It can fill from the next bar on.".into();
                OrderOutcome { accepted: true, order: Some(o), risk, duplicate, message }
            }
            Err(e) => {
                let o = self.broker.orders().last().filter(|o| o.client_key == order.client_key).cloned();
                self.log(&o);
                self.event("order", "Order rejected".into(), e.message.clone(), Severity::Warn, o.as_ref().map(|o| o.id.clone()));
                OrderOutcome { accepted: false, order: o, risk, duplicate: false, message: e.to_string() }
            }
        }
    }

    fn modify(&mut self, target: &str, price: Option<f64>, stop: Option<f64>, take: Option<f64>, sig: &Signals) -> ApiResult<()> {
        let order = self.broker.orders().iter().find(|o| o.id == target && o.state.is_open()).cloned();
        let entry = order.as_ref().filter(|o| o.role == OrderRole::Entry);
        // A stop order is moved by its price; the position it protects carries the risk.
        let guarded = order.as_ref().filter(|o| o.role == OrderRole::StopLoss);
        let position_id = guarded.and_then(|o| o.position_id.clone()).unwrap_or_else(|| target.into());
        let new_stop = if guarded.is_some() { price.or(stop) } else { stop };
        let mut ask = None;
        if let Some(p) = self.broker.positions().iter().find(|p| p.id == position_id) {
            let wider = new_stop.is_some_and(|n| p.stop_loss.is_some_and(|old| (n - old) * (p.direction.sign() as f64) < 0.0));
            if wider {
                let req = OrderRequest {
                    client_key: "modify".into(),
                    side: Side::of(p.direction),
                    kind: OrderType::Market,
                    qty: p.qty,
                    price: None,
                    stop_loss: new_stop,
                    take_profit: None,
                    expires_bars: None,
                    setup: None,
                    note: None,
                    proposal_id: None,
                };
                ask = Some((req, p.id.clone()));
            }
        } else if let Some(o) = entry {
            let sign = o.side.direction().sign() as f64;
            let closer = stop.is_none_or(|n| o.stop_loss.is_some_and(|old| (n - old) * sign >= 0.0));
            if price.is_some() || !closer {
                ask = Some((again(o, price.or(o.price), stop.or(o.stop_loss)), o.id.clone()));
            }
        }
        if let Some((req, skip)) = ask {
            let d = self.gate(&req, Some(&skip), sig, self.now);
            if !d.allowed {
                return Err(ApiError::refused(format!("The change adds risk and was refused. {}", d.reasons.join(" "))).hint("Moving a stop closer always works."));
            }
        }
        self.broker.modify(target, price, stop, take, self.clock)?;
        self.log(&(target, price, stop, take));
        let parts = [("price", price), ("stop", stop), ("target", take)];
        let text: Vec<String> = parts.iter().filter_map(|(n, v)| v.map(|v| format!("{n} {v}"))).collect();
        self.event("order", format!("{target} changed"), format!("New {}.", text.join(", ")), Severity::Info, Some(target.into()));
        Ok(())
    }

    // ---- log -----------------------------------------------------------------------------------------------------

    /// Adds something to the running hash. The session's own name is left out, so that two sessions in which the
    /// same things happened agree.
    pub fn log<T: serde::Serialize>(&mut self, what: &T) {
        let text = serde_json::to_string(what).unwrap_or_default().replace(&self.setup.id, "");
        self.trail = sha256(format!("{}|{}|{text}", self.trail, self.clock).as_bytes());
    }

    pub fn event(&mut self, kind: &str, title: String, detail: String, severity: Severity, ref_id: Option<String>) {
        self.log(&(kind, &title, &detail));
        self.seq += 1;
        if self.noticed.is_none() && kind != "system" {
            self.noticed = Some(if detail.is_empty() { format!("{title}.") } else { format!("{title}. {detail}") });
        }
        self.events.push_front(SessionEvent { seq: self.seq, at: self.clock, kind: kind.into(), title, detail, severity, ref_id });
        self.events.truncate(KEEP_EVENTS);
    }

    /// How many proposals were made so far.
    pub fn made(&self) -> u32 {
        self.proposed
    }

    pub fn next_proposal(&mut self) -> String {
        self.proposed += 1;
        format!("{}-proposal-{}", self.setup.id, self.proposed)
    }

    pub fn keep(&mut self, p: Proposal) {
        self.log(&(&p.id, p.direction, p.kind, (p.entry, p.stop, p.target, p.qty), p.status, &p.reason, p.evidence.score, p.review.as_ref().map(|r| r.verdict.outcome), &p.rules));
        self.proposals.push(Arc::new(p));
        if self.proposals.len() > KEEP_PROPOSALS {
            self.proposals.remove(0);
        }
    }

    /// Changes a proposal and records its new status.
    pub fn settle_proposal(&mut self, i: usize, status: ProposalStatus, by: &str, reason: Option<String>, order_id: Option<String>) {
        let clock = self.clock;
        let Some(p) = self.proposals.get_mut(i).map(Arc::make_mut) else { return };
        p.status = status;
        p.decided_at = Some(clock);
        p.decided_by = Some(by.into());
        p.reason = reason;
        p.order_id = order_id;
        let line = (p.id.clone(), status, p.reason.clone(), p.order_id.clone(), by.to_string());
        self.log(&line);
    }

    fn block_pending(&mut self, why: &str) {
        for i in 0..self.proposals.len() {
            if self.proposals[i].status == ProposalStatus::Pending {
                self.settle_proposal(i, ProposalStatus::Blocked, "system", Some(why.into()), None);
            }
        }
    }

    /// Hash of the whole desk. Real time and the session's name are not part of it.
    pub fn hash(&self, sig: &Signals) -> String {
        let f = &self.facts;
        let limits = RiskLimits { updated_at: None, ..f.limits.clone() };
        let open: Vec<&Order> = self.broker.orders().iter().filter(|o| o.state.is_open()).collect();
        let text = serde_json::to_string(&(
            (&self.trail, self.done, self.clock, self.status, self.seq, self.proposed),
            (self.broker.account(), self.broker.positions(), open, &self.breaker),
            (limits, f.kill.engaged, &f.rules, &f.news, &f.account),
            (sig.engine.wave(), sig.engine.levels(), sig.engine.volatility(), &self.points),
        ))
        .unwrap_or_default();
        sha256(text.replace(&self.setup.id, "").as_bytes())
    }
}

/// The request an order stands for, with another price or stop.
pub(crate) fn again(o: &Order, price: Option<f64>, stop: Option<f64>) -> OrderRequest {
    OrderRequest {
        client_key: o.client_key.clone(),
        side: o.side,
        kind: o.kind,
        qty: o.qty - o.filled_qty,
        price,
        stop_loss: stop,
        take_profit: o.take_profit,
        expires_bars: o.expires_bars,
        setup: o.setup.clone(),
        note: o.note.clone(),
        proposal_id: o.proposal_id.clone(),
    }
}

fn exit_word(r: ExitReason) -> &'static str {
    match r {
        ExitReason::Stop => "the stop was reached",
        ExitReason::Target => "the target was reached",
        ExitReason::Manual => "closed by hand",
        ExitReason::TimeStop => "held as long as allowed",
        ExitReason::Trail => "the trailing stop was reached",
        ExitReason::KillSwitch => "closed after the kill switch",
        ExitReason::SessionEnd => "the session ended",
        ExitReason::Reported => "as reported",
    }
}
