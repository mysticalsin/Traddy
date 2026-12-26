//! Answers one rule in one direction. An answer is yes, no, or unknown (`None`) while data is missing.
//! Unknown stays unknown under `Not`, so a strategy never trades because an indicator had no value yet.
use crate::indicators::TfState;
use crate::view::MarketView;
use traddy_domain::*;

/// Differences smaller than this many ticks are rounding noise, not a price above an average.
const NOISE: f64 = 1e-7;

pub struct Scope<'a> {
    pub states: &'a [TfState],
    pub base_tf: Tf,
    pub instrument: &'a Instrument,
    pub market: &'a dyn MarketView,
    pub news: &'a NewsIndex,
}

/// An answer and the numbers behind it.
pub struct Answer {
    pub pass: Option<bool>,
    pub observed: String,
}

fn known(pass: bool, observed: String) -> Answer {
    Answer { pass: Some(pass), observed }
}
fn unknown(why: &str) -> Answer {
    Answer { pass: None, observed: why.into() }
}

/// How far a wave has come. 0 for states that are not on the way to a trade.
pub fn wave_progress(s: WaveState) -> u32 {
    match s {
        WaveState::Unknown | WaveState::RangeOrNoise | WaveState::Abstain => 0,
        WaveState::IndicationCandidate => 1,
        WaveState::IndicationConfirmed => 2,
        WaveState::CorrectionPending => 3,
        WaveState::CorrectionObserved => 4,
        WaveState::ContinuationPending => 5,
        WaveState::WaveConfirmed => 6,
        WaveState::PaperProposal => 7,
    }
}

/// Level kinds are written for longs; a short looks at the mirror image.
pub fn mirror_level(k: LevelKind) -> LevelKind {
    use LevelKind::*;
    match k {
        PriorDayHigh => PriorDayLow,
        PriorDayLow => PriorDayHigh,
        PriorWeekHigh => PriorWeekLow,
        PriorWeekLow => PriorWeekHigh,
        SessionHigh => SessionLow,
        SessionLow => SessionHigh,
        SwingHigh => SwingLow,
        SwingLow => SwingHigh,
        DayOpen | RoundNumber | Manual => k,
    }
}

/// The last completed leg in the trade direction: from the extreme it started at to the extreme it reached.
pub fn last_leg(swings: &[Swing], direction: Direction, clock: Ms) -> Option<(f64, f64)> {
    let (end_kind, start_kind) = match direction {
        Direction::Long => (SwingKind::High, SwingKind::Low),
        Direction::Short => (SwingKind::Low, SwingKind::High),
    };
    let known = |s: &&Swing| s.confirmed_at <= clock;
    let end = swings.iter().rev().filter(known).find(|s| s.kind == end_kind)?;
    let start = swings.iter().rev().filter(known).find(|s| s.kind == start_kind && s.t < end.t)?;
    Some((start.price, end.price))
}

