//! Repeated habits in the trader's own records, each with what was seen kept apart from what it may mean.
//!
//! The coach only reads what is on record. A trade that lacks the fact a pattern needs is left out of that
//! pattern's count instead of being held against the trader.
use std::collections::BTreeMap;
use traddy_domain::*;
use traddy_stats::mean_ci;

/// A habit needs this many trades before it is called one. A missing stop is a problem from the first trade.
const MIN_AFFECTED: usize = 5;
/// Below this many trades in total nothing is more than a first impression.
const TOO_EARLY: usize = 20;
const REVENGE_WINDOW: Ms = 15 * MINUTE;
const NEWS_WINDOW_MIN: i32 = 15;
/// Risk above this multiple of the trader's own median counts as well above it.
const OVERSIZE: f64 = 1.5;
/// A loss beyond this many R was not limited by the original stop. Slippage explains small overshoots.
const STOP_OVERSHOOT_R: f64 = -1.25;
/// A move smaller than this was never worth protecting.
const MIN_MOVE_R: f64 = 0.5;
const SEED: u64 = 11;

/// How a pattern is judged.
#[derive(Clone, Copy, PartialEq)]
enum Basis {
    /// Breaks a rule of the method, so it is reported whatever it cost.
    Rule,
    /// Only a problem when these trades did worse than the rest.
    OnlyIfWorse,
}

struct Pattern<'a> {
    kind: &'static str,
    title: &'static str,
    basis: Basis,
    /// Trades that carry the fact this pattern looks at.
    eligible: Vec<&'a Trade>,
    affected: Vec<&'a Trade>,
    /// What was counted, continuing "In 7 of 40 trades, ...".
    seen: String,
    inference: &'static str,
    /// Cost from a direct measure. Otherwise the shortfall against the other trades is used.
    cost: Option<(i64, &'static str)>,
}

/// Which practice trains the habit behind a finding. Sizing and exits cannot be trained by blind entry drills.
pub fn drill_for(finding: &str) -> Option<&'static str> {
    match finding {
        "premature_entry" | "no_confirmation" => Some("confirmation"),
        "revenge" | "overtrading" | "off_session" => Some("patience"),
        "news_window" => Some("news_windows"),
        "unplanned" => Some("mixed"),
        _ => None,
    }
}

pub fn coach(trades: &[Trade], now: Ms) -> CoachReport {
    // A strategy test has no habits.
    let mut own: Vec<&Trade> = trades.iter().filter(|t| t.source != TradeSource::Backtest).collect();
    own.sort_by(|a, b| (a.entry_at, a.exit_at, &a.id).cmp(&(b.entry_at, b.exit_at, &b.id)));
    let early = own.len() < TOO_EARLY;
    let mut findings: Vec<CoachFinding> = patterns(&own).into_iter().filter_map(|p| finding(p, early)).collect();
    findings.sort_by(|a, b| {
        (b.severity, b.cost_micros.unwrap_or(0), b.affected, &a.kind).cmp(&(a.severity, a.cost_micros.unwrap_or(0), a.affected, &b.kind))
    });
    CoachReport {
        generated_at: now,
        trades: own.len() as u32,
        findings,
        strengths: if early { Vec::new() } else { strengths(&own) },
        caveats: caveats(trades, &own),
    }
}

