//! Finds everything wrong with a strategy before it can run.
use crate::describe::{num, session_name};
use crate::eval::wave_progress;
use crate::indicators::MAX_LENGTH;
use crate::walk;
use std::collections::BTreeSet;
use traddy_domain::*;

pub const MAX_DEPTH: u32 = 8;
pub const MAX_NODES: usize = 64;

pub fn has_errors(issues: &[SpecIssue]) -> bool {
    issues.iter().any(|i| i.level == IssueLevel::Error)
}

/// [`crate::validate`] plus the check that needs to know the data: no rule may ask for bars shorter than the
/// ones stored, because short bars cannot be rebuilt from long ones.
pub fn validate_for_data(spec: &StrategySpec, data_tf: Tf) -> Vec<SpecIssue> {
    let mut out = validate(spec);
    let mut check = |at: &str, tf: Tf| {
        if tf < data_tf {
            out.push(SpecIssue {
                level: IssueLevel::Error,
                at: at.into(),
                message: format!("Needs {} bars, but the data only has {} bars.", tf.label(), data_tf.label()),
            });
        }
    };
    check("base_tf", spec.base_tf);
    walk::each(&spec.entry_when, &mut |r, _, _| {
        if let Some(tf) = walk::tf_of(&r.when) {
            check(&r.id, tf);
        }
    });
    if let StopRule::Atr { tf, .. } | StopRule::Swing { tf, .. } = spec.stop {
        check("stop", tf);
    }
    out
}

struct Issues(Vec<SpecIssue>);

impl Issues {
    fn add(&mut self, level: IssueLevel, at: &str, message: impl Into<String>) {
        self.0.push(SpecIssue { level, at: at.into(), message: message.into() });
    }
    fn error(&mut self, at: &str, message: impl Into<String>) {
        self.add(IssueLevel::Error, at, message);
    }
    fn warn(&mut self, at: &str, message: impl Into<String>) {
        self.add(IssueLevel::Warning, at, message);
    }
    /// Errors when `x` is not a number inside the range. `NaN` is never inside a range.
    fn range(&mut self, at: &str, what: &str, x: f64, low: f64, high: f64) {
        if !(low..=high).contains(&x) {
            self.error(at, format!("{what} is {}. It must be from {} to {}.", num(x), num(low), num(high)));
        }
    }
    /// The same, but the lower end itself is not allowed.
    fn above(&mut self, at: &str, what: &str, x: f64, low: f64, high: f64) {
        if !(x > low && x <= high) {
            self.error(at, format!("{what} is {}. It must be above {} and at most {}.", num(x), num(low), num(high)));
        }
    }
    fn count(&mut self, at: &str, what: &str, n: u32, max: u32) {
        if n == 0 || n > max {
            self.error(at, format!("{what} is {n}. It must be from 1 to {max}."));
        }
    }
}

pub fn validate(spec: &StrategySpec) -> Vec<SpecIssue> {
    let mut out = Issues(Vec::new());
    if spec.name.trim().is_empty() {
        out.warn("name", "The strategy has no name.");
    }
    tree(spec, &mut out);
    walk::each(&spec.entry_when, &mut |r, _, _| condition(r, spec, &mut out));
    prices(spec, &mut out);
    management(spec, &mut out);
    out.above("risk_pct", "Risk per trade in percent", spec.risk_pct, 0.0, 5.0);
    if spec.risk_pct > 2.0 && spec.risk_pct <= 5.0 {
        out.warn("risk_pct", "More than 2% risk per trade makes long losing runs very deep.");
    }
    out.0
}

fn tree(spec: &StrategySpec, out: &mut Issues) {
    let (mut seen, mut repeated) = (BTreeSet::new(), BTreeSet::new());
    let (mut nodes, mut deepest) = (0usize, 0);
    walk::each(&spec.entry_when, &mut |r, depth, _| {
        nodes += 1;
        deepest = deepest.max(depth);
        if r.id.trim().is_empty() {
            out.error("entry_when", "A rule has no id.");
        } else if !seen.insert(&r.id) {
            repeated.insert(&r.id);
        }
    });
    for id in repeated {
        out.error(id, "Two rules share this id. Every rule needs its own.");
    }
    if deepest > MAX_DEPTH {
        out.error("entry_when", format!("Rules are nested {deepest} deep. The limit is {MAX_DEPTH}."));
    }
    if nodes > MAX_NODES {
        out.error("entry_when", format!("There are {nodes} rules. The limit is {MAX_NODES}."));
    }
    if spec.side == SideFilter::Both && !walk::directional(&spec.entry_when) {
        out.error("entry_when", "No rule tells a long from a short, so a strategy for both sides can never choose one.");
    }
}

