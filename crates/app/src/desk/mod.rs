//! Paper sessions: one clock, one market, one simulated account.
//!
//! A session is a dataset, a configuration and a log of actions. Its state is worked out by running the bars and
//! applying each action after the bar it followed. What lies outside a session but decides something in it (limits,
//! approvals, the kill switch, contract numbers, the news calendar, a funded account) is copied into the log
//! when it changes. The same log therefore always gives the same desk, which `prove` checks by doing it again.
use crate::{App, Ctx, feed, market};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::{RULE_BEARISH, RULE_NEWS, SignalConfig};

mod core;
pub(crate) mod forward;
mod gate;
mod propose;
mod record;
mod veil;
mod view;
mod world;

use self::core::{Core, Setup, Signals};
pub(crate) use record::Action;
use record::*;
pub(crate) use veil::Veil;
use world::{World, review_id};

/// Bars between two saved states. Moving back starts from the nearest one.
const CHECKPOINT: usize = 2_000;
const KEEP_CHECKPOINTS: usize = 16;
const KEEP_OPEN: usize = 6;
/// Trading days the engine sees before trading starts, when the data has them.
const WARM_UP_DAYS: usize = 20;
pub(crate) const MAX_STEP: u32 = 20_000;

/// Sessions held in memory. Dropping one is safe: it is worked out again from its log.
#[derive(Default)]
pub(crate) struct Desks {
    /// Most recently used last.
    open: Vec<Box<Session>>,
    touched: BTreeSet<String>,
    pub feed: feed::Feed,
}

impl Desks {
    /// Called when a request begins.
    pub fn begin(&mut self) {
        self.touched.clear();
        self.feed.touched = false;
    }

    /// Drops every session touched by the request that just failed, so the next use rebuilds it from its log.
    pub fn forget_unsaved(&mut self) {
        let touched = std::mem::take(&mut self.touched);
        self.open.retain(|s| !touched.contains(&s.meta.id));
        if self.feed.touched {
            self.feed = feed::Feed::default();
        }
    }

    fn put(&mut self, s: Box<Session>) {
        if self.open.len() >= KEEP_OPEN {
            self.open.remove(0);
        }
        self.open.push(s);
    }

    fn take(&mut self, id: &str) -> Option<Box<Session>> {
        let i = self.open.iter().position(|s| s.meta.id == id)?;
        Some(self.open.remove(i))
    }
}

pub(crate) struct Session {
    pub meta: SessionMeta,
    pub record: Record,
    data: Arc<Dataset>,
    pub core: Core,
    signals: Signals,
    checkpoints: Vec<Core>,
    /// Revisions of the collections the facts came from, when they were last compared.
    revisions: Option<[u64; 7]>,
    /// The schedule last compared and its hash.
    schedule: Option<(Arc<NewsIndex>, String)>,
    log_changed: bool,
    /// Correlations with other markets, per quarter hour.
    related: Option<(Ms, Vec<Correlation>)>,
}

/// Runs `f` on a session, brought up to date with the world first, and saves what changed.
pub(crate) fn with<T>(app: &mut App, ctx: &Ctx, id: &str, f: impl FnOnce(&mut App, &mut Session) -> ApiResult<T>) -> ApiResult<T> {
    let mut s = open(app, ctx, id)?;
    let r = s.sync(app, ctx).and_then(|()| f(app, &mut s)).and_then(|v| s.save(app).map(|()| v));
    let r = r.map_err(|e| if s.meta.veiled() { Veil::of(app, &s).error(e) } else { e });
    app.desks.put(s);
    r
}

fn open(app: &mut App, ctx: &Ctx, id: &str) -> ApiResult<Box<Session>> {
    if let Some(mut s) = app.desks.take(id) {
        if s.meta.kind == SessionKind::Live && s.meta.status != SessionStatus::Finished {
            match app.dataset(&s.meta.dataset_id) {
                Ok(d) => s.data = d,
                Err(e) => {
                    app.desks.put(s);
                    return Err(e);
                }
            }
        }
        return Ok(s);
    }
    let meta: SessionMeta = app.need("sessions", "session", id)?;
    let record: Record = app.need("session_logs", "action log for the session", id)?;
    let data = app.dataset(&meta.dataset_id)?;
    Ok(Box::new(Session::replay(app, ctx, meta, record, data)?))
}

