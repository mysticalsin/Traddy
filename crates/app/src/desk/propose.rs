//! Paper proposals: made at a bar's close, reviewed, checked, and executed only after the whole check passed again.
use super::core::{Core, Signals};
use super::record::Action;
use super::world::{World, review_id};
use std::sync::Arc;
use traddy_domain::*;
use traddy_signals::{RULE_BEARISH, SignalConfig};
use traddy_swarm::Case;

/// A wave is proposed only when its target pays at least this many times the risk.
const MIN_REWARD_R: f64 = 1.5;
const OPEN_FOR: Ms = 15 * MINUTE;

struct Idea {
    direction: Direction,
    kind: OrderType,
    entry: f64,
    stop: f64,
    target: f64,
    expires_at: Ms,
    leg: Option<WaveLeg>,
    /// Ids of the rule cards it relies on.
    cards: Vec<String>,
}

impl Core {
    pub fn propose_wave(&mut self, sig: &mut Signals, w: &mut World) -> ApiResult<()> {
        let Some(plan) = sig.engine.plan(MIN_REWARD_R) else {
            self.event("proposal", "No proposal".into(), "The wave is confirmed, but no stop and target fit it.".into(), Severity::Info, None);
            return Ok(());
        };
        let leg = sig.engine.wave().leg.clone();
        let open_until = self.clock + OPEN_FOR.max(2 * self.setup.tf.ms());
        let mut cards = needed(&self.facts.rules.config);
        if plan.direction == Direction::Short {
            cards.push(RULE_BEARISH.into());
        }
        let idea = Idea {
            direction: plan.direction,
            kind: OrderType::Market,
            entry: plan.entry,
            stop: plan.stop,
            target: plan.target,
            expires_at: leg.as_ref().and_then(|l| l.expires_at).map_or(open_until, |e| e.min(open_until)),
            leg,
            cards,
        };
        if self.propose(idea, sig, w)? {
            sig.engine.mark_proposed();
            self.marks.push(self.done);
        }
        Ok(())
    }

    pub fn propose_signal(&mut self, s: &StrategySignal, sig: &Signals, w: &mut World) -> ApiResult<()> {
        let Some(spec) = self.setup.spec.clone() else { return Ok(()) };
        // One position at a time, as in the experiments the strategy was judged by.
        let busy = !self.broker.positions().is_empty() || self.waiting().next().is_some() || self.proposals.iter().any(|p| p.status == ProposalStatus::Pending);
        if busy || spec.management.max_trades_per_day.is_some_and(|m| self.broker.account().trades_today >= m) {
            return Ok(());
        }
        let kind = match spec.entry {
            EntryRule::Market {} => OrderType::Market,
            EntryRule::Limit { .. } => OrderType::Limit,
            EntryRule::Stop { .. } => OrderType::Stop,
        };
        let mut cards = needed(&self.facts.rules.config);
        if s.direction == Direction::Short {
            cards.push(RULE_BEARISH.into());
        }
        cards.extend(cited(&spec.entry_when));
        cards.sort();
        cards.dedup();
        let wave = sig.engine.wave();
        let idea = Idea {
            direction: s.direction,
            kind,
            entry: s.entry,
            stop: s.stop,
            target: s.target,
            expires_at: self.clock + OPEN_FOR.max(spec.base_tf.ms()),
            leg: wave.leg.clone().filter(|l| l.direction == s.direction),
            cards,
        };
        self.propose(idea, sig, w).map(|_| ())
    }

    fn setup_name(&self) -> String {
        self.setup.spec.as_ref().map_or("wave".into(), |s| s.name.clone())
    }

    fn request(&self, p: &Proposal) -> OrderRequest {
        let expires_bars = self.setup.spec.as_ref().and_then(|s| match s.entry {
            EntryRule::Limit { expires_bars, .. } | EntryRule::Stop { expires_bars, .. } => {
                Some(expires_bars.saturating_mul((s.base_tf.minutes() / self.setup.tf.minutes()).max(1) as u32))
            }
            EntryRule::Market {} => None,
        });
        OrderRequest {
            client_key: format!("proposal:{}", p.id),
            side: Side::of(p.direction),
            kind: p.kind,
            qty: p.qty,
            price: (p.kind != OrderType::Market).then_some(p.entry),
            stop_loss: Some(p.stop),
            take_profit: Some(p.target),
            expires_bars,
            setup: Some(self.setup_name()),
            note: None,
            proposal_id: Some(p.id.clone()),
        }
    }

    fn unapproved(&self, direction: Direction, cards: &[String]) -> Vec<String> {
        let r = &self.facts.rules;
        let mut out = r.config.unapproved(Some(direction));
        out.extend(cards.iter().filter(|c| !r.cards.iter().any(|x| x.id == **c && x.approved)).cloned());
        out.sort();
        out.dedup();
        out
    }

