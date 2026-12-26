//! The versioned picture of one market at one instant, and what a chart draws over the bars.
use crate::text::{price, side_word};
use crate::{SignalEngine, StateContext};
use traddy_domain::*;
use traddy_market::calendar;

const MAX_LEVELS: usize = 24;

impl SignalEngine {
    pub(crate) fn feed(&self, ctx: &StateContext) -> FeedQuality {
        let make = |status: FeedStatus, age_ms: Option<Ms>, note: String| FeedQuality { status, age_ms, note };
        if self.last_bar().is_none() {
            return make(FeedStatus::Unknown, None, "There is no price data yet.".into());
        }
        // In replay the simulated clock is the present, so the wall clock says nothing about age.
        let age = if ctx.live { ctx.now.saturating_sub(self.clock()) } else { 0 };
        if self.wave.in_gap() {
            return make(FeedStatus::Gap, Some(age), "Price data was missing a moment ago. Waiting for complete candles.".into());
        }
        if !ctx.live {
            return make(FeedStatus::Fresh, Some(0), "Replay: every bar up to the clock is present.".into());
        }
        if age < -self.base.ms() {
            return make(FeedStatus::Unknown, Some(age), "The latest bar is dated in the future. Check the time zone of the file.".into());
        }
        match ctx.max_quote_age_ms {
            // Without a limit nobody has said what "fresh" means, and guessing would open a gate.
            None => make(FeedStatus::Unknown, Some(age), "No maximum data age is set, so freshness cannot be judged.".into()),
            Some(limit) if age > limit => make(FeedStatus::Stale, Some(age), format!("The latest price is {} old, more than the {} allowed.", span(age), span(limit))),
            Some(_) => make(FeedStatus::Fresh, Some(age), format!("The latest bar closed {} ago.", span(age.max(0)))),
        }
    }

    pub(crate) fn liquidity(&self) -> Liquidity {
        let ticks = self.last_bar().map(|b| b.s as i64).filter(|s| *s > 0);
        let typical = self.inst.typical_spread_ticks;
        let ratio = ticks.filter(|_| typical > 0).map(|s| s as f64 / typical as f64);
        let label = match (ticks, ratio) {
            (None, _) => "Spread unknown.",
            (_, None) => "No usual spread to compare with.",
            (_, Some(r)) if r > 2.0 => "Spread very wide.",
            (_, Some(r)) if r > 1.5 => "Spread wider than usual.",
            _ => "Spread normal.",
        };
        Liquidity {
            spread: ticks.map(|t| self.inst.to_price(t)),
            spread_ticks: ticks,
            spread_ratio: ratio,
            volume_ratio: self.activity.volume_ratio(),
            label: label.into(),
        }
    }

    /// Current session and its limits, found in quarter hours because every session starts on one.
    fn session(&self) -> SessionInfo {
        const STEP: Ms = 15 * MINUTE;
        const MAX: Ms = 4 * DAY;
        let Some(last) = self.last_bar() else {
            return SessionInfo { name: SessionName::Closed, started_at: None, ends_at: None };
        };
        let name = session_at(last.t);
        let here = last.t.div_euclid(STEP) * STEP;
        let (mut from, mut to) = (here, here + STEP);
        while session_at(from - STEP) == name && here - from < MAX {
            from -= STEP;
        }
        while session_at(to) == name && to - here < MAX {
            to += STEP;
        }
        SessionInfo { name, started_at: (here - from < MAX).then_some(from), ends_at: (to - here < MAX).then_some(to) }
    }

    pub fn market_state(&self, ctx: &StateContext) -> MarketState {
        let evidence = self.evidence(None, ctx);
        let quality = self.feed(ctx);
        let last = self.last_price();
        let mut levels = self.levels().to_vec();
        if let Some(p) = last {
            levels.sort_by(|a, b| (a.price - p).abs().total_cmp(&(b.price - p).abs()));
        }
        levels.truncate(MAX_LEVELS);
        let change = self.last_bar().zip(self.book.day_reference()).filter(|(_, r)| *r > 0).map(|(b, r)| (b.c - r) as f64 / r as f64 * 100.0);
        MarketState {
            schema: 1,
            dataset_id: ctx.dataset_id.clone(),
            instrument_id: self.inst.id.clone(),
            provenance: ctx.provenance,
            event_time: self.clock(),
            ingested_at: ctx.now,
            price: last,
            change_day_pct: change,
            structure: [Tf::H4, Tf::H1, Tf::M15, Tf::M5].into_iter().filter(|tf| *tf >= self.base).map(|tf| self.structure(tf)).collect(),
            levels,
            wave: self.wave().clone(),
            liquidity: self.liquidity(),
            volatility: self.volatility(),
            session: self.session(),
            news: ctx.news.clone(),
            correlations: ctx.correlations.clone(),
            uncertainty: self.uncertainty(ctx, &quality, &evidence),
            decision: self.decision(ctx, &evidence, &quality),
            evidence,
            quality,
        }
    }