impl Session {
    /// Works the session out from nothing but its log and the bars.
    fn replay(app: &mut App, ctx: &Ctx, meta: SessionMeta, record: Record, data: Arc<Dataset>) -> ApiResult<Session> {
        if data.bars.get(record.first).map(|b| b.t) != Some(record.first_t) {
            return Err(ApiError::refused("The price data under this session is no longer the same, so the session cannot be opened.").hint("Restore a backup, or delete the session."));
        }
        let mut w = World { app, now: ctx.now, first_time: false };
        // The log holds the facts as they were at the start; later ones are among its entries.
        let instrument = record.facts.instrument.clone();
        let setup = Arc::new(Setup {
            id: meta.id.clone(),
            live: meta.kind == SessionKind::Live,
            dataset_id: meta.dataset_id.clone(),
            provenance: meta.provenance,
            tf: data.meta.base_tf,
            config: meta.config.clone(),
            instrument,
            spec: record.spec.clone(),
            first: record.first,
            start: record.start,
        });
        let news = w.news(&record.facts.news)?;
        let account = w.account(record.facts.account.as_deref())?;
        let core = Core::new(setup.clone(), record.facts.clone(), news, account);
        let signals = Signals::new(&setup, &core.facts.instrument, &core.facts.rules.config)?;
        let mut s = Session { meta, record, data, core, signals, checkpoints: Vec::new(), revisions: None, schedule: None, log_changed: false, related: None };
        let target = s.record.start + s.meta.bars_done as usize;
        s.run(&mut w, target)?;
        Ok(s)
    }

    /// Runs bars and recorded actions up to and including those after bar `target`.
    fn run(&mut self, w: &mut World, target: usize) -> ApiResult<()> {
        let mut next = self.record.entries.partition_point(|e| e.bar < self.core.done);
        loop {
            while let Some(e) = self.record.entries.get(next).filter(|e| e.bar == self.core.done).cloned() {
                self.perform(&e.action, e.at, w)?;
                next += 1;
            }
            if self.core.done >= target {
                return Ok(());
            }
            self.advance(w)?;
        }
    }

    /// One bar, and a saved state now and then.
    fn advance(&mut self, w: &mut World) -> ApiResult<()> {
        let bar = *self.data.bars.get(self.core.done).ok_or_else(|| ApiError::internal("The session ran past its data."))?;
        self.core.bar(&bar, &mut self.signals, w)?;
        let run = self.core.done.checked_sub(self.record.start);
        if run.is_some_and(|r| r.is_multiple_of(CHECKPOINT)) {
            self.checkpoints.push(self.core.clone());
            if self.checkpoints.len() > KEEP_CHECKPOINTS {
                // The first one stays; further back they get sparser.
                let mut i = 0;
                self.checkpoints.retain(|_| {
                    i += 1;
                    i % 2 == 1
                });
            }
        }
        Ok(())
    }

    /// Applies an action to a copy, so that a refused one leaves nothing behind.
    fn perform(&mut self, action: &Action, at: Ms, w: &mut World) -> ApiResult<Option<OrderOutcome>> {
        let f = &self.core.facts;
        let fresh = match action {
            Action::Rules { rules } if rules.config != f.rules.config => Some(self.refeed(&self.core, &f.instrument, &rules.config, &self.core.news)?),
            Action::Instrument { instrument } => Some(self.refeed(&self.core, instrument, &f.rules.config, &self.core.news)?),
            Action::News { hash } if self.signals.runner.is_some() => Some(self.refeed(&self.core, &f.instrument, &f.rules.config, w.news(hash)?.as_ref())?),
            _ => None,
        };
        let mut core = self.core.clone();
        let out = core.apply(action, at, fresh.as_ref().unwrap_or(&self.signals), w)?;
        self.core = core;
        if let Some(s) = fresh {
            self.signals = s;
        }
        Ok(out)
    }

    /// Engines that have seen every bar `core` has seen, under the given settings.
    fn refeed(&self, core: &Core, instrument: &Instrument, config: &SignalConfig, news: &NewsIndex) -> ApiResult<Signals> {
        let mut s = Signals::new(&core.setup, instrument, config)?;
        let mut marks = core.marks.iter().peekable();
        for (i, b) in self.data.bars.iter().enumerate().take(core.done).skip(self.record.first) {
            s.feed(b, news);
            if marks.next_if(|m| **m == i + 1).is_some() {
                s.engine.mark_proposed();
            }
        }
        Ok(s)
    }

