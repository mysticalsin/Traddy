//! Causal indicators, swings, levels, the wave state machine and the evidence matrix.
//!
//! One engine per market. Feed it closed base bars in order; every answer uses only those bars.
//!
//! The belief the engine is built on: a market moves in waves, and without a genuine confirmed wave the answer
//! is Wait. Its definitions live in rule cards the trader has to approve; until then waves are tracked and
//! never proposed.
use traddy_domain::*;

mod activity;
mod config;
mod engine;
mod evidence;
pub mod indicators;
mod levels;
mod plan;
mod series;
mod state;
mod swings;
#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
mod text;
mod wave;

pub use config::*;
pub use engine::SignalEngine;
pub use plan::WavePlan;

/// Facts from outside the price series that a market picture needs.
#[derive(Debug, Clone)]
pub struct StateContext {
    pub dataset_id: String,
    pub provenance: Provenance,
    pub now: Ms,
    /// Live sessions measure data age against `now`; replay measures it against the clock.
    pub live: bool,
    pub max_quote_age_ms: Option<i64>,
    pub news: NewsContext,
    pub correlations: Vec<Correlation>,
    /// Reasons from outside (kill switch, missing limits) that force Blocked.
    pub blockers: Vec<String>,
}