    fn decision(&self, ctx: &StateContext, e: &EvidenceMatrix, feed: &FeedQuality) -> Decision {
        let w = self.wave();
        let dir = w.direction.map_or("", side_word);
        let mut reasons = Vec::new();
        let headline = match e.outcome {
            DecisionWord::Blocked => {
                reasons.extend(ctx.blockers.iter().cloned());
                format!("Blocked. {}", ctx.blockers.first().map_or("", String::as_str))
            }
            DecisionWord::Candidate => format!("Candidate. The {dir} wave is confirmed and {} of 6 groups support it.", e.supports),
            DecisionWord::Watch if matches!(w.state, WaveState::WaveConfirmed) => {
                let why = e.vetoes.first().cloned().unwrap_or_else(|| format!("Only {} of 6 groups support it.", e.supports));
                format!("Watch. The {dir} wave is confirmed, but not a candidate. {why}")
            }
            DecisionWord::Watch => format!("Watch. {}", w.next),
            DecisionWord::Wait if feed.status != FeedStatus::Fresh => format!("Wait. {}", feed.note),
            DecisionWord::Wait => match (w.state, self.wave.range()) {
                (WaveState::RangeOrNoise, (Some(h), Some(l))) => format!("Wait. Price is ranging inside {} to {}.", price(&self.inst, l), price(&self.inst, h)),
                (WaveState::Abstain, _) => format!("Wait. {}", w.abstain_reasons.first().map_or("The evidence is contradictory.", String::as_str)),
                _ => format!("Wait. {}", w.next),
            },
        };
        reasons.extend(e.vetoes.iter().cloned());
        if self.waves_possible() {
            reasons.push(w.next.clone());
        }
        reasons.extend(e.items.iter().filter(|i| i.verdict == EvidenceVerdict::Opposes).map(|i| i.summary.clone()));
        let mut seen: Vec<String> = Vec::new();
        for r in reasons {
            if !seen.contains(&r) {
                seen.push(r);
            }
        }
        Decision { word: e.outcome, headline, reasons: seen }
    }

    fn uncertainty(&self, ctx: &StateContext, feed: &FeedQuality, e: &EvidenceMatrix) -> Vec<String> {
        let mut out = Vec::new();
        if feed.status != FeedStatus::Fresh {
            out.push(feed.note.clone());
        }
        out.extend(e.items.iter().filter(|i| i.verdict == EvidenceVerdict::Missing && i.group != EvidenceGroup::DataQuality).map(|i| i.summary.clone()));
        if let Some(b) = self.last_bar() {
            if b.s <= 0 {
                out.push("The data has no spread, so trading cost is unknown.".into());
            }
            if b.v <= 0 {
                out.push("The data has no volume, so participation is unknown.".into());
            }
        }
        if self.volatility().regime == VolRegime::Unknown {
            out.push("There is too little history to say whether volatility is unusual.".into());
        }
        if self.inst.verified_at.is_none() {
            out.push(format!("The contract details of {} are not confirmed against your broker.", self.inst.symbol));
        }
        if !self.wave().unapproved_rules.is_empty() {
            out.push(format!("Rule cards waiting for approval: {}.", self.wave().unapproved_rules.join(", ")));
        }
        if ctx.provenance == Provenance::Synthetic {
            out.push("This is generated data, not a real market.".into());
        }
        out
    }

    /// Everything a chart draws from `from` on, limited to what was known at the clock.
    pub fn overlays(&self, tf: Tf, from: Ms, news: &NewsIndex) -> Overlays {
        let to = self.clock();
        // Never further back than the bars kept: a chart cannot show more, and "from the beginning" would
        // otherwise list the sessions of half a century.
        let oldest = Tf::ALL.into_iter().filter_map(|t| self.bars(t).first()).map(|b| b.t).min().unwrap_or(to);
        let from = from.clamp(oldest.min(to), to);
        let mut waves: Vec<WaveLeg> = self.confirmed_waves().iter().filter(|w| w.confirmed_at.unwrap_or(w.indication_at) >= from).cloned().collect();
        // The confirmed list keeps the wave as it was when it was confirmed; the one in progress is added once.
        if let Some(leg) = self.wave().leg.as_ref().filter(|l| l.confirmed_at.is_none()) {
            waves.push(leg.clone());
        }
        Overlays {
            as_of: to,
            levels: self.levels().to_vec(),
            swings: self.swings(tf).iter().filter(|s| s.t >= from).cloned().collect(),
            waves,
            sessions: if from < to { calendar::session_spans(from, to) } else { Vec::new() },
            news: news.between(from, to, Impact::Medium).cloned().collect(),
        }
    }
}

fn span(ms: Ms) -> String {
    let s = ms / SECOND;
    match s {
        0..=119 => format!("{s} seconds"),
        120..=7199 => format!("{} minutes", s / 60),
        7200..=172_799 => format!("{} hours", s / 3600),
        _ => format!("{} days", s / 86_400),
    }
}
