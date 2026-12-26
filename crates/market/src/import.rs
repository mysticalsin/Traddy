//! Reads price files: MetaTrader 4 and 5 exports, TradingView exports and generic CSV.
//!
//! [`layout`] works out how the file is written from its first lines; this file turns rows into bars and decides
//! what is good enough to keep. Bad rows are reported with their line number and skipped, and a file with too
//! many of them is refused as a whole, because then the guess about its layout is probably wrong.
use traddy_domain::*;

mod fields;
mod layout;
#[cfg(test)]
mod tests;

use fields::{LocalClock, Stamp, parse_number, split};
use layout::Layout;

/// What parsing found, before any quality judgement.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub bars: Vec<Bar>,
    pub base_tf: Tf,
    pub format: BarFormat,
    pub duplicates: u32,
    pub out_of_order: u32,
    pub invalid: u32,
    pub errors: Vec<RowError>,
}

pub const MAX_ROWS: usize = 1_500_000;
const PREVIEW_LINES: usize = 400;
const MAX_ERRORS: usize = 50;

/// Broad range in which each market has traded or could plausibly trade. Used for suggestions only.
pub fn plausible_range(i: &Instrument) -> Option<(f64, f64)> {
    match (i.id.as_str(), i.underlying.as_str()) {
        ("6J", _) => Some((0.004, 0.0145)),
        ("QQQ", _) => Some((50.0, 1_500.0)),
        (_, "gold") => Some((700.0, 10_000.0)),
        (_, "silver") => Some((8.0, 200.0)),
        (_, "us30") => Some((6_000.0, 120_000.0)),
        (_, "nasdaq100") => Some((1_500.0, 80_000.0)),
        (_, "usdjpy") => Some((70.0, 250.0)),
        _ => None,
    }
}

/// Looks at the first 400 lines only. Times are shown as written in the file, before any zone is applied.
pub fn preview(content: &str, file_name: &str, instruments: &[Instrument]) -> ApiResult<ImportPreview> {
    let layout = Layout::detect(content)?;
    let mut warnings = Vec::new();
    let (mut first, mut last): (Option<Ms>, Option<Ms>) = (None, None);
    let (mut times, mut closes) = (Vec::new(), Vec::new());
    let (mut rows, mut bad) = (0u32, 0u32);
    let mut sample = Vec::new();
    let mut absolute = false;
    let mut cells = Vec::new();
    for line in layout.rows(content).take(PREVIEW_LINES) {
        rows += 1;
        split(line.1, layout.delim, &mut cells);
        if sample.len() < 8 {
            sample.push(cells.iter().map(|c| c.trim().to_string()).collect());
        }
        match read_row(&layout, &cells) {
            Ok(r) => {
                let t = match r.at {
                    Stamp::Instant(t) => {
                        absolute = true;
                        t
                    }
                    Stamp::Local(t) => t,
                };
                first = Some(first.map_or(t, |f| f.min(t)));
                last = Some(last.map_or(t, |l| l.max(t)));
                times.push(t);
                closes.push(r.ohlc[3]);
            }
            Err(e) => {
                bad += 1;
                if bad <= 3 {
                    warnings.push(format!("Line {}: {e}", line.0));
                }
            }
        }
    }
    if bad > 3 {
        warnings.push(format!("{bad} of the first {rows} rows cannot be read."));
    }
    times.sort_unstable();
    times.dedup();
    let base_tf = match common_spacing(&times) {
        Some(ms) if ms % MINUTE == 0 && Tf::from_minutes(ms / MINUTE).is_some() => Tf::from_minutes(ms / MINUTE),
        Some(ms) => {
            warnings.push(format!("Rows are {} apart, which is not a bar length Traddy uses.", spacing(ms)));
            None
        }
        None => {
            warnings.push("At least two readable rows are needed to work out the bar length.".into());
            None
        }
    };
    if !absolute && !times.is_empty() {
        warnings.push("The times carry no zone. Choose the clock the file was written on; MetaTrader servers usually run seven hours ahead of New York.".into());
    }
    closes.sort_by(f64::total_cmp);
    let guesses = closes.get(closes.len() / 2).map_or(vec![], |&p| guess(instruments, p, layout.decimals, file_name));
    if !closes.is_empty() {
        warnings.push(match guesses.len() {
            0 => "No known instrument fits these prices.".into(),
            _ => "The suggested instruments fit by price and decimals only. A CFD, a future and a fund can look alike, so choose the one this file came from.".to_string(),
        });
    }
    Ok(ImportPreview {
        format: layout.format,
        base_tf,
        delimiter: layout.delim_name().into(),
        columns: layout.names.clone(),
        rows_seen: rows,
        first,
        last,
        decimals: layout.decimals,
        instrument_guesses: guesses,
        sample,
        warnings,
    })
}

