//! Economic calendar, point-in-time revisions, impact studies and stated beliefs.
//!
//! Three ideas are kept apart on purpose: what a provider coloured green or red, whether a number was better or
//! worse for the economy, and which way a price moved. None of them is ever derived from another.
use traddy_domain::*;
use traddy_market::Dataset;

mod beliefs;
mod csv;
mod import;
mod ledger;
mod measure;
mod study;
mod surprise;
mod synthetic;
mod title;
mod value;
mod verdict;
mod when;

pub use study::SESSION_END;

/// Reads calendar CSV files (several common layouts) into events.
pub fn import(params: &NewsImportParams, now: Ms) -> ApiResult<(Vec<NewsEvent>, ImportSummary)> {
    import::import(params, now)
}
/// Adds new events to the ledger. A changed value becomes a dated revision; the first value is never overwritten.
pub fn merge(ledger: &mut Vec<NewsEvent>, incoming: Vec<NewsEvent>, now: Ms) -> ImportSummary {
    ledger::merge(ledger, incoming, now)
}
/// Fills surprise and its size from earlier releases of the same event only.
pub fn score_surprises(ledger: &mut [NewsEvent]) {
    surprise::score(ledger)
}
/// Events in time order. With `as_of`, nothing learned after that moment is visible.
pub fn query(ledger: &[NewsEvent], filter: &NewsFilter, as_of: Option<Ms>) -> NewsCalendar {
    ledger::query(ledger, filter, as_of)
}
pub fn names(ledger: &[NewsEvent]) -> Vec<EventName> {
    ledger::names(ledger)
}
/// The schedule as an index, for blackout checks. Currencies relevant to the instrument only.
pub fn index(ledger: &[NewsEvent], instrument: &Instrument) -> NewsIndex {
    ledger::index(ledger, instrument)
}
/// Labelled synthetic calendar matching a synthetic dataset.
pub fn synthetic(from: Ms, to: Ms, seed: u64) -> Vec<NewsEvent> {
    synthetic::generate(from, to, seed)
}
/// Measures what happened after an event. `wave_times` are confirmation times on this dataset.
pub fn study(
    params: &ImpactParams,
    dataset: &Dataset,
    instrument: &Instrument,
    ledger: &[NewsEvent],
    beliefs: &[NewsHypothesis],
    wave_times: &[Ms],
) -> ApiResult<ImpactStudy> {
    study::run(params, dataset, instrument, ledger, beliefs, wave_times)
}
/// Reads the trader's own notes about event direction. Lines it cannot read are returned, never guessed.
pub fn parse_beliefs(text: &str, namespace: &str) -> (Vec<NewsHypothesis>, Vec<String>) {
    beliefs::parse(text, namespace)
}