    /// Applies an action and writes it to the log.
    pub fn act(&mut self, app: &mut App, ctx: &Ctx, action: Action) -> ApiResult<Option<OrderOutcome>> {
        let out = self.perform(&action, ctx.now, &mut World { app, now: ctx.now, first_time: true })?;
        app.desks.touched.insert(self.meta.id.clone());
        self.record.entries.push(Entry { bar: self.core.done, at: ctx.now, action });
        self.log_changed = true;
        self.refresh();
        Ok(out)
    }

    /// Brings the summary in line with the state.
    fn refresh(&mut self) {
        self.meta.clock = self.core.clock;
        self.meta.bars_done = (self.core.done - self.record.start) as u32;
        self.meta.status = self.core.status;
        self.meta.state_hash = self.core.hash(&self.signals);
    }

    fn save(&mut self, app: &mut App) -> ApiResult<()> {
        if !app.desks.touched.contains(&self.meta.id) {
            return Ok(());
        }
        app.measure("storage", |app| {
            if std::mem::take(&mut self.log_changed) {
                app.save("session_logs", &self.meta.id, &self.record)?;
            }
            app.save("sessions", &self.meta.id, &self.meta)
        })
    }

    /// Compares the world with what the session was last told and logs every difference.
    fn sync(&mut self, app: &mut App, ctx: &Ctx) -> ApiResult<()> {
        if self.core.status == SessionStatus::Finished {
            return Ok(());
        }
        let revisions = ["settings", "cards", "instruments", "news", "accounts", "policies", "trades"].map(|c| app.revisions.of(c));
        let kill = app.kill_switch()?;
        if kill != self.core.facts.kill {
            self.act(app, ctx, Action::Kill { kill })?;
        }
        // Rules of a firm go out of date by themselves, so an account is always looked at.
        if self.revisions == Some(revisions) && self.core.setup.config.account_id.is_none() {
            return Ok(());
        }
        let known = self.schedule.take();
        let (facts, schedule) = gather(app, ctx, &self.meta, self.record.spec.as_ref(), known)?;
        self.schedule = Some(schedule);
        let old = &self.core.facts;
        let mut changes = Vec::new();
        if (RiskLimits { updated_at: None, ..old.limits.clone() }) != (RiskLimits { updated_at: None, ..facts.limits.clone() }) {
            changes.push(Action::Limits { limits: facts.limits });
        }
        if old.rules != facts.rules {
            changes.push(Action::Rules { rules: facts.rules });
        }
        if old.instrument != facts.instrument {
            changes.push(Action::Instrument { instrument: Box::new(facts.instrument) });
        }
        if old.news != facts.news {
            changes.push(Action::News { hash: facts.news });
        }
        if old.account != facts.account {
            changes.push(Action::Account { hash: facts.account });
        }
        for c in changes {
            self.act(app, ctx, c)?;
        }
        self.revisions = Some(revisions);
        Ok(())
    }

    /// Bars left, `None` for a live session.
    fn end(&self) -> usize {
        self.record.end.unwrap_or(self.data.bars.len()).min(self.data.bars.len())
    }

    /// Moves forward and returns why it stopped early, if it did.
    pub fn forward(&mut self, app: &mut App, ctx: &Ctx, target: usize, stop: StopOn) -> ApiResult<Option<String>> {
        let target = target.min(self.end());
        if target <= self.core.done {
            return Ok(self.at_end());
        }
        // From here on the state in memory is ahead of what is saved until the request succeeds.
        app.desks.touched.insert(self.meta.id.clone());
        let from = self.core.done;
        let started = app.services.micros();
        let mut w = World { app, now: ctx.now, first_time: true };
        let mut paused = None;
        while self.core.done < target && paused.is_none() {
            self.core.noticed = None;
            self.core.needs_decision = None;
            self.advance(&mut w)?;
            paused = match stop {
                StopOn::Nothing => None,
                StopOn::Proposal => self.core.needs_decision.take(),
                StopOn::AnyEvent => self.core.needs_decision.take().or_else(|| self.core.noticed.take()),
            };
            if w.app.stop.load(Ordering::Relaxed) {
                paused = Some("The kill switch was pressed, so the replay stopped here.".into());
            }
        }
        if let (Some(a), Some(b)) = (started, app.services.micros()) {
            // Per bar, so that long and short steps can be compared.
            app.latency.record("execution", b.saturating_sub(a) as f64 / (self.core.done - from).max(1) as f64);
        }
        self.refresh();
        Ok(paused.or_else(|| self.at_end()))
    }

