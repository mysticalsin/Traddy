//! The behaviour hash: two strategies with the same hash trade identically.
use serde::Serialize;
use traddy_domain::*;

/// Everything that changes a trade, and nothing else. Rule ids, citations and notes are labels, so they are
/// blanked: renaming a rule must not look like a new strategy to the experiment registry.
#[derive(Serialize)]
struct Behaviour<'a> {
    side: SideFilter,
    base_tf: Tf,
    entry_when: Rule,
    entry: &'a EntryRule,
    stop: &'a StopRule,
    target: &'a TargetRule,
    management: &'a Management,
    risk_pct: f64,
}

pub fn behaviour_hash(spec: &StrategySpec) -> String {
    hash_json(&Behaviour {
        side: spec.side,
        base_tf: spec.base_tf,
        entry_when: bare(&spec.entry_when),
        entry: &spec.entry,
        stop: &spec.stop,
        target: &spec.target,
        management: &spec.management,
        risk_pct: spec.risk_pct,
    })
}

pub fn seal(mut spec: StrategySpec, now: Ms) -> StrategySpec {
    spec.hash = behaviour_hash(&spec);
    spec.updated_at = now;
    spec
}

fn bare(rule: &Rule) -> Rule {
    let when = match &rule.when {
        Condition::All { rules } => Condition::All { rules: rules.iter().map(bare).collect() },
        Condition::Any { rules } => Condition::Any { rules: rules.iter().map(bare).collect() },
        Condition::Not { rule } => Condition::Not { rule: Box::new(bare(rule)) },
        leaf => leaf.clone(),
    };
    Rule { id: String::new(), when, cite: None, note: None }
}
