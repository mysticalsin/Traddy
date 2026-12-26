//! Backtests, walk-forward, sweeps, stress tests and the promotion gate.
//!
//! How the pieces fit:
//! * `lane` is one simulated trader: entries from somewhere, its own paper broker, a range it may trade in;
//! * `pass` feeds bars once through one signal engine and any number of lanes, so twenty variants cost one
//!   engine pass instead of twenty;
//! * `layout` cuts the data into training, validation, folds and the sealed holdout;
//! * `job` runs an experiment in small units. It holds a copy of the data that ENDS where the holdout begins, so
//!   no mistake further up can leak a holdout number into a report;
//! * `holdout`, `gate` and `record` are what happens after a run.
use std::sync::Arc;
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::SignalConfig;

mod baseline;
mod gate;
mod holdout;
mod job;
mod lane;
mod layout;
mod montecarlo;
mod pass;
mod plan;
mod record;
mod report;
mod run;
mod significance;
mod stress;
mod sweep;
mod waves;

#[cfg(test)]
mod tests;

pub use gate::gate;
pub use holdout::open_holdout;
pub use job::Job;
pub use plan::plan;
pub use record::{manifest, reproduce};
pub use run::{quick, run};

/// Everything a run needs besides the strategy.
#[derive(Clone)]
pub struct RunContext {
    pub dataset: Arc<Dataset>,
    pub instrument: Instrument,
    pub signals: SignalConfig,
    pub news: NewsIndex,
}

/// Raw output of one pass over a range of bars.
#[derive(Debug, Clone, Default)]
pub struct RunOutput {
    pub trades: Vec<Trade>,
    pub equity: Vec<EquityPoint>,
    pub signals: u32,
    pub bars: u32,
    pub bars_in_position: u32,
    pub entry_orders: u32,
    pub filled_entries: u32,
    pub rejected: Vec<RejectedSetup>,
}