    fn at_end(&self) -> Option<String> {
        (self.meta.kind == SessionKind::Replay && self.core.done >= self.end()).then(|| "The replay has reached its last bar.".into())
    }

    /// Goes back to an earlier bar and forgets everything after it.
    fn back(&mut self, app: &mut App, ctx: &Ctx, target: usize) -> ApiResult<()> {
        app.desks.touched.insert(self.meta.id.clone());
        let (from, trades, last_proposal) = (self.core.clock, std::mem::take(&mut self.core.trades), self.core.made());
        let actions = self.record.entries.iter().filter(|e| e.bar > target && e.action.by_trader()).count();
        self.record.entries.retain(|e| e.bar <= target);
        self.checkpoints.retain(|c| c.done <= target);
        // There is always one from the moment trading began.
        let core = self.checkpoints.last().cloned().ok_or_else(|| ApiError::internal("The session has no saved state to go back to."))?;
        self.signals = self.refeed(&core, &core.facts.instrument, &core.facts.rules.config, &core.news)?;
        self.core = core;
        self.run(&mut World { app, now: ctx.now, first_time: false }, target)?;
        self.revisions = None;
        let kept: BTreeSet<&str> = self.core.trades.iter().map(|t| t.id.as_str()).collect();
        let gone: Vec<String> = trades.iter().filter(|t| !kept.contains(t.id.as_str())).map(|t| t.id.clone()).collect();
        drop_trades(app, ctx, &gone)?;
        for n in self.core.made() + 1..=last_proposal {
            forget_proposal(app, &format!("{}-proposal-{n}", self.meta.id))?;
        }
        let detail = format!("{} and {} made after this moment were removed, from the journal too.", plural(actions, "action"), plural(gone.len(), "trade"));
        self.act(app, ctx, Action::Note { title: "Moved back in time".into(), detail: detail.clone() })?;
        // A blind session's dates stay hidden in the audit log as well.
        let shift = self.record.shift;
        app.audit(ctx, "order", &self.meta.id, format!("Moved a paper session back from {} to {} UTC. {detail}", iso_minute(from + shift), iso_minute(self.core.clock + shift)), None)?;
        self.sync(app, ctx)
    }

    pub fn view(&mut self, app: &mut App, ctx: &Ctx, paused_on: Option<String>) -> ApiResult<SessionView> {
        let slot = self.core.clock.div_euclid(15 * MINUTE);
        // Which markets move together would give a hidden market away.
        let veiled = self.meta.veiled();
        if !veiled && self.related.as_ref().is_none_or(|(s, _)| *s != slot) {
            // Only the session's own clock counts, never another session's, so the same desk always looks the same.
            self.related = Some((slot, market::correlations(app, &self.data, self.core.clock, |_| None)?));
        }
        let related = self.related.as_ref().map(|r| r.1.clone()).unwrap_or_default();
        let v = view::view(self, ctx.now, related, paused_on);
        if veiled { Veil::of(app, self).show(v) } else { Ok(v) }
    }
}

pub(crate) fn plural(n: usize, one: &str) -> String {
    crate::status::plural(n, one)
}

/// Takes trades out of the journal, with their pictures and what was remembered from them.
fn drop_trades(app: &mut App, ctx: &Ctx, ids: &[String]) -> ApiResult<()> {
    let mut there = Vec::new();
    for id in ids {
        // The trader may have deleted some already.
        if app.store.get("trades", id)?.is_some() {
            there.push(id.clone());
        }
    }
    if there.is_empty() {
        return Ok(());
    }
    crate::handlers::journal::delete(app, ctx, crate::params::IdsParams { ids: there }).map(|_| ())
}

fn forget_proposal(app: &mut App, id: &str) -> ApiResult<()> {
    app.remove("session_inputs", id)?;
    app.remove("review_facts", &review_id(id))?;
    app.remove("reviews", &review_id(id))
}

type Schedule = (Arc<NewsIndex>, String);