/// Everything whose grid and price range fit. The order is a convenience: names found in the file name first,
/// then the closest number of decimals.
fn guess(all: &[Instrument], price: f64, decimals: u8, file_name: &str) -> Vec<String> {
    let name = file_name.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " ");
    // Short names such as "GC" or "dow" also appear inside other words, so they only count when they stand alone.
    let named = |n: &str| if n.len() > 3 { name.contains(&n.to_lowercase()) } else { name.split(' ').any(|w| w.eq_ignore_ascii_case(n)) };
    let mut fits: Vec<(bool, u8, &str)> = all
        .iter()
        .filter(|i| decimals <= i.price_decimals.saturating_add(1))
        .filter(|i| plausible_range(i).is_none_or(|(lo, hi)| (lo..=hi).contains(&price)))
        .map(|i| {
            let named = named(&i.symbol) || i.aliases.iter().any(|a| named(a));
            (!named, i.price_decimals.abs_diff(decimals), i.id.as_str())
        })
        .collect();
    fits.sort_by_key(|f| (f.0, f.1));
    fits.into_iter().map(|f| f.2.to_string()).collect()
}

struct Row {
    at: Stamp,
    ohlc: [f64; 4],
    volume: f64,
    spread: f64,
}

/// One row as written, or what is wrong with it.
fn read_row(l: &Layout, cells: &[&str]) -> Result<Row, String> {
    let get = |i: usize| cells.get(i).copied().filter(|s| !s.is_empty());
    let date = get(l.date).ok_or("the time is missing.")?;
    let time = match l.time {
        Some(i) => Some(get(i).ok_or("the time of day is missing.")?),
        None => None,
    };
    let at = fields::parse_time(date, time, l.day_first)
        .ok_or_else(|| format!("\"{}\" is not a time Traddy can read.", short(date)))?;
    let mut ohlc = [0.0; 4];
    for (p, (&i, name)) in ohlc.iter_mut().zip(l.ohlc.iter().zip(["open", "high", "low", "close"])) {
        let raw = get(i).ok_or_else(|| format!("the {name} is missing."))?;
        *p = parse_number(raw, l.delim)
            .filter(|x| *x > 0.0)
            .ok_or_else(|| format!("the {name} \"{}\" is not a price.", short(raw)))?;
    }
    // A missing or odd volume or spread is no reason to lose a price.
    let extra = |i: Option<usize>| i.and_then(get).and_then(|s| parse_number(s, l.delim)).filter(|x| *x > 0.0).unwrap_or(0.0);
    let mut volume = extra(l.volume);
    if volume == 0.0 {
        volume = extra(l.other_volume);
    }
    let spread = match l.spread {
        // Whole numbers are points, the last decimal of the file's prices. Anything else is a price difference.
        Some(i) if get(i).is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit())) => {
            extra(l.spread) * 10f64.powi(-(l.decimals as i32))
        }
        _ => extra(l.spread),
    };
    Ok(Row { at, ohlc, volume, spread })
}

fn short(s: &str) -> String {
    s.chars().take(30).collect()
}

