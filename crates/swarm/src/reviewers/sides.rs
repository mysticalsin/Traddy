//! Bull and bear. Each collects the facts for its own side, admits the facts against it, and speaks only when
//! the first clearly outweigh the second.
use super::{noise, opinion, side};
use crate::Case;
use traddy_domain::*;

/// A fact and the direction it speaks for.
type Fact = (Direction, String);

fn facts(case: &Case) -> Vec<Fact> {
    use Direction::{Long, Short};
    let m = case.market;
    let mut out = Vec::new();
    for s in &m.structure {
        let fast_above = s.ema_fast.zip(s.ema_slow).filter(|(a, b)| a != b).map(|(a, b)| a > b);
        // Swings and averages of one bar length describe the same move, so together they are one fact.
        let (way, words) = match (s.trend, fast_above) {
            (Trend::Up, Some(false)) | (Trend::Down, Some(true)) => continue,
            (Trend::Up, _) => (Long, "makes higher swings"),
            (Trend::Down, _) => (Short, "makes lower swings"),
            (Trend::Unknown, Some(true)) => (Long, "holds its fast average above the slow one"),
            (Trend::Unknown, Some(false)) => (Short, "holds its fast average below the slow one"),
            _ => continue,
        };
        out.push((way, format!("The {} chart {words}{}.", s.tf.label(), s.efficiency.map_or(String::new(), |e| format!(" (efficiency {e:.2})")))));
    }
    if let Some(c) = m.change_day_pct.filter(|c| c.abs() >= 0.1) {
        out.push((if c > 0.0 { Long } else { Short }, format!("Price is {c:+.2}% on the day.")));
    }
    if let (Some(price), Some(atr)) = (m.price, noise(case)) {
        // Only the nearest reaction on each side: neighbouring levels react to the same bar.
        for below in [true, false] {
            let hit = m
                .levels
                .iter()
                .filter(|l| (l.price < price) == below && (l.price - price).abs() <= 3.0 * atr && l.status != LevelStatus::Broken)
                .filter_map(|l| l.touches.iter().filter(|t| t.at <= case.at).max_by_key(|t| t.at).map(|t| (l, t)))
                .find(|(_, t)| matches!(t.kind, TouchKind::Rejection | TouchKind::Acceptance | TouchKind::Retest) && case.at - t.at <= DAY);
            if let Some((l, t)) = hit {
                let way = if below { Long } else { Short };
                out.push((way, format!("{} at {} {} it on {} UTC.", l.label, l.price, if below { "held price above" } else { "kept price below" }, iso_minute(t.at))));
            }
        }
    }
    if let Some(leg) = m.wave.leg.as_ref().filter(|_| matches!(m.wave.state, WaveState::WaveConfirmed | WaveState::PaperProposal)) {
        out.push((leg.direction, format!("A {} wave broke {} and closed at {}.", side(leg.direction), leg.broken_swing_price, leg.indication_close)));
    }
    out
}

fn argue(case: &Case, role: ReviewerRole, own: Direction) -> Opinion {
    let (mine, against): (Vec<Fact>, Vec<Fact>) = facts(case).into_iter().partition(|f| f.0 == own);
    let (n, k) = (mine.len(), against.len());
    let evidence: Vec<String> = mine.into_iter().map(|f| f.1).collect();
    let counter: Vec<String> = against.into_iter().map(|f| f.1).collect();
    let word = if own == Direction::Long { "rising" } else { "falling" };
    let Some(direction) = case.direction else {
        return opinion(role, Vote::Abstain, 0.0, "There is no direction to argue about.", evidence, counter);
    };
    if n < 2 || n <= k {
        return opinion(role, Vote::Abstain, 0.2, format!("The facts do not make a case for {word} prices: {n} for, {k} against."), evidence, counter);
    }
    let vote = if direction == own { Vote::Support } else { Vote::Oppose };
    opinion(role, vote, n as f64 / (n + k + 1) as f64, format!("{n} facts speak for {word} prices and {k} against."), evidence, counter)
}

pub fn bull(case: &Case) -> Opinion {
    argue(case, ReviewerRole::Bull, Direction::Long)
}

pub fn bear(case: &Case) -> Opinion {
    argue(case, ReviewerRole::Bear, Direction::Short)
}
