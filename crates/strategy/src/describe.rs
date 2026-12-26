//! Conditions in plain English.
use crate::eval::mirror_level;
use traddy_domain::*;

/// Written for the long side, the way strategies are stored.
pub fn describe(c: &Condition) -> String {
    describe_for(c, Direction::Long)
}

/// The same condition as it applies to one direction.
pub fn describe_for(c: &Condition, dir: Direction) -> String {
    let long = dir == Direction::Long;
    let above = if long { "above" } else { "below" };
    let (high, low) = if long { ("high", "low") } else { ("low", "high") };
    match c {
        Condition::All { rules } => match rules.len() {
            1 => describe_for(&rules[0].when, dir),
            n => format!("All {n} of these hold"),
        },
        Condition::Any { rules } => format!("At least one of these {} holds", rules.len()),
        Condition::Not { rule } => format!("Not: {}", lower_first(&describe_for(&rule.when, dir))),
        Condition::Wave { state } => {
            let what = match state {
                WaveState::IndicationCandidate => "a bar has broken a swing and is waiting to close beyond it",
                WaveState::IndicationConfirmed => "a bar body has closed beyond a swing",
                WaveState::CorrectionPending => "the break is in and the correction is awaited",
                WaveState::CorrectionObserved => "the correction has been seen",
                WaveState::ContinuationPending => "the correction is done and the continuation is awaited",
                WaveState::WaveConfirmed => "break, correction and continuation are all confirmed",
                WaveState::PaperProposal => "a paper proposal was made",
                WaveState::Unknown | WaveState::RangeOrNoise | WaveState::Abstain => "there is no wave",
            };
            format!("Wave {}: {what}", if long { "up" } else { "down" })
        }
        Condition::BreakOfStructure { tf, within_bars } => {
            format!("Break of structure on {}: a close {above} the last confirmed swing {high}, {}", tf.label(), within(*within_bars))
        }
        Condition::Retrace { tf, min_frac, max_frac } => {
            format!("Price has given back {} to {} of the last leg {} on {}", pct(*min_frac), pct(*max_frac), if long { "up" } else { "down" }, tf.label())
        }
        Condition::LevelReaction { kinds, reactions, within_bars } => {
            let kinds: Vec<_> = kinds.iter().map(|k| level_name(if long { *k } else { mirror_level(*k) })).collect();
            let reactions: Vec<_> = reactions.iter().map(|k| touch_name(*k)).collect();
            format!("{} at the {} {}, with price now {above} it", upper_first(&any_of(&reactions)), any_of(&kinds), within(*within_bars))
        }
        Condition::MaSide { tf, kind, length } => format!("Close {above} the {length}-bar {} on {}", ma(*kind), tf.label()),
        Condition::MaCross { tf, kind, fast, slow } => {
            format!("The {fast}-bar {k} crosses {above} the {slow}-bar {k} on {}", tf.label(), k = ma(*kind))
        }
        Condition::Rsi { tf, length, is, value } => {
            let below = (*is == Cmp::Below) == long;
            let value = if long { *value } else { 100.0 - value };
            format!("RSI over {length} bars is {} {} on {}", if below { "below" } else { "above" }, num(value), tf.label())
        }
        Condition::Channel { tf, length } => {
            format!("Close {above} the {}est {high} of the previous {length} bars on {}", high, tf.label())
        }
        Condition::VwapSide {} => format!("Close {above} the day's volume-weighted average price"),
        Condition::AtrRank { tf, min_pct, max_pct } => format!(
            "Volatility on {} ranks between {} and {} out of 100 against the previous 100 bars",
            tf.label(),
            num(*min_pct),
            num(*max_pct)
        ),
        Condition::Efficiency { tf, length, min } => format!(
            "Movement over {length} bars on {} is at least {} direct (1 is a straight line, 0 goes nowhere)",
            tf.label(),
            num(*min)
        ),
        Condition::SessionIn { sessions } => {
            let names: Vec<_> = sessions.iter().map(|s| session_name(*s)).collect();
            format!("The bar closes during {}", any_of(&names))
        }
        Condition::NewsClear { minutes_before, minutes_after, min_impact } => {
            let which = match min_impact {
                Impact::None => "any",
                Impact::Low => "low-impact or stronger",
                Impact::Medium => "medium-impact or stronger",
                Impact::High => "high-impact",
            };
            format!("No {which} news within the next {minutes_before} or the last {minutes_after} minutes")
        }
        Condition::Candle { tf, pattern } => {
            let side = if long { "up" } else { "down" };
            match pattern {
                CandlePattern::StrongBody => format!("A strong {side} bar on {}: the body is at least 60% of the range", tf.label()),
                CandlePattern::Engulfing => format!("A {side} bar on {} whose body covers the previous bar's opposite body", tf.label()),
                CandlePattern::RejectionWick => {
                    format!("A long wick at the {low} of the bar on {}: at least half the range and twice the body", tf.label())
                }
                CandlePattern::InsideBar => format!("The bar on {} stays inside the previous bar's range", tf.label()),
            }
        }
    }
}