fn condition(r: &Rule, spec: &StrategySpec, out: &mut Issues) {
    use Condition::*;
    let id = r.id.as_str();
    match &r.when {
        All { rules } | Any { rules } if rules.is_empty() => out.error(id, "This group is empty."),
        All { .. } => {
            if sessions(r).is_empty() && walk::children(r).iter().all(|c| !sessions(c).is_empty()) {
                out.error(id, "The session rules contradict each other, so this can never hold.");
            }
        }
        Any { .. } | Not { .. } => {}
        Wave { state } => {
            if wave_progress(*state) == 0 {
                out.error(id, "This wave state has no direction, so a trade can never reach it. Choose a later state.");
            } else if *state == WaveState::PaperProposal {
                out.error(id, "A proposal is only made after the strategy fires, so waiting for one can never succeed. Use wave confirmed.");
            }
        }
        BreakOfStructure { within_bars, .. } => out.count(id, "The number of bars", *within_bars, MAX_LENGTH),
        Retrace { min_frac, max_frac, .. } => {
            out.range(id, "The smallest retracement", *min_frac, 0.0, 1.0);
            out.range(id, "The largest retracement", *max_frac, 0.0, 1.0);
            if min_frac > max_frac {
                out.error(id, "The smallest retracement is larger than the largest.");
            }
        }
        LevelReaction { kinds, reactions, within_bars } => {
            if kinds.is_empty() {
                out.error(id, "Choose at least one kind of level.");
            }
            if reactions.is_empty() {
                out.error(id, "Choose at least one reaction.");
            }
            out.count(id, "The number of bars", *within_bars, MAX_LENGTH);
        }
        MaSide { length, .. } | Channel { length, .. } | Rsi { length, .. } => out.count(id, "The length", *length, MAX_LENGTH),
        MaCross { fast, slow, .. } => {
            out.count(id, "The fast length", *fast, MAX_LENGTH);
            out.count(id, "The slow length", *slow, MAX_LENGTH);
            if fast >= slow {
                out.error(id, "The fast length must be shorter than the slow one.");
            }
        }
        VwapSide {} => {}
        AtrRank { min_pct, max_pct, .. } => {
            out.range(id, "The lowest rank", *min_pct, 0.0, 100.0);
            out.range(id, "The highest rank", *max_pct, 0.0, 100.0);
            if min_pct > max_pct {
                out.error(id, "The lowest rank is above the highest.");
            }
        }
        Efficiency { length, min, .. } => {
            out.count(id, "The length", *length, MAX_LENGTH);
            out.range(id, "The smallest efficiency", *min, 0.0, 1.0);
            if *length == 1 {
                out.warn(id, "Over one bar every move is direct, so this rule filters nothing.");
            }
        }
        SessionIn { sessions } => {
            if sessions.is_empty() {
                out.error(id, "Choose at least one session.");
            } else if sessions.contains(&SessionName::Closed) {
                let only = sessions.iter().all(|s| *s == SessionName::Closed);
                let level = if only { IssueLevel::Error } else { IssueLevel::Warning };
                out.add(level, id, format!("Nothing trades during {}.", session_name(SessionName::Closed)));
            }
        }
        NewsClear { minutes_before, minutes_after, min_impact } => {
            if (*minutes_before).max(*minutes_after) > 1440 {
                out.error(id, "A news window can be at most 1440 minutes on each side.");
            }
            if *minutes_before == 0 && *minutes_after == 0 {
                out.warn(id, "A window of 0 minutes only avoids the exact minute of the release.");
            }
            if *min_impact == Impact::None {
                out.warn(id, "This avoids every release, even ones marked as having no impact.");
            }
        }
        Candle { .. } => {}
    }
    if let Rsi { is, value, .. } = &r.when {
        out.range(id, "The RSI value", *value, 0.0, 100.0);
        if (*is == Cmp::Below && *value <= 0.0) || (*is == Cmp::Above && *value >= 100.0) {
            out.error(id, "RSI stays between 0 and 100, so this can never hold.");
        }
    }
    if let Some(tf) = walk::tf_of(&r.when)
        && tf < spec.base_tf
    {
        out.warn(
            id,
            format!("This looks at {} bars, but the strategy only checks its rules when a {} bar closes.", tf.label(), spec.base_tf.label()),
        );
    }
    if r.cite.is_none() && walk::children(r).is_empty() {
        out.add(IssueLevel::Note, id, "No source is cited, so this counts as an engineering hypothesis.");
    }
}