impl Scope<'_> {
    fn state(&self, tf: Tf) -> Option<&TfState> {
        self.states.iter().find(|s| s.tf == tf)
    }

    /// Groups are answered from their parts without building text, because this runs on every bar.
    pub fn rule(&self, r: &Rule, dir: Direction) -> Option<bool> {
        match &r.when {
            Condition::All { rules } => {
                let mut out = Some(!rules.is_empty());
                for c in rules {
                    match self.rule(c, dir) {
                        Some(true) => {}
                        Some(false) => return Some(false),
                        None => out = None,
                    }
                }
                out
            }
            Condition::Any { rules } => {
                let mut out = Some(false);
                for c in rules {
                    match self.rule(c, dir) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => out = None,
                    }
                }
                out
            }
            Condition::Not { rule } => self.rule(rule, dir).map(|x| !x),
            leaf => self.leaf(leaf, dir, false).pass,
        }
    }

    /// Ids of the rules that hold, parents first. Rules under a passing `Not` failed, so they are left out.
    pub fn passing(&self, r: &Rule, dir: Direction, out: &mut Vec<String>) {
        if self.rule(r, dir) != Some(true) {
            return;
        }
        out.push(r.id.clone());
        if let Condition::All { rules } | Condition::Any { rules } = &r.when {
            rules.iter().for_each(|c| self.passing(c, dir, out));
        }
    }

    /// Answers a single condition. `text` asks for the numbers in words as well.
    pub fn leaf(&self, c: &Condition, dir: Direction, text: bool) -> Answer {
        let sign = dir.sign() as f64;
        let long = dir == Direction::Long;
        let say = |f: &dyn Fn() -> String| if text { f() } else { String::new() };
        let price = |ticks: f64| fmt_price(self.instrument, ticks);
        const EARLY: &str = "Not enough closed bars yet.";
        // Every tf-based answer needs that bar length's state and at least one closed bar.
        let at = |tf: Tf| self.state(tf).and_then(|s| Some((s, *s.last()?)));
        match c {
            Condition::All { .. } | Condition::Any { .. } | Condition::Not { .. } => unknown("A group has no value of its own."),
            Condition::Wave { state } => {
                let w = self.market.wave();
                let now = if w.direction == Some(dir) { wave_progress(w.state) } else { 0 };
                known(now > 0 && now >= wave_progress(*state), say(&|| format!("Wave is {:?}, direction {}.", w.state, dir_word(w.direction))))
            }
            Condition::BreakOfStructure { tf, within_bars } => {
                let Some((s, _)) = at(*tf) else { return unknown(EARLY) };
                match s.break_age(dir) {
                    Some(age) => known(age < *within_bars, say(&|| format!("Last break was {age} closed bars ago."))),
                    None => known(false, say(&|| "No break seen yet.".into())),
                }
            }
            Condition::Retrace { tf, min_frac, max_frac } => {
                let Some((_, bar)) = at(*tf) else { return unknown(EARLY) };
                let Some((from, to)) = last_leg(self.market.swings(*tf), dir, self.market.clock()) else {
                    return unknown("No completed leg yet.");
                };
                let (from, to) = (self.instrument.to_ticks(from), self.instrument.to_ticks(to));
                let size = (to - from) * dir.sign();
                if size <= 0 {
                    return known(false, say(&|| "The last leg did not go this way.".into()));
                }
                let back = ((to - bar.c) * dir.sign()) as f64 / size as f64;
                known(
                    back >= min_frac - 1e-12 && back <= max_frac + 1e-12,
                    say(&|| format!("Given back {:.0}% of the leg from {} to {}.", back * 100.0, price(from as f64), price(to as f64))),
                )
            }
            Condition::LevelReaction { kinds, reactions, within_bars } => {
                let Some((s, bar)) = at(self.base_tf) else { return unknown(EARLY) };
                let since = s.open_of_last(*within_bars).unwrap_or(bar.t);
                let hit = self.market.levels().iter().find_map(|l| {
                    let kind = if long { l.kind } else { mirror_level(l.kind) };
                    // The reaction must have left price on the trade's side of the level.
                    let right_side = (bar.c - self.instrument.to_ticks(l.price)) * dir.sign() > 0;
                    if !kinds.contains(&kind) || !right_side {
                        return None;
                    }
                    let t = l.touches.iter().find(|t| t.at > since && t.at <= self.market.clock() && reactions.contains(&t.kind))?;
                    Some((l, t))
                });
                let observed = say(&|| match hit {
                    Some((l, t)) => format!("{} of {} at {} UTC.", touch_word(t.kind), l.label, iso_minute(t.at)),
                    None => "No such reaction in the window.".into(),
                });
                known(hit.is_some(), observed)
            }
            Condition::MaSide { tf, kind, length } => {
                let Some((s, bar)) = at(*tf) else { return unknown(EARLY) };
                let Some(ma) = s.ma(*kind, *length).0 else { return unknown(EARLY) };
                known((bar.c as f64 - ma) * sign > NOISE, say(&|| format!("Close {}, average {}.", price(bar.c as f64), price(ma))))
            }
            Condition::MaCross { tf, kind, fast, slow } => {
                let Some((s, _)) = at(*tf) else { return unknown(EARLY) };
                let ((f1, f0), (s1, s0)) = (s.ma(*kind, *fast), s.ma(*kind, *slow));
                let (Some(f1), Some(f0), Some(s1), Some(s0)) = (f1, f0, s1, s0) else { return unknown(EARLY) };
                known(
                    (f0 - s0) * sign <= NOISE && (f1 - s1) * sign > NOISE,
                    say(&|| format!("Fast {} was {}, slow {} was {}.", price(f1), price(f0), price(s1), price(s0))),
                )
            }
            Condition::Rsi { tf, length, is, value } => {
                let Some((s, _)) = at(*tf) else { return unknown(EARLY) };
                let Some(raw) = s.rsi(*length) else { return unknown(EARLY) };
                let x = if long { raw } else { 100.0 - raw };
                let pass = match is {
                    Cmp::Above => x > value + 1e-9,
                    Cmp::Below => x < value - 1e-9,
                };
                known(pass, say(&|| format!("RSI is {raw:.1}.")))
            }
            Condition::Channel { tf, length } => {
                let Some((s, bar)) = at(*tf) else { return unknown(EARLY) };
                let Some((hi, lo)) = s.channel(*length) else { return unknown(EARLY) };
                let edge = if long { hi } else { lo };
                known((bar.c - edge) * dir.sign() > 0, say(&|| format!("Close {}, edge {}.", price(bar.c as f64), price(edge as f64))))
            }
            Condition::VwapSide {} => {
                let Some((_, bar)) = at(self.base_tf) else { return unknown(EARLY) };
                let Some(v) = self.market.vwap() else { return unknown("There is no volume, so there is no VWAP.") };
                let v = v / self.instrument.tick_size;
                known((bar.c as f64 - v) * sign > NOISE, say(&|| format!("Close {}, VWAP {}.", price(bar.c as f64), price(v))))
            }
            Condition::AtrRank { tf, min_pct, max_pct } => {
                let Some(rank) = self.state(*tf).and_then(TfState::atr_rank) else { return unknown(EARLY) };
                known(rank >= *min_pct && rank <= *max_pct, say(&|| format!("Volatility rank is {rank:.0}.")))
            }
            Condition::Efficiency { tf, length, min } => {
                let Some(e) = self.state(*tf).and_then(|s| s.efficiency(*length)) else { return unknown(EARLY) };
                known(e >= min - 1e-12, say(&|| format!("Efficiency is {e:.2}.")))
            }
            Condition::SessionIn { sessions } => {
                // The instant the trade would be placed, which is the close of the bar.
                let now = session_at(self.market.clock());
                known(sessions.contains(&now), say(&|| format!("Session is {now:?}.")))
            }
            Condition::NewsClear { minutes_before, minutes_after, min_impact } => {
                let t = self.market.clock();
                if let Some(e) = self.news.near(t, *minutes_before, *minutes_after, *min_impact) {
                    return known(false, say(&|| format!("{} is at {} UTC.", e.title, iso_minute(e.at))));
                }
                if !self.news.covers(t) {
                    return unknown("No calendar covers this time, so upcoming news is unknown.");
                }
                known(true, say(&|| "No release in the window.".into()))
            }
            Condition::Candle { tf, pattern } => {
                let Some((s, b)) = at(*tf) else { return unknown(EARLY) };
                let body = (b.c - b.o) * dir.sign();
                let pass = match pattern {
                    CandlePattern::StrongBody => body > 0 && body as i128 * 10 >= b.range() as i128 * 6,
                    CandlePattern::RejectionWick => {
                        // For a long: the wick below the body, at least half the bar and twice the body.
                        let wick = if long { b.o.min(b.c) - b.l } else { b.h - b.o.max(b.c) };
                        wick > 0 && wick as i128 * 2 >= b.range() as i128 && wick as i128 >= body.abs() as i128 * 2
                    }
                    CandlePattern::Engulfing | CandlePattern::InsideBar => {
                        let Some(p) = s.before_last() else { return unknown(EARLY) };
                        if *pattern == CandlePattern::InsideBar {
                            b.h <= p.h && b.l >= p.l
                        } else {
                            let before = (p.c - p.o) * dir.sign();
                            body > 0 && before < 0 && (b.c - p.o) * dir.sign() >= 0 && (p.c - b.o) * dir.sign() >= 0 && body > -before
                        }
                    }
                };
                known(pass, say(&|| format!("Open {}, high {}, low {}, close {}.", price(b.o as f64), price(b.h as f64), price(b.l as f64), price(b.c as f64))))
            }
        }
    }
}

pub fn fmt_price(i: &Instrument, ticks: f64) -> String {
    format!("{:.*}", i.price_decimals as usize, ticks * i.tick_size)
}

fn dir_word(d: Option<Direction>) -> &'static str {
    match d {
        Some(Direction::Long) => "long",
        Some(Direction::Short) => "short",
        None => "none",
    }
}

fn touch_word(k: TouchKind) -> &'static str {
    match k {
        TouchKind::Approach => "Approach",
        TouchKind::Rejection => "Rejection",
        TouchKind::Acceptance => "Acceptance",
        TouchKind::Break => "Break",
        TouchKind::Retest => "Retest",
        TouchKind::WickOnly => "Wick through",
    }
}