/// The world as it is now, as far as a session depends on it. Long parts are stored under their hash.
fn gather(app: &mut App, ctx: &Ctx, meta: &SessionMeta, spec: Option<&StrategySpec>, known: Option<Schedule>) -> ApiResult<(Facts, Schedule)> {
    let instrument = app.instrument(&meta.instrument_id)?;
    let stored: Vec<RuleCard> = app.all("cards")?;
    let config = SignalConfig::from_cards(&stored);
    let mut wanted = propose::needed(&config);
    wanted.extend([RULE_BEARISH.to_string(), RULE_NEWS.to_string()]);
    wanted.extend(spec.map(|s| propose::cited(&s.entry_when)).unwrap_or_default());
    wanted.sort();
    wanted.dedup();
    let cards = stored
        .iter()
        .filter(|c| wanted.contains(&c.id))
        .map(|c| CardRef { id: c.id.clone(), version: c.version, approved: c.status == CardStatus::Approved })
        .collect();
    let index = market::news_index(app, &instrument)?;
    let schedule = match known.filter(|(i, _)| Arc::ptr_eq(i, &index)) {
        Some(s) => s,
        None => {
            let hash = keep_fact(app, &index.events())?;
            (index, hash)
        }
    };
    let account = match &meta.config.account_id {
        Some(id) => {
            let mut account: FundedAccount = app.need("accounts", "account", id)?;
            // Replayed trades can be older than the account. They count from the start of the session.
            account.started_at = account.started_at.min(meta.start_at);
            let policy: FirmPolicy = app.need("policies", "set of firm rules", &account.policy_id)?;
            let status = traddy_risk::policy::policy_status(&policy, ctx.now).0;
            let mut trades: Vec<Trade> = app.all("trades")?;
            trades.retain(|t| t.account_id.as_deref() == Some(id) && t.session_id.as_deref() != Some(&meta.id));
            Some(keep_fact(app, &AccountFacts { account, policy, status, trades })?)
        }
        None => None,
    };
    let facts = Facts { limits: app.settings()?.limits, kill: app.kill_switch()?, rules: Rules { config, cards }, instrument, news: schedule.1.clone(), account };
    Ok((facts, schedule))
}

fn keep_fact<T: serde::Serialize>(app: &mut App, fact: &T) -> ApiResult<String> {
    let hash = hash_json(fact);
    if app.store.get("session_facts", &hash)?.is_none() {
        app.save("session_facts", &hash, fact)?;
    }
    Ok(hash)
}

/// First bar of the trading day `days` before the one of bar `at`, or the first bar there is.
fn days_before(bars: &[Bar], at: usize, days: usize) -> usize {
    let first_of = |i: usize| bars.get(i).map_or(0, |b| bars.partition_point(|x| x.t < trading_day_start(b.t)));
    let mut i = first_of(at.min(bars.len().saturating_sub(1)));
    for _ in 0..days {
        match i.checked_sub(1) {
            Some(before) => i = first_of(before),
            None => break,
        }
    }
    i
}

/// Where trading starts when nobody said: enough history behind it and at least 60 percent of the data ahead.
fn default_start(bars: &[Bar]) -> usize {
    let mut i = 0;
    for _ in 0..WARM_UP_DAYS {
        let Some(b) = bars.get(i) else { break };
        // Trading days last 23 to 25 hours, so 26 hours after a start is always inside the next one.
        let next = trading_day_start(trading_day_start(b.t) + 26 * HOUR);
        i = bars.partition_point(|x| x.t < next);
    }
    i.min(bars.len() * 2 / 5).max(1)
}

fn check_config(app: &mut App, c: &SessionConfig, dataset: &str) -> ApiResult<Option<StrategySpec>> {
    let bad = |m: &str, h: &str| Err(ApiError::invalid(m).hint(h));
    if !(1_000_000..=1_000_000_000_000_000).contains(&c.starting_balance_micros) {
        return bad("The starting balance must be between 1 and 1,000,000,000.", "Use the size of the account you want to practise for.");
    }
    if !(c.risk_pct > 0.0 && c.risk_pct <= 10.0) {
        return bad("The risk per trade must be above 0 and at most 10 percent.", "Half a percent is a common start.");
    }
    if !(c.broker.commission_factor.is_finite() && (0.0..=100.0).contains(&c.broker.commission_factor)) || !(0..=100_000).contains(&c.broker.slippage_ticks) || c.broker.spread_ticks.is_some_and(|s| !(0..=1_000_000).contains(&s)) {
        return bad("The trading costs of the simulated broker make no sense.", "Slippage, spread and commission cannot be negative.");
    }
    if c.companions.len() > 8 || c.companions.iter().any(|x| x == dataset) {
        return bad("Choose at most eight other datasets to show beside the main one.", "The main dataset itself is always shown.");
    }
    for id in &c.companions {
        app.need::<DatasetMeta>("datasets", "dataset", id)?;
    }
    c.strategy_id.as_deref().map(|id| app.need("strategies", "strategy", id)).transpose()
}