    /// Every reason against executing it now: approvals first, then the risk gate.
    fn against(&self, p: &Proposal, cards: &[String], sig: &Signals) -> (RiskDecision, Vec<String>) {
        let risk = self.gate(&self.request(p), None, sig, self.now);
        let mut why = Vec::new();
        let missing = self.unapproved(p.direction, cards);
        if !missing.is_empty() {
            why.push(format!("These rule cards are not approved: {}.", missing.join(", ")));
        }
        why.extend(risk.reasons.iter().cloned());
        (risk, why)
    }

    /// Returns true when the proposal is open for a decision or already executed.
    fn propose(&mut self, idea: Idea, sig: &Signals, w: &mut World) -> ApiResult<bool> {
        let i = self.facts.instrument.clone();
        let suggested = self.size(idea.entry, idea.stop, self.setup.config.risk_pct);
        let qty = if suggested.qty > 0.0 { suggested.qty } else { i.min_qty };
        let distance = (idea.entry - idea.stop).abs();
        let id = self.next_proposal();
        let evidence = w.app.measure("evidence", |_| sig.engine.evidence(Some(idea.direction), &self.context(self.now, Vec::new())));
        let mut p = Proposal {
            id: id.clone(),
            session_id: self.setup.id.clone(),
            created_at: self.clock,
            expires_at: idea.expires_at,
            direction: idea.direction,
            kind: idea.kind,
            entry: idea.entry,
            stop: idea.stop,
            target: idea.target,
            qty,
            risk_micros: 0,
            reward_r: if distance > 0.0 { (idea.target - idea.entry).abs() / distance } else { 0.0 },
            est_cost_micros: self.broker.estimate_cost(qty, idea.entry),
            status: ProposalStatus::Pending,
            decided_at: None,
            decided_by: None,
            reason: None,
            evidence,
            leg: idea.leg,
            review: None,
            risk: RiskDecision { allowed: false, at: self.clock, checks: vec![], reasons: vec![], risk_micros: None, est_cost_micros: None, limits_hash: String::new() },
            rules: idea.cards.iter().map(|c| self.versioned(c)).collect(),
            order_id: None,
        };
        let (risk, mut why) = w.app.measure("risk", |_| self.against(&p, &idea.cards, sig));
        if suggested.qty <= 0.0 {
            why.push(suggested.note);
        }
        p.risk_micros = risk.risk_micros.unwrap_or(0);
        p.risk = risk;

        let market = sig.engine.market_state(&self.context(self.now, why.clone()));
        let inputs = w.inputs(&self.setup, &id, self.clock, &market, idea.direction)?;
        let case = Case {
            at: self.clock,
            instrument: &i,
            market: &market,
            direction: Some(idea.direction),
            entry: Some(p.entry),
            stop: Some(p.stop),
            target: Some(p.target),
            risk: Some(&p.risk),
            precedents: &inputs.precedents,
            beliefs: &inputs.beliefs,
        };
        let mut review = w.app.measure("review", |_| traddy_swarm::review(&case, &review_id(&id), self.clock));
        review.session_id = Some(self.setup.id.clone());
        review.proposal_id = Some(id.clone());
        w.review(&self.setup, &review)?;
        let vetoed = review.verdict.outcome == JudgeOutcome::Reject;
        p.review = Some(review);

        let side = if idea.direction == Direction::Long { "Long" } else { "Short" };
        let prices = format!("{side} at {}, stop {}, target {}.", p.entry, p.stop, p.target);
        if !why.is_empty() {
            p.status = ProposalStatus::Blocked;
            p.decided_at = Some(self.clock);
            p.decided_by = Some("system".into());
            p.reason = Some(why.join(" "));
            self.keep(p);
            self.event("proposal", "Proposal blocked".into(), format!("{prices} {}", why.join(" ")), Severity::Warn, Some(id));
            return Ok(false);
        }
        self.keep(p);
        self.event("proposal", "New paper proposal".into(), prices, Severity::Good, Some(id.clone()));
        if self.setup.config.auto_paper {
            if vetoed {
                self.event("proposal", "Left for you to decide".into(), "A reviewer vetoed this proposal, so it was not approved automatically.".into(), Severity::Warn, Some(id));
            } else if let Some(no) = self.no_automation() {
                self.event("proposal", "Left for you to decide".into(), no, Severity::Warn, Some(id));
            } else {
                self.decide(&id, true, None, "auto paper", sig)?;
                return Ok(true);
            }
        }
        self.needs_decision = Some("A proposal needs your decision.".into());
        Ok(true)
    }

    /// Why the funded account forbids approving without a person.
    fn no_automation(&self) -> Option<String> {
        let s = self.account_status()?;
        match s.capabilities.iter().find(|c| c.name == "automation") {
            Some(c) if c.allowed => None,
            Some(c) => Some(format!("The funded account does not allow automation. {}", c.reason)),
            None => Some("The funded account does not say whether automation is allowed.".into()),
        }
    }