fn finding(p: Pattern, early: bool) -> Option<CoachFinding> {
    let (n, of) = (p.affected.len(), p.eligible.len());
    let needed = if p.kind == "no_stop" { 1 } else { MIN_AFFECTED };
    if n < needed {
        return None;
    }
    let ids: std::collections::HashSet<&str> = p.affected.iter().map(|t| t.id.as_str()).collect();
    let rest: Vec<&Trade> = p.eligible.iter().filter(|t| !ids.contains(t.id.as_str())).copied().collect();
    let (r_with, r_without) = (average_r(&p.affected), average_r(&rest));
    let worse = match (&r_with, &r_without) {
        (Some(a), Some(b)) => Some(a.value < b.value),
        _ => mean_net(&p.affected).zip(mean_net(&rest)).map(|(a, b)| a < b),
    };
    if p.basis == Basis::OnlyIfWorse && worse != Some(true) {
        return None;
    }
    let (cost_micros, cost_words) = match p.cost {
        Some((c, words)) => (Some(c), words),
        None => match (mean_net(&p.affected), mean_net(&rest)) {
            (Some(a), Some(b)) if b > a => (Some(((b - a) * n as f64).round() as i64), "the shortfall in profit against the same number of your other trades"),
            _ => (None, ""),
        },
    };
    let cost_micros = cost_micros.filter(|c| *c > 0);
    let certain = matches!((&r_with, &r_without), (Some(a), Some(b)) if a.n >= 2 && b.n >= 2 && a.high < b.low);
    let mut severity = match (cost_micros.is_some(), certain) {
        (true, true) => Severity::Bad,
        (true, false) => Severity::Warn,
        _ => Severity::Info,
    };
    if early {
        severity = Severity::Info;
    }
    if p.kind == "no_stop" {
        severity = severity.max(Severity::Warn);
    }
    let mut observed = format!("{n} of {of} trades: {}.", p.seen);
    match (&r_with, &r_without) {
        (Some(a), Some(b)) => observed.push_str(&format!(
            " They averaged {} (95 percent interval {:.2} to {:.2}); the others averaged {} ({:.2} to {:.2}).",
            r_words(a.value), a.low, a.high, r_words(b.value), b.low, b.high
        )),
        (Some(a), None) => observed.push_str(&format!(" They averaged {} (95 percent interval {:.2} to {:.2}).", r_words(a.value), a.low, a.high)),
        _ => {}
    }
    if let Some(c) = cost_micros {
        observed.push_str(&format!(" Cost: {:.2}, which is {cost_words}.", c as f64 / 1e6));
    }
    let mut inference = p.inference.to_string();
    if !certain && cost_micros.is_some() && p.kind != "no_stop" {
        inference.push_str(" The difference could still be luck.");
    } else if cost_micros.is_none() && p.kind != "no_stop" {
        inference.push_str(" So far it has not cost anything measurable.");
    }
    Some(CoachFinding {
        id: format!("finding-{}", p.kind),
        kind: p.kind.into(),
        title: p.title.into(),
        observed,
        inference,
        severity,
        trade_ids: p.affected.iter().map(|t| t.id.clone()).collect(),
        affected: n as u32,
        of: of as u32,
        r_with,
        r_without,
        cost_micros,
        drill: drill_for(p.kind).map(String::from),
    })
}

fn r_words(r: f64) -> String {
    format!("{r:+.2} R")
}

fn rs(trades: &[&Trade]) -> Vec<f64> {
    trades.iter().filter_map(|t| t.r).filter(|r| r.is_finite()).collect()
}

fn average_r(trades: &[&Trade]) -> Option<Estimate> {
    let v = rs(trades);
    // Blocks of about the cube root of the sample keep losing streaks together.
    mean_ci(&v, math::cbrt(v.len() as f64).round().max(1.0) as usize, SEED)
}

fn mean_net(trades: &[&Trade]) -> Option<f64> {
    (!trades.is_empty()).then(|| trades.iter().map(|t| t.net_micros as f64).sum::<f64>() / trades.len() as f64)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(v[n / 2]),
        _ => Some((v[n / 2 - 1] + v[n / 2]) / 2.0),
    }
}

/// One stretch of trading. Replays run over old dates, so two of them must not be read as one timeline.
fn timeline(t: &Trade) -> (TradeSource, String) {
    (t.source, t.session_id.clone().or_else(|| t.account_id.clone()).unwrap_or_default())
}

fn planned(t: &Trade) -> bool {
    t.proposal_id.is_some()
        || t.plan.as_ref().is_some_and(|p| p.entry.is_some() || p.stop.is_some() || p.target.is_some() || !p.reason.trim().is_empty())
}

/// True when the stop ended farther from the entry than planned, or the loss went well past it.
fn stop_moved_away(t: &Trade) -> bool {
    let farther = t.plan.as_ref().and_then(|p| p.stop).zip(t.stop_loss).is_some_and(|(planned, last)| {
        let sign = t.direction.sign() as f64;
        let (was, is) = ((t.entry_price - planned) * sign, (t.entry_price - last) * sign);
        was > 0.0 && is > was * 1.05
    });
    farther || t.r.is_some_and(|r| r <= STOP_OVERSHOOT_R)
}