/// Sessions in which a rule could possibly hold.
fn sessions(r: &Rule) -> BTreeSet<SessionName> {
    use SessionName::*;
    let every = || BTreeSet::from([Asia, London, NewYork, LondonNewYork, OffHours, Closed]);
    match &r.when {
        Condition::SessionIn { sessions } => sessions.iter().copied().collect(),
        Condition::All { rules } => rules.iter().map(sessions).fold(every(), |a, b| &a & &b),
        Condition::Any { rules } if !rules.is_empty() => rules.iter().map(sessions).fold(BTreeSet::new(), |a, b| &a | &b),
        Condition::Not { rule } => match &rule.when {
            Condition::SessionIn { sessions } => &every() - &sessions.iter().copied().collect(),
            _ => every(),
        },
        _ => every(),
    }
}

fn prices(spec: &StrategySpec, out: &mut Issues) {
    if let EntryRule::Limit { offset_atr, expires_bars } | EntryRule::Stop { offset_atr, expires_bars } = spec.entry {
        out.range("entry", "The entry distance in ATR", offset_atr, 0.0, 20.0);
        out.count("entry", "The number of bars the order is kept", expires_bars, MAX_LENGTH);
    }
    match spec.stop {
        StopRule::Atr { multiple, .. } => {
            out.above("stop", "The stop distance in ATR", multiple, 0.0, 50.0);
            if multiple > 0.0 && multiple < 0.3 {
                out.warn("stop", "A stop this close is inside the normal movement of a single bar.");
            }
        }
        StopRule::Swing { buffer_atr, .. } => out.range("stop", "The stop buffer in ATR", buffer_atr, 0.0, 20.0),
        StopRule::WaveCorrection { buffer_atr } => {
            out.range("stop", "The stop buffer in ATR", buffer_atr, 0.0, 20.0);
            let mut seen = false;
            walk::each(&spec.entry_when, &mut |r, _, _| {
                seen |= matches!(r.when, Condition::Wave { state } if wave_progress(state) >= wave_progress(WaveState::CorrectionObserved));
            });
            if !seen {
                out.warn("stop", "The stop needs a wave with a correction, but no rule waits for one. Bars without one give no signal.");
            }
        }
    }
    let (TargetRule::RMultiple { r } | TargetRule::NextLevel { min_r: r }) = spec.target;
    out.above("target", "The target in R", r, 0.0, 100.0);
    if r > 0.0 && r < 1.0 {
        out.warn("target", "The target is closer than the stop, so more than half of all trades must win.");
    }
}

fn management(spec: &StrategySpec, out: &mut Issues) {
    let m = &spec.management;
    if let Some(r) = m.breakeven_at_r {
        out.above("management.breakeven_at_r", "The breakeven trigger in R", r, 0.0, 100.0);
        if let TargetRule::RMultiple { r: target } = spec.target
            && r >= target
        {
            out.warn("management.breakeven_at_r", "The target is reached first, so breakeven never happens.");
        }
    }
    if let Some(k) = m.trail_atr {
        out.above("management.trail_atr", "The trailing distance in ATR", k, 0.0, 50.0);
    }
    if let Some(n) = m.time_stop_bars {
        out.count("management.time_stop_bars", "The time stop in bars", n, 100_000);
    }
    if let Some(n) = m.max_trades_per_day {
        out.count("management.max_trades_per_day", "The daily trade limit", n, 1_000);
    }
}