pub(crate) fn create(app: &mut App, ctx: &Ctx, p: SessionCreate) -> ApiResult<SessionView> {
    let data = app.dataset(&p.dataset_id)?;
    let config = match p.config {
        Some(c) => c,
        None => app.settings()?.default_config,
    };
    let spec = check_config(app, &config, &p.dataset_id)?;
    let instrument = app.instrument(&data.meta.instrument_id)?;
    let live = p.kind == SessionKind::Live;
    if live {
        if feed::dataset_id(app)?.as_deref() != Some(p.dataset_id.as_str()) {
            return Err(ApiError::refused("A live session follows the live file, and this dataset is not the one being read.").hint("Turn the live file on first, then start the session on its dataset."));
        }
        if config.blind {
            return Err(ApiError::invalid("A live session cannot be blind.").hint("Use a replay to practise without knowing the market."));
        }
    }
    let tf = data.meta.base_tf;
    let bars = &data.bars;
    let close = |i: usize| bars.get(i).map_or(0, |b| b.t + tf.ms());
    let start = match p.start_at.filter(|_| !live) {
        _ if live => bars.len(),
        Some(t) => data.known_until(t),
        None => default_start(bars),
    };
    if start == 0 || bars.is_empty() {
        return Err(ApiError::invalid("The data has no bars before that start.").hint("Choose a later start, so the engine has some history."));
    }
    let end = match p.end_at.filter(|_| !live) {
        _ if live => None,
        Some(t) => Some(data.known_until(t)),
        None => Some(bars.len()),
    };
    if end.is_some_and(|e| e <= start) {
        return Err(ApiError::invalid("There is nothing to replay between that start and end.").hint("Choose an earlier start or a later end."));
    }
    let first = days_before(bars, start - 1, WARM_UP_DAYS);
    let name = match p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) if n.chars().count() > 120 || n.chars().any(char::is_control) => return Err(ApiError::invalid("The name must be one line of at most 120 characters.")),
        Some(n) => n.to_string(),
        None if config.blind => "Blind session".into(),
        None => format!("{} {}", instrument.symbol, if live { "live" } else { "replay" }),
    };
    let id = app.new_id("session")?;
    let meta = SessionMeta {
        id: id.clone(),
        name,
        kind: p.kind,
        dataset_id: p.dataset_id,
        instrument_id: instrument.id.clone(),
        provenance: data.meta.provenance,
        created_at: ctx.now,
        clock: close(start - 1),
        start_at: close(start - 1),
        end_at: end.map(|e| close(e - 1)),
        bars_done: 0,
        bars_total: end.map(|e| (e - start) as u32),
        status: SessionStatus::Active,
        config,
        state_hash: String::new(),
    };
    let (facts, schedule) = gather(app, ctx, &meta, spec.as_ref(), None)?;
    let shift = if meta.config.blind { veil::shift(&id, &data.meta.content_hash, meta.start_at) } else { 0 };
    let record = Record { first, start, end, first_t: bars.get(first).map_or(0, |b| b.t), strategy_name: spec.as_ref().map(|s| s.name.clone()), spec, shift, facts, entries: Vec::new() };
    let mut s = Box::new(Session::replay(app, ctx, meta, record, data)?);
    s.schedule = Some(schedule);
    s.log_changed = true;
    app.desks.touched.insert(id.clone());
    s.refresh();
    if s.meta.config.blind {
        // Lists show the name without opening the session, so it must not say what is hidden.
        s.meta.name = Veil::of(app, &s).text(&s.meta.name);
    }
    app.save("state", "active_session", &id)?;
    let what = if live { "live" } else if s.meta.config.blind { "blind replay" } else { "replay" };
    let on = if s.meta.config.blind { "a hidden market".to_string() } else { instrument.id };
    app.audit(ctx, "order", &id, format!("Started a {what} paper session on {on}."), None)?;
    s.save(app)?;
    let v = s.view(app, ctx, None);
    app.desks.put(s);
    v
}