fn patterns<'a>(own: &[&'a Trade]) -> Vec<Pattern<'a>> {
    let pick = |f: &dyn Fn(&Trade) -> bool| own.iter().copied().filter(|t| f(t)).collect::<Vec<&'a Trade>>();
    let of = |set: &[&'a Trade], f: &dyn Fn(&Trade) -> bool| set.iter().copied().filter(|t| f(t)).collect::<Vec<&'a Trade>>();
    // A statement cannot carry a plan or a wave state, so their absence there says nothing about the trader.
    let simulated = pick(&|t| t.source != TradeSource::Reported);
    let mut out = Vec::new();

    let with_state = pick(&|t| t.wave_state.is_some());
    out.push(Pattern {
        kind: "premature_entry",
        title: "Entries before the wave was confirmed",
        basis: Basis::Rule,
        affected: of(&with_state, &|t| !matches!(t.wave_state, Some(WaveState::WaveConfirmed | WaveState::PaperProposal))),
        eligible: with_state,
        seen: "the wave state at entry had not reached confirmed".into(),
        inference: "You may be entering on the expectation of a continuation instead of waiting for the close that confirms it.",
        cost: None,
    });
    out.push(Pattern {
        kind: "no_confirmation",
        title: "No wave state on record",
        basis: Basis::Rule,
        affected: of(&simulated, &|t| t.wave_state.is_none()),
        eligible: simulated.clone(),
        seen: "no wave state was recorded at entry".into(),
        inference: "These entries may have been taken without looking for a wave. It is also possible that the record is incomplete.",
        cost: None,
    });

    // Against the trader's own usual risk, per account, because accounts differ in size.
    let mut risks: BTreeMap<(TradeSource, Option<&str>), Vec<&'a Trade>> = BTreeMap::new();
    for t in own.iter().copied().filter(|t| t.risk_micros.is_some_and(|r| r > 0)) {
        risks.entry((t.source, t.account_id.as_deref())).or_default().push(t);
    }
    let (mut sized, mut oversized) = (Vec::new(), Vec::new());
    for group in risks.into_values().filter(|g| g.len() >= MIN_AFFECTED) {
        let risk = |t: &Trade| t.risk_micros.unwrap_or(0) as f64;
        let usual = median(group.iter().map(|t| risk(t)).collect()).unwrap_or(f64::MAX);
        oversized.extend(group.iter().copied().filter(|t| risk(t) > usual * OVERSIZE));
        sized.extend(group);
    }
    out.push(Pattern {
        kind: "oversized",
        title: "Risk well above your usual size",
        basis: Basis::Rule,
        eligible: sized,
        affected: oversized,
        seen: format!("the planned risk was more than {OVERSIZE} times your median risk on that account"),
        inference: "Size may be following confidence instead of a fixed rule. A few large trades then decide the whole result.",
        cost: None,
    });

    let (mut after_loss, mut busy, mut on_days) = (Vec::new(), Vec::new(), Vec::new());
    let mut lines: BTreeMap<(TradeSource, String), Vec<&'a Trade>> = BTreeMap::new();
    for t in own {
        lines.entry(timeline(t)).or_default().push(t);
    }
    let mut days: BTreeMap<((TradeSource, String), Date), Vec<&'a Trade>> = BTreeMap::new();
    for (key, line) in &lines {
        let mut losses: Vec<&Trade> = line.iter().copied().filter(|t| t.net_micros < 0).collect();
        losses.sort_by_key(|t| t.exit_at);
        for t in line {
            let known = losses.partition_point(|l| l.exit_at <= t.entry_at);
            let recent = losses[..known].iter().rev().take_while(|l| t.entry_at - l.exit_at <= REVENGE_WINDOW);
            // A trade that opened and closed in the same instant is not its own trigger.
            if recent.into_iter().any(|l| l.id != t.id) {
                after_loss.push(*t);
            }
            days.entry((key.clone(), trading_date(t.entry_at))).or_default().push(t);
        }
    }
    out.push(Pattern {
        kind: "revenge",
        title: "New trades right after a loss",
        basis: Basis::Rule,
        eligible: own.to_vec(),
        affected: after_loss,
        seen: "the entry came within 15 minutes after a losing trade closed".into(),
        inference: "Some of these may be attempts to win the loss back rather than new setups.",
        cost: None,
    });
    let usual = median(days.values().map(|d| d.len() as f64).collect()).unwrap_or(0.0);
    for d in days.into_values() {
        // Half as many again, and at least two more, so 3 instead of 2 is not a busy day.
        if d.len() as f64 >= (usual * 1.5).max(usual + 2.0) {
            busy.extend(d.iter().copied());
        }
        on_days.extend(d);
    }
    out.push(Pattern {
        kind: "overtrading",
        title: "Busy days do worse",
        basis: Basis::OnlyIfWorse,
        eligible: on_days,
        affected: busy,
        seen: format!("they were taken on days with clearly more trades than your usual {usual:.0}"),
        inference: "On busy days the later trades may be weaker setups. A daily limit would show whether that is so.",
        cost: None,
    });

    let with_stop = pick(&|t| t.stop_loss.is_some() && (t.r.is_some() || t.plan.as_ref().is_some_and(|p| p.stop.is_some())));
    out.push(Pattern {
        kind: "moved_stop",
        title: "Losses beyond the original stop",
        basis: Basis::Rule,
        affected: of(&with_stop, &stop_moved_away),
        eligible: with_stop,
        seen: "the stop ended farther away than planned, or the loss was more than 1.25 times the planned risk".into(),
        inference: "The stop may have been moved to give a losing trade more room. A price gap can look the same.",
        cost: None,
    });

    let by_hand = pick(&|t| t.exit_reason == ExitReason::Manual && t.r.is_some() && t.mfe_r.is_some_and(|m| m >= MIN_MOVE_R));
    let cut = of(&by_hand, &|t| t.r.zip(t.mfe_r).is_some_and(|(r, m)| r < m / 2.0));
    let given_up: f64 = cut
        .iter()
        .filter_map(|t| Some((t.mfe_r? / 2.0 - t.r?) * t.risk_micros? as f64))
        .filter(|x| x.is_finite())
        .sum();
    out.push(Pattern {
        kind: "cut_winner",
        title: "Good moves closed early by hand",
        basis: Basis::Rule,
        eligible: by_hand,
        affected: cut,
        seen: "closed by hand while less than half of the best open profit was kept (closes by hand after a move of at least 0.5 R)".into(),
        inference: "Fear of giving profit back may be ending trades before the plan does. Part of this is hindsight, because nobody knows the best point while the trade is open.",
        cost: Some((given_up.round() as i64, "what keeping half of each move would have added")),
    });

    let with_news = pick(&|t| t.news_minutes.is_some());
    out.push(Pattern {
        kind: "news_window",
        title: "Entries around high-impact news",
        basis: Basis::Rule,
        affected: of(&with_news, &|t| t.news_minutes.is_some_and(|m| m.unsigned_abs() <= NEWS_WINDOW_MIN as u32)),
        eligible: with_news,
        seen: "the entry was within 15 minutes of high-impact news".into(),
        inference: "Spreads widen and prices jump around releases, so a normal stop protects less there.",
        cost: None,
    });
    out.push(Pattern {
        kind: "off_session",
        title: "Trades outside the main sessions do worse",
        basis: Basis::OnlyIfWorse,
        eligible: own.to_vec(),
        affected: pick(&|t| matches!(t.market_session, SessionName::OffHours | SessionName::Closed)),
        seen: "the entry was outside the Asia, London and New York sessions".into(),
        inference: "Thin hours may give your setups less follow-through.",
        cost: None,
    });
    out.push(Pattern {
        kind: "no_stop",
        title: "Trades without a stop",
        basis: Basis::Rule,
        eligible: own.to_vec(),
        affected: pick(&|t| t.stop_loss.is_none()),
        seen: "no stop is on record".into(),
        inference: "Without a stop the possible loss has no limit and the result cannot be measured in R. If these come from a statement, it may simply not list stops.",
        cost: None,
    });
    out.push(Pattern {
        kind: "unplanned",
        title: "Trades without a plan",
        basis: Basis::Rule,
        affected: of(&simulated, &|t| !planned(t)),
        eligible: simulated,
        seen: "no plan was written down before the entry".into(),
        inference: "Without a plan there is nothing to compare the trade with afterwards, and impulse entries go unnoticed.",
        cost: None,
    });
    out
}

