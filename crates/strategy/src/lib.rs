//! Typed strategies, the rule interpreter, plain-text parsing and Pine export.
//!
//! A strategy is data ([`StrategySpec`]). This crate checks it, explains it, evaluates it bar by bar and turns
//! it into Pine Script. Conditions are written once, for longs; shorts are always the mirror image.
use traddy_domain::*;

mod describe;
mod diff;
mod eval;
mod indicators;
mod numbers;
mod pine;
mod runner;
mod seal;
mod templates;
mod text;
mod validate;
mod view;
mod walk;

#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests_runner;
#[cfg(test)]
mod tests_spec;

pub use runner::StrategyRunner;
pub use validate::validate_for_data;

/// Fills in the hash and update time. Call before storing or running.
pub fn seal(spec: StrategySpec, now: Ms) -> StrategySpec {
    seal::seal(spec, now)
}
pub fn validate(spec: &StrategySpec) -> Vec<SpecIssue> {
    validate::validate(spec)
}
pub fn diff(before: &StrategySpec, after: &StrategySpec) -> Vec<SpecChange> {
    diff::diff(before, after)
}
/// Working examples, every one of which validates and trades on synthetic data.
pub fn templates(now: Ms) -> Vec<StrategySpec> {
    templates::templates(now)
}
pub fn from_text(text: &str, now: Ms) -> TextStrategy {
    text::from_text(text, now)
}
pub fn to_pine(spec: &StrategySpec, instrument: &Instrument) -> PineExport {
    pine::to_pine(spec, instrument)
}
/// Plain-language name of a condition, for example "Close above the 50-bar EMA on 15 min".
pub fn describe(condition: &Condition) -> String {
    describe::describe(condition)
}
/// Every number that can be swept: path, label and current value.
pub fn numbers(spec: &StrategySpec) -> Vec<SweepAxis> {
    numbers::numbers(spec)
}
pub fn with_number(spec: &StrategySpec, path: &str, value: f64) -> Result<StrategySpec, String> {
    numbers::with_number(spec, path, value)
}
/// Whether the strategy follows confirmed swings, and whether it follows whole waves. Their definitions are rule cards.
pub fn structure(spec: &StrategySpec) -> (bool, bool) {
    walk::structure(spec)
}
/// The strategy with one rule taken out, for ablation. `None` when nothing would be left.
pub fn without_rule(spec: &StrategySpec, rule_id: &str) -> Option<StrategySpec> {
    walk::without_rule(spec, rule_id)
}
