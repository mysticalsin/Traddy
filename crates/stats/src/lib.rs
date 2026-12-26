//! Performance statistics with honest uncertainty. Every function is pure and seeded.
//!
//! A win is a trade with positive NET profit, a loss one with negative net profit; exactly zero is flat, counts
//! in `n` and in the win-rate denominator, and ends any streak. Values that are not finite are left out rather
//! than being allowed to poison an average.
mod bootstrap;
mod equity;
mod groups;
mod perf;

pub use bootstrap::{block_length, bootstrap_means, mean_ci, share_ci};
pub use equity::{daily_returns, drawdown, equity_from_trades, thin};
pub use groups::{buckets, daily, r_histogram};
pub use perf::{PerfInput, perf};

#[cfg(test)]
mod testkit;