pub(crate) fn get(app: &mut App, ctx: &Ctx, id: &str) -> ApiResult<SessionView> {
    with(app, ctx, id, |app, s| s.view(app, ctx, None))
}

impl Session {
    pub fn must_be_open(&self) -> ApiResult<()> {
        if self.core.status == SessionStatus::Finished {
            return Err(ApiError::refused("This session is finished and can only be read.").hint("Start a new session to keep trading on paper."));
        }
        Ok(())
    }

    pub fn must_replay(&self) -> ApiResult<()> {
        self.must_be_open()?;
        if self.meta.kind == SessionKind::Live {
            return Err(ApiError::refused("A live session follows its file and cannot be moved.").hint("Start a replay to move through time yourself."));
        }
        Ok(())
    }

    pub fn step(&mut self, app: &mut App, ctx: &Ctx, bars: u32, stop: StopOn) -> ApiResult<SessionView> {
        self.must_replay()?;
        if bars == 0 || bars > MAX_STEP {
            return Err(ApiError::invalid(format!("One step moves between 1 and {MAX_STEP} bars.")).hint("Use the time line to go further."));
        }
        let paused = self.forward(app, ctx, self.core.done + bars as usize, stop)?;
        self.view(app, ctx, paused)
    }

    pub fn seek(&mut self, app: &mut App, ctx: &Ctx, to: Ms) -> ApiResult<SessionView> {
        self.must_replay()?;
        let target = self.data.known_until(to.saturating_sub(self.record.shift)).clamp(self.record.start, self.end());
        if target < self.core.done {
            self.back(app, ctx, target)?;
        } else {
            self.forward(app, ctx, target, StopOn::Nothing)?;
        }
        let paused = self.at_end();
        self.view(app, ctx, paused)
    }

    pub fn prove(&mut self, app: &mut App, ctx: &Ctx) -> ApiResult<ReplayProof> {
        self.save(app)?;
        let again = Session::replay(app, ctx, self.meta.clone(), self.record.clone(), self.data.clone())?;
        let (live, replayed) = (self.core.hash(&self.signals), again.core.hash(&again.signals));
        Ok(ReplayProof {
            equal: live == replayed && live == self.meta.state_hash,
            live_hash: live,
            replayed_hash: replayed,
            bars: (self.core.done - self.record.first) as u32,
            actions: self.record.entries.len() as u32,
        })
    }

    pub fn check(&self, now: Ms, order: &OrderRequest) -> RiskDecision {
        self.core.gate(order, None, &self.signals, now)
    }

    /// The answer to an order whose key was used before, or nothing for a new key.
    pub fn first_order(&self, ctx: &Ctx, order: &OrderRequest) -> Option<OrderOutcome> {
        // A stop, a target and a close carry names made from an order's key. Only an entry was sent under its own.
        let known = self.core.broker.orders().iter().find(|o| o.role == OrderRole::Entry && o.client_key == order.client_key)?;
        let risk = self.core.gate(order, Some(&known.id), &self.signals, ctx.now);
        // On a copy: a known key changes nothing, and the note says when the two orders differ.
        let (o, _) = self.core.broker.clone().submit(order, self.core.clock).ok()?;
        let message = "This order had already been sent. This is the first one; nothing new was created.".into();
        Some(OrderOutcome { accepted: o.state != OrderState::Rejected, order: Some(o), risk, duplicate: true, message })
    }

    pub fn signals(&self) -> &Signals {
        &self.signals
    }

    /// How far the times shown lie from the real ones. Nothing once the session is no longer a secret.
    fn shift(&self) -> Ms {
        if self.meta.veiled() { self.record.shift } else { 0 }
    }

    pub fn overlays(&self, tf: Tf, from: Ms) -> Overlays {
        self.signals.engine.overlays(tf, from.saturating_sub(self.shift()), &self.core.news)
    }

