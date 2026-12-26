//! Trade analytics, statement imports, the coach and blind drills.
mod coach;
mod disguise;
mod drill;
mod filter;
mod report;
mod scenes;
mod statement;
#[cfg(test)]
mod testkit;

pub use coach::{coach, drill_for};
pub use drill::{DrillState, answer_drill, drill_bars, drill_bars_with_news, drill_scores, start_drill, start_drill_with_news};
pub use filter::{NONE_KEY, list, matches};
pub use report::report;
pub use statement::import_statement;