/// Reads the whole file onto the instrument's tick grid. `offset_min` wins over `zone`; times that carry their
/// own offset ignore both.
pub fn parse(content: &str, instrument: &Instrument, zone: Zone, offset_min: Option<i32>) -> ApiResult<Parsed> {
    if let Some(o) = offset_min
        && !(-14 * 60..=14 * 60).contains(&o)
    {
        return Err(ApiError::invalid(format!("{o} minutes is not a real offset from UTC."))
            .hint("Use minutes between -840 and 840, for example 120 for UTC+2."));
    }
    let tick = instrument.tick_size;
    if !(tick.is_finite() && tick > 0.0) {
        return Err(ApiError::invalid(format!("{} has no usable tick size.", instrument.symbol))
            .hint("Set a tick size above zero for this instrument."));
    }
    let lines = content.bytes().filter(|b| *b == b'\n').count();
    // Counting first refuses a huge file before any memory is spent on it.
    if lines > MAX_ROWS + 1 {
        return Err(ApiError::invalid(format!("The file has about {lines} rows. The limit is {MAX_ROWS}."))
            .hint("Export a shorter date range or a longer bar length, or split the file by year."));
    }
    let layout = Layout::detect(content)?;
    let mut clock = LocalClock::new(zone, offset_min);
    let mut bars: Vec<Bar> = Vec::with_capacity(lines + 1);
    let mut errors = Vec::new();
    let (mut rows, mut invalid, mut out_of_order) = (0usize, 0usize, 0u32);
    let mut newest = Ms::MIN;
    let mut cells = Vec::with_capacity(16);
    for (number, line) in layout.rows(content) {
        rows += 1;
        split(line, layout.delim, &mut cells);
        match read_row(&layout, &cells).and_then(|r| to_bar(&r, tick, &mut clock)) {
            Ok(b) => {
                if b.t < newest {
                    out_of_order += 1;
                }
                newest = newest.max(b.t);
                bars.push(b);
            }
            Err(message) => {
                invalid += 1;
                if errors.len() < MAX_ERRORS {
                    errors.push(RowError { line: number, message: sentence(&message) });
                }
            }
        }
    }
    refuse_if_mostly_bad(rows, invalid, &errors)?;

    if out_of_order > 0 {
        // Stable, so of two rows with the same time the one written first is kept.
        bars.sort_by_key(|b| b.t);
    }
    let before = bars.len();
    bars.dedup_by_key(|b| b.t);
    let duplicates = (before - bars.len()) as u32;
    let base_tf = bar_length(&bars)?;

    // A bar that opens before the previous one has closed cannot be real at this bar length. Long bars get an
    // hour's grace for days on which the clock changed.
    let step = base_tf.ms() - if base_tf.minutes() > 60 { HOUR } else { 0 };
    let before = bars.len();
    let mut free_at = Ms::MIN;
    bars.retain(|b| {
        let keep = b.t >= free_at;
        if keep {
            free_at = b.t + step;
        }
        keep
    });
    let overlapping = before - bars.len();
    if overlapping > 0 {
        invalid += overlapping;
        if errors.len() < MAX_ERRORS {
            errors.push(RowError {
                line: 0,
                message: format!("{overlapping} rows open before the previous {} bar has closed and were left out.", base_tf.label()),
            });
        }
        refuse_if_mostly_bad(rows, invalid, &errors)?;
    }
    Ok(Parsed { bars, base_tf, format: layout.format, duplicates, out_of_order, invalid: invalid as u32, errors })
}

fn to_bar(r: &Row, tick: f64, clock: &mut LocalClock) -> Result<Bar, String> {
    let t = clock.instant(r.at);
    let mut p = [0i64; 4];
    for (out, x) in p.iter_mut().zip(r.ohlc) {
        let ticks = (x / tick).round();
        // Beyond this a price is not a price, and sums over many bars could overflow.
        if !(1.0..1e12).contains(&ticks) {
            return Err(format!("the price {x} does not fit an instrument with a tick of {tick}."));
        }
        *out = ticks as i64;
    }
    let [o, h, l, c] = p;
    let b = Bar { t, o, h, l, c, v: r.volume.min(1e15).round() as i64, s: (r.spread / tick).round().min(1e6) as i32 };
    if b.is_valid() { Ok(b) } else { Err("the high or low does not contain the open and close.".into()) }
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn refuse_if_mostly_bad(rows: usize, invalid: usize, errors: &[RowError]) -> ApiResult<()> {
    if rows == 0 {
        return Err(ApiError::invalid("The file has no price rows.").hint("Export the chart history again and check that the file is not empty."));
    }
    if invalid * 20 > rows {
        let first = errors.first().map_or(String::new(), |e| match e.line {
            0 => format!(" {}", e.message),
            n => format!(" The first is on line {n}: {}", e.message),
        });
        return Err(ApiError::invalid(format!("{invalid} of {rows} rows cannot be used, which is more than 5 percent.{first}"))
            .hint("Check that the file holds time, open, high, low and close, and that the right instrument is chosen."));
    }
    Ok(())
}

fn spacing(ms: Ms) -> String {
    if ms % MINUTE == 0 { format!("{} minutes", ms / MINUTE) } else { format!("{} seconds", ms as f64 / 1000.0) }
}

/// Most common distance between neighbouring times; the shorter one when two are equally common.
fn common_spacing(times: &[Ms]) -> Option<Ms> {
    let mut steps: Vec<Ms> = times.windows(2).map(|w| w[1] - w[0]).collect();
    steps.sort_unstable();
    let mut best: Option<(usize, Ms)> = None;
    for run in steps.chunk_by(|a, b| a == b) {
        if best.is_none_or(|(n, _)| run.len() > n) {
            best = Some((run.len(), run[0]));
        }
    }
    best.map(|b| b.1)
}

fn bar_length(bars: &[Bar]) -> ApiResult<Tf> {
    let times: Vec<Ms> = bars.iter().map(|b| b.t).collect();
    let Some(ms) = common_spacing(&times) else {
        return Err(ApiError::invalid("The file has only one bar, so its bar length is unknown.").hint("Import at least two bars."));
    };
    (ms % MINUTE == 0).then(|| Tf::from_minutes(ms / MINUTE)).flatten().ok_or_else(|| {
        ApiError::invalid(format!("Most rows are {} apart, which is not a bar length Traddy uses.", spacing(ms)))
            .hint("Export 1, 5, 15 or 30 minute, 1 or 4 hour, or daily bars.")
    })
}