    pub fn bars(&self, app: &mut App, p: &SessionBarsParams) -> ApiResult<BarsCol> {
        // A blind session answers to its hidden names only. Answering to the real one would confirm a guess.
        let veiled = self.meta.veiled();
        let main = if veiled { veil::HIDDEN } else { &self.meta.dataset_id };
        let id = p.dataset_id.as_deref().unwrap_or(main);
        let companion = self.meta.config.companions.iter().enumerate().find(|(n, c)| if veiled { veil::companion(*n) == id } else { c.as_str() == id }).map(|(_, c)| c.clone());
        let real = |t: Option<Ms>| t.map(|t| t.saturating_sub(self.shift()));
        let limit = p.limit.unwrap_or(1_000).clamp(1, 10_000) as usize;
        let (data, instrument) = match companion {
            Some(c) => {
                let d = app.dataset(&c)?;
                let i = app.instrument(&d.meta.instrument_id)?;
                (d, i)
            }
            None if id == main => (self.data.clone(), self.core.setup.instrument.clone()),
            None => return Err(ApiError::invalid("That dataset is not part of this session.").hint("Add it as a companion when you start a session.")),
        };
        traddy_market::columns(&data.bars, data.meta.base_tf, p.tf, self.core.clock, &instrument, data.meta.provenance, real(p.after), real(p.before), limit)
    }
}

/// `session.list` and everything else that shows a summary without opening the session.
pub(crate) fn public_meta(app: &App, meta: SessionMeta) -> ApiResult<SessionMeta> {
    if !meta.veiled() {
        return Ok(meta);
    }
    let record: Record = app.need("session_logs", "action log for the session", &meta.id)?;
    Ok(veil::meta(meta, record.shift))
}

/// Proposals waiting for a decision.
pub(crate) fn pending_proposals(app: &mut App, ctx: &Ctx, id: &str) -> ApiResult<u32> {
    let s = open(app, ctx, id)?;
    let n = s.core.proposals.iter().filter(|p| p.status == ProposalStatus::Pending).count() as u32;
    app.desks.put(s);
    Ok(n)
}

pub(crate) fn delete(app: &mut App, ctx: &Ctx, id: &str) -> ApiResult<()> {
    app.need::<SessionMeta>("sessions", "session", id)?;
    app.desks.take(id);
    let trades: Vec<Trade> = app.all("trades")?;
    let mine: Vec<String> = trades.into_iter().filter(|t| t.session_id.as_deref() == Some(id)).map(|t| t.id).collect();
    drop_trades(app, ctx, &mine)?;
    let prefix = format!("{id}-proposal-");
    for (p, _) in app.store.list("session_inputs")?.into_iter().filter(|(p, _)| p.starts_with(&prefix)) {
        forget_proposal(app, &p)?;
    }
    app.remove("session_logs", id)?;
    app.remove("sessions", id)?;
    if app.active_session_id()?.as_deref() == Some(id) {
        app.remove("state", "active_session")?;
    }
    drop_unused_facts(app)?;
    app.audit(ctx, "order", id, format!("Deleted a paper session with {}.", plural(mine.len(), "trade")), None)
}

fn drop_unused_facts(app: &mut App) -> ApiResult<()> {
    let mut used: BTreeSet<String> = BTreeSet::new();
    for r in app.all::<Record>("session_logs")? {
        used.insert(r.facts.news);
        used.extend(r.facts.account);
        for e in r.entries {
            match e.action {
                Action::News { hash } => _ = used.insert(hash),
                Action::Account { hash } => used.extend(hash),
                _ => {}
            }
        }
    }
    for (hash, _) in app.store.list("session_facts")? {
        if !used.contains(&hash) {
            app.remove("session_facts", &hash)?;
        }
    }
    Ok(())
}

/// Reads the live file, then moves every live session to the newest complete bar. Each part is saved on its own, so
/// trouble in one does not hold up the others.
pub(crate) fn tick(app: &mut App, ctx: &Ctx) -> ApiResult<()> {
    let mut trouble = app.transaction(ctx, |app| feed::poll(app, ctx)).err();
    let Some(dataset) = feed::dataset_id(app)? else { return trouble.map_or(Ok(()), Err) };
    let metas = app.session_metas()?;
    for m in metas.iter().filter(|m| m.kind == SessionKind::Live && m.status != SessionStatus::Finished && m.dataset_id == dataset) {
        let r = app.transaction(ctx, |app| {
            let known = app.dataset(&m.dataset_id)?.bars.last().map_or(0, |b| b.t);
            if known + app.dataset(&m.dataset_id)?.meta.base_tf.ms() <= m.clock {
                return Ok(());
            }
            with(app, ctx, &m.id, |app, s| {
                s.act(app, ctx, Action::Arrived)?;
                s.forward(app, ctx, usize::MAX, StopOn::Nothing).map(|_| ())
            })
        });
        trouble = trouble.or(r.err());
    }
    trouble.map_or(Ok(()), Err)
}