pub fn entry(e: &EntryRule) -> String {
    match e {
        EntryRule::Market {} => "at the next bar's open".into(),
        EntryRule::Limit { offset_atr, expires_bars } => format!("limit order {} ATR better than the close, kept {expires_bars} bars", num(*offset_atr)),
        EntryRule::Stop { offset_atr, expires_bars } => format!("stop order {} ATR beyond the close, kept {expires_bars} bars", num(*offset_atr)),
    }
}
pub fn stop(s: &StopRule) -> String {
    match s {
        StopRule::Atr { tf, multiple } => format!("{} ATR on {}", num(*multiple), tf.label()),
        StopRule::Swing { tf, buffer_atr } => format!("beyond the last swing on {}, plus {} ATR", tf.label(), num(*buffer_atr)),
        StopRule::WaveCorrection { buffer_atr } => format!("beyond the wave's correction, plus {} ATR", num(*buffer_atr)),
    }
}
pub fn target(t: &TargetRule) -> String {
    match t {
        TargetRule::RMultiple { r } => format!("{}R", num(*r)),
        TargetRule::NextLevel { min_r } => format!("the next level at least {}R away, else {}R", num(*min_r), num(*min_r)),
    }
}

fn ma(k: MaKind) -> &'static str {
    match k {
        MaKind::Ema => "EMA",
        MaKind::Sma => "SMA",
    }
}

/// Shortest exact form: 2, not 2.0.
pub fn num(x: f64) -> String {
    format!("{x}")
}
fn pct(frac: f64) -> String {
    format!("{}%", num((frac * 1e6).round() / 1e4))
}

fn within(n: u32) -> String {
    if n == 1 { "on the last closed bar".into() } else { format!("within the last {n} bars") }
}

fn any_of(items: &[&str]) -> String {
    match items {
        [] => "nothing".into(),
        [one] => (*one).into(),
        [head @ .., last] => format!("{} or {last}", head.join(", ")),
    }
}

pub fn level_name(k: LevelKind) -> &'static str {
    match k {
        LevelKind::PriorDayHigh => "previous day's high",
        LevelKind::PriorDayLow => "previous day's low",
        LevelKind::PriorWeekHigh => "previous week's high",
        LevelKind::PriorWeekLow => "previous week's low",
        LevelKind::SessionHigh => "session high",
        LevelKind::SessionLow => "session low",
        LevelKind::SwingHigh => "swing high",
        LevelKind::SwingLow => "swing low",
        LevelKind::DayOpen => "day's open",
        LevelKind::RoundNumber => "round number",
        LevelKind::Manual => "hand-drawn level",
    }
}

fn touch_name(k: TouchKind) -> &'static str {
    match k {
        TouchKind::Approach => "an approach",
        TouchKind::Rejection => "a rejection",
        TouchKind::Acceptance => "acceptance",
        TouchKind::Break => "a break",
        TouchKind::Retest => "a retest",
        TouchKind::WickOnly => "a wick through",
    }
}

pub fn session_name(s: SessionName) -> &'static str {
    match s {
        SessionName::Asia => "Asia",
        SessionName::London => "London before New York opens",
        SessionName::NewYork => "New York after London closes",
        SessionName::LondonNewYork => "the London and New York overlap",
        SessionName::OffHours => "the hours between sessions",
        SessionName::Closed => "the weekend close",
    }
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// Keeps names such as RSI and EMA in capitals.
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match (c.next(), c.clone().next()) {
        (Some(f), Some(g)) if !g.is_uppercase() => f.to_lowercase().collect::<String>() + c.as_str(),
        _ => s.into(),
    }
}
