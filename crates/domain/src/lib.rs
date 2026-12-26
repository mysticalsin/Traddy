//! Types shared by every part of Traddy. The TypeScript interface is generated from this crate
//! (`cargo test -p traddy-domain` writes `ui/src/api/types`), so the two sides cannot drift.
//!
//! Units, used without exception:
//! * time is epoch milliseconds in UTC (`Ms`), and a bar is named by its OPEN time;
//! * prices in these types are real prices (`f64`, always on the instrument's tick grid); engines convert
//!   to integer ticks with [`Instrument::to_ticks`] before doing arithmetic;
//! * money is integer micros of the account currency (1 USD = 1_000_000), in fields ending `_micros`;
//! * fields ending `_pct` hold percent (5.0 means 5%), fields ending `_frac` hold fractions (0.05).

/// Derives everything a wire type needs. Test builds also export it to TypeScript; other builds skip that work.
#[macro_export]
macro_rules! dto {
    ($($item:item)*) => {
        $(
            #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
            #[cfg_attr(any(test, feature = "typescript"), derive(ts_rs::TS), ts(export, optional_fields = nullable))]
            $item
        )*
    };
}

/// Same, for enums (no optional fields).
#[macro_export]
macro_rules! dto_enum {
    ($($item:item)*) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
            #[cfg_attr(any(test, feature = "typescript"), derive(ts_rs::TS), ts(export))]
            $item
        )*
    };
}

pub mod math;
mod accounts;
mod bar;
mod error;
mod hash;
mod instrument;
mod journal;
mod knowledge;
mod memory;
mod news;
mod news_index;
mod orders;
mod research;
mod rng;
mod session;
mod state;
mod strategy;
mod swarm;
mod system;
mod time;

pub use accounts::*;
pub use bar::*;
pub use error::*;
pub use hash::*;
pub use instrument::*;
pub use journal::*;
pub use knowledge::*;
pub use memory::*;
pub use news::*;
pub use news_index::*;
pub use orders::*;
pub use research::*;
pub use rng::*;
pub use session::*;
pub use state::*;
pub use strategy::*;
pub use swarm::*;
pub use system::*;
pub use time::*;