/// Only what the figures carry on their own.
fn strengths(own: &[&Trade]) -> Vec<String> {
    let mut s = Vec::new();
    let n = own.len();
    if own.iter().all(|t| t.stop_loss.is_some()) {
        s.push(format!("All {n} trades had a stop."));
    }
    let with_state: Vec<_> = own.iter().filter_map(|t| t.wave_state).collect();
    let waited = with_state.iter().filter(|w| matches!(w, WaveState::WaveConfirmed | WaveState::PaperProposal)).count();
    if with_state.len() >= TOO_EARLY && waited * 10 >= with_state.len() * 9 {
        s.push(format!("You waited for confirmation in {waited} of {} trades with a wave state.", with_state.len()));
    }
    let losses: Vec<f64> = rs(own).into_iter().filter(|r| *r < 0.0).collect();
    if losses.len() >= 10 && losses.iter().all(|r| *r > STOP_OVERSHOOT_R) {
        s.push(format!("None of the {} losses with a stop went past 1.25 times the planned risk.", losses.len()));
    }
    if let Some(e) = average_r(own).filter(|e| e.n as usize >= TOO_EARLY && e.low > 0.0) {
        s.push(format!(
            "The average result was {} over {} trades, with a 95 percent interval from {:.2} to {:.2}. That describes the past and promises nothing.",
            r_words(e.value), e.n, e.low, e.high
        ));
    }
    s
}

fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn caveats(all: &[Trade], own: &[&Trade]) -> Vec<String> {
    let mut c = Vec::new();
    if own.len() < TOO_EARLY {
        c.push(format!(
            "It is too early to judge: there {} and at least {TOO_EARLY} are needed before a pattern means much.",
            if own.len() == 1 { "is 1 trade".into() } else { format!("are {} trades", own.len()) }
        ));
    }
    let backtest = all.len() - own.len();
    if backtest > 0 {
        c.push(format!("{} left out, because no person made those decisions.", counted(backtest, "strategy test trade was", "strategy test trades were")));
    }
    let reported = own.iter().filter(|t| t.source == TradeSource::Reported).count();
    if reported > 0 {
        c.push(format!("{} from a broker statement, which has no wave state, plan or news. Checks that need those skip them.", counted(reported, "trade comes", "trades come")));
    }
    if reported > 0 && reported < own.len() {
        c.push("Reported and simulated trades are looked at together. Simulated fills are not real ones.".into());
    }
    let synthetic = own.iter().filter(|t| t.provenance == Provenance::Synthetic).count();
    if synthetic > 0 {
        c.push(format!("{} made on synthetic data. That shows habits, not how a real market would have paid.", counted(synthetic, "trade was", "trades were")));
    }
    if !own.is_empty() {
        c.push("Several checks run on the same trades, so one of them can stand out by chance. None of this predicts future results.".into());
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn kinds(trades: &[Trade]) -> Vec<String> {
        coach(trades, 1).findings.into_iter().map(|f| f.kind).collect()
    }

    fn one(trades: &[Trade], kind: &str) -> CoachFinding {
        let r = coach(trades, 1);
        r.findings.iter().find(|f| f.kind == kind).cloned().unwrap_or_else(|| panic!("no {kind} in {:?}", r.findings))
    }

    /// Changes the losing trades numbered below `2 * n`.
    fn spoil(n: usize, f: impl Fn(&mut Trade)) -> Vec<Trade> {
        let mut ts = clean(60);
        ts.iter_mut().filter(|t| t.net_micros < 0).take(n).for_each(f);
        ts
    }

    #[test]
    fn a_clean_trader_gets_no_findings_and_earned_strengths() {
        let r = coach(&clean(60), 7);
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        assert_eq!((r.generated_at, r.trades), (7, 60));
        assert!(r.strengths.iter().any(|s| s.contains("All 60 trades had a stop")));
        assert!(r.strengths.iter().any(|s| s.contains("confirmation in 60 of 60")));
        assert!(!r.caveats.iter().any(|c| c.contains("too early")));
    }

    #[test]
    fn each_habit_is_found_and_only_that_one() {
        for (kind, ts) in [
            ("premature_entry", spoil(6, |t| t.wave_state = Some(WaveState::CorrectionObserved))),
            ("no_confirmation", spoil(6, |t| t.wave_state = None)),
            ("oversized", spoil(6, |t| t.risk_micros = Some(200_000_000))),
            ("moved_stop", spoil(6, |t| t.stop_loss = Some(1998.0))),
            ("news_window", spoil(6, |t| t.news_minutes = Some(-15))),
            ("off_session", spoil(6, |t| t.market_session = SessionName::OffHours)),
            ("no_stop", spoil(6, |t| t.stop_loss = None)),
            ("unplanned", spoil(6, |t| t.plan = None)),
        ] {
            assert_eq!(kinds(&ts), [kind]);
            let f = one(&ts, kind);
            assert_eq!((f.affected, f.trade_ids.len()), (6, 6), "{kind}");
            assert!(f.cost_micros.unwrap() > 0 && f.severity >= Severity::Warn, "{kind}");
            assert!(f.r_with.unwrap().value < f.r_without.unwrap().value);
            assert!(!f.observed.contains("may") && f.observed.starts_with("6 of "), "{}", f.observed);
        }
    }

    #[test]
    fn five_trades_make_a_habit_and_one_missing_stop_is_enough() {
        assert!(kinds(&spoil(4, |t| t.wave_state = None)).is_empty());
        assert_eq!(kinds(&spoil(5, |t| t.wave_state = None)), ["no_confirmation"]);
        assert_eq!(kinds(&spoil(1, |t| t.stop_loss = None)), ["no_stop"]);
    }

    #[test]
    fn revenge_needs_a_loss_just_before_on_the_same_timeline() {
        let after = |minutes: i64, first_r: f64, session: Option<&str>| {
            let mut ts = clean(40);
            for i in 0..6 {
                let mut a = trade(100 + i, utc(2026, 9, 7, 13, 0) + i as i64 * 7 * DAY, first_r);
                a.account_id = Some("b".into());
                let mut b = trade(200 + i, a.exit_at + minutes * MINUTE, -1.0);
                b.account_id = a.account_id.clone();
                b.session_id = session.map(String::from);
                ts.extend([a, b]);
            }
            kinds(&ts).contains(&"revenge".to_string())
        };
        assert!(after(15, -1.0, None));
        assert!(after(0, -1.0, None));
        assert!(!after(16, -1.0, None));
        assert!(!after(5, 1.0, None), "a win is no reason for revenge");
        assert!(!after(5, -1.0, Some("other replay")), "two replays are not one timeline");
    }

    #[test]
    fn cutting_winners_costs_what_half_the_move_was_worth() {
        let mut ts = clean(60);
        for t in ts.iter_mut().filter(|t| t.net_micros > 0).take(6) {
            t.exit_reason = ExitReason::Manual;
            t.mfe_r = Some(3.0);
            t.r = Some(0.5);
        }
        let f = one(&ts, "cut_winner");
        assert_eq!(f.cost_micros, Some(600_000_000));
        ts.iter_mut().filter(|t| t.r == Some(0.5)).for_each(|t| t.r = Some(1.5));
        assert!(kinds(&ts).is_empty(), "keeping half is fine");
    }

    #[test]
    fn busy_days_count_only_when_they_do_worse() {
        let busy = |r: f64| {
            let mut ts = clean(60);
            let day = utc(2026, 9, 7, 12, 0);
            ts.extend((0..6).map(|i| trade(300 + i, day + i as i64 * 80 * MINUTE, r)));
            kinds(&ts)
        };
        assert_eq!(busy(-1.0), ["overtrading"]);
        assert!(busy(2.0).is_empty());
    }

    #[test]
    fn small_samples_and_missing_facts_are_named_not_blamed() {
        let r = coach(&spoil(6, |t| t.wave_state = None)[..12], 1);
        assert!(r.caveats[0].contains("too early"));
        assert!(r.strengths.is_empty());
        assert!(r.findings.iter().all(|f| f.severity == Severity::Info));
        // A statement holds no plan, wave state or news, and a strategy test is not a person.
        let bare = |t: &mut Trade| {
            t.plan = None;
            t.wave_state = None;
            t.news_minutes = None;
        };
        let mut reported = clean(60);
        reported.iter_mut().for_each(|t| {
            bare(t);
            t.source = TradeSource::Reported;
        });
        assert!(kinds(&reported).is_empty());
        reported.iter_mut().for_each(|t| {
            t.source = TradeSource::Backtest;
            t.stop_loss = None;
        });
        let r = coach(&reported, 1);
        assert_eq!((r.trades, r.findings.len()), (0, 0));
        assert_eq!(coach(&[], 1).findings.len(), 0);
    }

    #[test]
    fn no_text_promises_profit_and_nonsense_does_not_panic() {
        let mut ts = spoil(20, |t| {
            t.wave_state = None;
            t.stop_loss = None;
            t.r = Some(f64::NAN);
            t.risk_micros = Some(i64::MAX);
            t.net_micros = i64::MIN / 2;
            t.mfe_r = Some(f64::INFINITY);
        });
        ts[0].exit_at = ts[0].entry_at;
        ts[1].id = ts[0].id.clone();
        let json = serde_json::to_string(&coach(&ts, 1)).unwrap().to_lowercase();
        for word in ["guarantee", "will make", "will profit", "you will"] {
            assert!(!json.contains(word));
        }
    }
}