    fn versioned(&self, card: &str) -> String {
        let v = self.facts.rules.cards.iter().find(|c| c.id == card).map_or(0, |c| c.version);
        format!("{card}@{v}")
    }

    pub fn decide(&mut self, id: &str, approve: bool, reason: Option<String>, by: &str, sig: &Signals) -> ApiResult<()> {
        let i = self.proposals.iter().position(|p| p.id == id).ok_or_else(|| ApiError::not_found("proposal", id))?;
        let p = self.proposals.get(i).map(Arc::clone).ok_or_else(|| ApiError::not_found("proposal", id))?;
        if p.status != ProposalStatus::Pending {
            let why = p.reason.clone().map_or(String::new(), |r| format!(" {r}"));
            return Err(ApiError::refused(format!("This proposal can no longer be decided, because it {}.{why}", status_word(p.status))));
        }
        if !approve {
            self.settle_proposal(i, ProposalStatus::Rejected, by, reason.clone(), None);
            self.event("proposal", "Proposal rejected".into(), reason.unwrap_or_else(|| "No reason was given.".into()), Severity::Info, Some(id.into()));
            return Ok(());
        }
        // Each bar settles what is overdue, but a live file can fall silent while the time runs on.
        if self.setup.live && p.expires_at <= self.now {
            self.settle_proposal(i, ProposalStatus::Expired, "system", Some("Nobody decided in time.".into()), None);
            self.event("proposal", "Proposal expired".into(), "The approval came too late.".into(), Severity::Info, Some(id.into()));
            return Ok(());
        }
        let cards: Vec<String> = p.rules.iter().filter_map(|r| r.rsplit_once('@').map(|(c, _)| c.to_string())).collect();
        let (risk, why) = self.against(&p, &cards, sig);
        if let Some(p) = self.proposals.get_mut(i).map(Arc::make_mut) {
            p.risk = risk;
        }
        if !why.is_empty() {
            self.settle_proposal(i, ProposalStatus::Blocked, by, Some(why.join(" ")), None);
            self.event("proposal", "Approval refused".into(), format!("Checked again before execution. {}", why.join(" ")), Severity::Warn, Some(id.into()));
            return Ok(());
        }
        let o = self.place(&self.request(&p), sig);
        let order_id = o.order.as_ref().map(|o| o.id.clone());
        if o.accepted {
            self.settle_proposal(i, ProposalStatus::Executed, by, reason, order_id.clone());
            let who = if by == "person" { "You approved it." } else { "It was approved automatically, after passing the same checks." };
            self.event("proposal", "Proposal executed on paper".into(), who.into(), Severity::Good, Some(id.into()));
        } else {
            self.settle_proposal(i, ProposalStatus::Blocked, by, Some(o.message), order_id);
        }
        Ok(())
    }

    pub fn expire(&mut self) {
        for i in 0..self.proposals.len() {
            let due = self.proposals.get(i).is_some_and(|p| p.status == ProposalStatus::Pending && p.expires_at <= self.clock);
            if due {
                let id = self.proposals.get(i).map(|p| p.id.clone());
                self.settle_proposal(i, ProposalStatus::Expired, "system", Some("Nobody decided in time.".into()), None);
                self.event("proposal", "Proposal expired".into(), "Nobody decided in time.".into(), Severity::Info, id);
            }
        }
    }
}

/// The cards every proposal needs.
pub(crate) fn needed(c: &SignalConfig) -> Vec<String> {
    let none = SignalConfig { approved: Vec::new(), ..c.clone() };
    none.unapproved(None)
}

/// Rule cards a strategy's conditions cite.
pub(crate) fn cited(r: &Rule) -> Vec<String> {
    let mut out: Vec<String> = r.cite.iter().map(|c| c.split('@').next().unwrap_or(c).to_string()).collect();
    match &r.when {
        Condition::All { rules } | Condition::Any { rules } => rules.iter().for_each(|r| out.extend(cited(r))),
        Condition::Not { rule } => out.extend(cited(rule)),
        _ => {}
    }
    out
}

fn status_word(s: ProposalStatus) -> &'static str {
    match s {
        ProposalStatus::Pending => "is still open",
        ProposalStatus::Approved => "was already approved",
        ProposalStatus::Executed => "was already executed",
        ProposalStatus::Rejected => "was already rejected",
        ProposalStatus::Expired => "has expired",
        ProposalStatus::Blocked => "is blocked",
    }
}

impl Action {
    /// Whether the action was a decision of the trader, not news from outside.
    pub fn by_trader(&self) -> bool {
        matches!(self, Action::Order { .. } | Action::Cancel { .. } | Action::Modify { .. } | Action::Close { .. } | Action::Flatten | Action::Decide { .. } | Action::Finish)
    }
}
