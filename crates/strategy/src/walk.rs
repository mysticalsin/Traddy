//! Moving through the rule tree.
use crate::{seal, validate};
use traddy_domain::*;

/// Calls `f` for every rule, parents first, with its depth (the root is 1) and its parent's id.
pub fn each<'a>(root: &'a Rule, f: &mut dyn FnMut(&'a Rule, u32, Option<&'a str>)) {
    fn go<'a>(r: &'a Rule, depth: u32, parent: Option<&'a str>, f: &mut dyn FnMut(&'a Rule, u32, Option<&'a str>)) {
        f(r, depth, parent);
        for c in children(r) {
            go(c, depth + 1, Some(&r.id), f);
        }
    }
    go(root, 1, None, f);
}

pub fn children(r: &Rule) -> &[Rule] {
    match &r.when {
        Condition::All { rules } | Condition::Any { rules } => rules,
        Condition::Not { rule } => std::slice::from_ref(rule),
        _ => &[],
    }
}

/// Bar length a condition looks at, when it has one.
pub fn tf_of(c: &Condition) -> Option<Tf> {
    use Condition::*;
    match c {
        BreakOfStructure { tf, .. }
        | Retrace { tf, .. }
        | MaSide { tf, .. }
        | MaCross { tf, .. }
        | Rsi { tf, .. }
        | Channel { tf, .. }
        | AtrRank { tf, .. }
        | Efficiency { tf, .. }
        | Candle { tf, .. } => Some(*tf),
        _ => None,
    }
}

/// Every bar length the strategy needs, shortest first.
pub fn all_tfs(spec: &StrategySpec) -> Vec<Tf> {
    let mut out = vec![spec.base_tf];
    each(&spec.entry_when, &mut |r, _, _| out.extend(tf_of(&r.when)));
    if let StopRule::Atr { tf, .. } | StopRule::Swing { tf, .. } = spec.stop {
        out.push(tf);
    }
    out.sort();
    out.dedup();
    out
}

/// Whether the strategy follows confirmed swings, and whether it follows whole waves.
pub fn structure(spec: &StrategySpec) -> (bool, bool) {
    let mut swings = matches!(spec.stop, StopRule::Swing { .. });
    let mut waves = matches!(spec.stop, StopRule::WaveCorrection { .. });
    each(&spec.entry_when, &mut |r, _, _| {
        swings |= matches!(r.when, Condition::BreakOfStructure { .. } | Condition::Retrace { .. });
        waves |= matches!(r.when, Condition::Wave { .. });
    });
    (swings || waves, waves)
}

/// False for conditions that answer the same for longs and shorts, such as a session.
pub fn directional(r: &Rule) -> bool {
    use Condition::*;
    match &r.when {
        All { rules } | Any { rules } => rules.iter().any(directional),
        Not { rule } => directional(rule),
        AtrRank { .. } | Efficiency { .. } | SessionIn { .. } | NewsClear { .. } => false,
        Candle { pattern, .. } => *pattern != CandlePattern::InsideBar,
        _ => true,
    }
}

/// A group left empty disappears with its last rule. The result is also `None` when what remains could not
/// run, for example when the only rule that told long from short is gone.
pub fn without_rule(spec: &StrategySpec, rule_id: &str) -> Option<StrategySpec> {
    let mut found = false;
    let entry_when = remove(&spec.entry_when, rule_id, &mut found)?;
    if !found {
        return None;
    }
    let out = seal::seal(StrategySpec { entry_when, ..spec.clone() }, spec.updated_at);
    let runs = |s: &StrategySpec| !validate::has_errors(&validate::validate(s));
    (runs(&out) || !runs(spec)).then_some(out)
}

fn remove(r: &Rule, id: &str, found: &mut bool) -> Option<Rule> {
    if r.id == id {
        *found = true;
        return None;
    }
    let mut keep = |rules: &[Rule]| -> Option<Vec<Rule>> {
        let left: Vec<Rule> = rules.iter().filter_map(|c| remove(c, id, found)).collect();
        (!left.is_empty() || rules.is_empty()).then_some(left)
    };
    let when = match &r.when {
        Condition::All { rules } => Condition::All { rules: keep(rules)? },
        Condition::Any { rules } => Condition::Any { rules: keep(rules)? },
        Condition::Not { rule } => Condition::Not { rule: Box::new(remove(rule, id, found)?) },
        leaf => leaf.clone(),
    };
    Some(Rule { when, ..r.clone() })
}
