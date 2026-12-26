//! Broker statements to journal trades. Everything here is `Reported`: the prices and the profit are what the
//! file says, checked against the instrument but never replaced by a computed figure. Account numbers, names,
//! tickets and comments in the file are not kept.
mod cells;
mod deals;
mod symbols;
mod table;
mod trades;

use cells::{Clock, DateOrder, date_order, proves_decimal_comma};
use std::collections::{HashMap, HashSet};
use table::{Col, Layout, Row, Section};
use trades::{Draft, Mismatch};
use traddy_domain::*;

/// Rows listed one by one. Beyond this the file itself is the problem.
const MAX_ERRORS: usize = 100;

/// What every layout needs to turn a row into a trade.
struct Reader<'a> {
    instruments: &'a [Instrument],
    clock: Clock,
    decimal_comma: bool,
    /// Some exports print costs as positive figures.
    cost_sign: f64,
}

/// Finished rows and everything worth telling about the others.
#[derive(Default)]
struct Collected {
    drafts: Vec<Draft>,
    errors: Vec<RowError>,
    skipped: u32,
    notes: Vec<String>,
}

impl Collected {
    fn error(&mut self, line: u32, message: impl Into<String>) {
        self.errors.push(RowError { line, message: message.into() });
    }
}

/// Reads a broker statement (MetaTrader 5 deals or positions, MetaTrader 4, TradingView list of trades, generic CSV).
///
/// Rows that cannot be read become row errors and the rest is imported. `now` rejects closes in the future, which
/// usually means the wrong time zone was chosen.
pub fn import_statement(params: &StatementImportParams, instruments: &[Instrument], existing: &[Trade], now: Ms) -> ApiResult<(Vec<Trade>, ImportSummary)> {
    let content = params.content.as_str();
    if content.trim().is_empty() {
        return Err(ApiError::invalid("The file is empty.").hint("Export the account history again and choose that file."));
    }
    if params.offset_min.is_some_and(|o| !(-14 * 60..=14 * 60).contains(&o)) {
        return Err(ApiError::invalid("The offset from UTC must be between -14 and +14 hours.").hint("Give the offset in minutes, for example 120 for UTC+2."));
    }
    let head: String = content.chars().take(2_000).collect::<String>().to_lowercase();
    if head.contains("<html") || head.contains("<!doctype") || head.contains("<table") || content.starts_with("PK") {
        return Err(ApiError::invalid("This is a web page or a spreadsheet, not a CSV file.")
            .hint("Open it in a spreadsheet program, save it as CSV, and import that file."));
    }
    let mut sections = table::sections(content).map_err(|missing| {
        ApiError::invalid(format!("No table of closed trades was found. Missing columns: {}.", missing.join(", ")))
            .hint("The first row of the table must name its columns, for example: open time, close time, symbol, side, quantity, open price, close price, profit.")
    })?;
    let mut out = Collected::default();
    // A full MetaTrader 5 report lists the same trades twice, as positions and as deals.
    if sections.iter().any(|s| s.header.layout == Layout::Positions && !s.rows.is_empty())
        && sections.iter().any(|s| s.header.layout == Layout::Deals)
    {
        sections.retain(|s| s.header.layout != Layout::Deals);
        out.notes.push("The report lists positions and deals. Positions were used, because deals repeat the same trades.".into());
    }
    let clock = Clock { zone: params.zone, offset_min: params.offset_min, order: order_of(&sections) };
    let decimal_comma = sections.iter().any(|s| {
        let cols = [Col::Qty, Col::OpenPrice, Col::ClosePrice, Col::Stop, Col::Target, Col::Cost, Col::Swap, Col::Profit];
        s.rows.iter().any(|r| cols.iter().any(|c| s.header.cells(r, *c).any(proves_decimal_comma)))
    });
    for s in &sections {
        let reader = Reader { instruments, clock, decimal_comma, cost_sign: cost_sign(s, decimal_comma) };
        match s.header.layout {
            Layout::Positions => trades::positions(&reader, s, &mut out),
            Layout::Deals => deals::deals(&reader, s, &mut out),
            Layout::ListOfTrades => trades::list_of_trades(&reader, s, &params.file_name, &mut out),
        }
        if let Some((line, rows)) = s.cut.filter(|(_, rows)| *rows > 0) {
            let rows = if rows == 1 { "the row after it was".into() } else { format!("the {rows} rows after it were") };
            out.error(line, format!("This line reads like the title of another table, so {rows} not read. Remove the line if they are trades."));
        }
    }
    let short: Vec<u32> = sections.iter().flat_map(|s| s.short.iter().copied()).collect();
    match short[..] {
        [] => {}
        [line] => out.notes.push(format!("Line {line} is too short for a trade and was not read.")),
        [first, ..] => out.notes.push(format!("{} lines are too short for a trade and were not read, the first is line {first}. Totals look like that.", short.len())),
    }
    Ok(finish(out, params.account_id.as_deref().filter(|a| !a.is_empty()), existing, now))
}

fn order_of(sections: &[Section]) -> DateOrder {
    date_order(sections.iter().flat_map(|s| {
        s.rows.iter().flat_map(|r| s.header.cells(r, Col::OpenTime).chain(s.header.cells(r, Col::CloseTime)))
    }))
}

/// MetaTrader prints a charge as a negative figure. Other files do either; one negative figure settles it.
fn cost_sign(s: &Section, decimal_comma: bool) -> f64 {
    let negative = |r: &Row| s.header.cells(r, Col::Cost).any(|c| matches!(cells::number(c, decimal_comma), Ok(Some(v)) if v < 0.0));
    if s.header.metatrader || s.rows.iter().any(negative) { -1.0 } else { 1.0 }
}

/// What makes two trades the same trade. The account is compared separately.
type Print = (String, Direction, i64, Ms, i64, Ms, i64);

fn print(t: &Trade) -> Print {
    let k = |x: f64| (x * 1e6).round() as i64;
    (t.instrument_id.clone(), t.direction, k(t.qty), t.entry_at, k(t.entry_price), t.exit_at, k(t.exit_price))
}

/// Drops duplicates, names the trades and writes the summary.
fn finish(mut c: Collected, account: Option<&str>, existing: &[Trade], now: Ms) -> (Vec<Trade>, ImportSummary) {
    // The same fill can really happen twice (two equal orders in one second), so copies are counted, not just seen.
    let mut have: HashMap<Print, u32> = HashMap::new();
    for t in existing.iter().filter(|t| t.source == TradeSource::Reported) {
        let same_account = account.is_none() || t.account_id.is_none() || t.account_id.as_deref() == account;
        if same_account {
            *have.entry(print(t)).or_default() += 1;
        }
    }
    let mut ids: HashSet<String> = existing.iter().map(|t| t.id.clone()).collect();
    let mut tickets: HashSet<(String, Print)> = HashSet::new();
    let (mut trades, mut duplicates) = (Vec::new(), 0u32);
    let (mut mismatches, mut computed, mut last_stop, mut wrong_side): (Vec<Mismatch>, u32, u32, u32) = (Vec::new(), 0, 0, 0);
    for d in c.drafts {
        let mut t = d.trade;
        if t.exit_at > now.saturating_add(MINUTE) {
            c.errors.push(RowError { line: d.line, message: "The close is in the future. Check the time zone of the statement.".into() });
            continue;
        }
        let key = print(&t);
        // Without a ticket an exact copy of a row is taken for a repeated row.
        let repeated = !tickets.insert((d.ticket, key.clone()));
        if repeated {
            duplicates += 1;
            continue;
        }
        if let Some(n) = have.get_mut(&key).filter(|n| **n > 0) {
            *n -= 1;
            duplicates += 1;
            continue;
        }
        t.account_id = account.map(String::from);
        let mut copy = 0;
        t.id = loop {
            let id = format!("rep-{}", &hash_json(&(&key, account, copy))[..16]);
            if ids.insert(id.clone()) {
                break id;
            }
            copy += 1;
        };
        mismatches.extend(d.mismatch);
        computed += u32::from(d.profit_computed);
        last_stop += u32::from(t.risk_micros.is_some());
        wrong_side += u32::from(t.stop_loss.is_some() && t.risk_micros.is_none());
        trades.push(t);
    }
    if let Some(worst) = mismatches.iter().max_by(|a, b| a.gap().total_cmp(&b.gap())) {
        c.notes.push(format!(
            "{} have a reported profit that differs by more than 10 percent from the one the prices give, the most on line {} ({:.2} reported, {:.2} computed). The reported profit is kept. Check the contract size of the instrument against your broker.",
            count(mismatches.len() as u32), worst.line, worst.reported, worst.computed
        ));
    }
    if computed > 0 {
        c.notes.push(format!("{} had no profit in the file. It was computed from the prices and the instrument's tick value.", count(computed)));
    }
    if last_stop > 0 {
        c.notes.push("A statement shows the last stop, not the first one. If stops were moved, R in these trades is only an estimate.".into());
    }
    if wrong_side > 0 {
        c.notes.push(format!("{} have a stop at or beyond the entry, so the planned risk is unknown and they have no R.", count(wrong_side)));
    }
    trades.sort_by(|a, b| (a.exit_at, a.entry_at, &a.id).cmp(&(b.exit_at, b.entry_at, &b.id)));
    c.errors.sort_by_key(|e| e.line);
    if c.errors.len() > MAX_ERRORS {
        c.notes.push(format!("{} rows had errors. The first {MAX_ERRORS} are listed.", c.errors.len()));
        c.errors.truncate(MAX_ERRORS);
    }
    let summary = ImportSummary { imported: trades.len() as u32, duplicates, skipped: c.skipped, errors: c.errors, notes: c.notes };
    (trades, summary)
}

fn count(n: u32) -> String {
    if n == 1 { "1 trade".into() } else { format!("{n} trades") }
}

#[cfg(test)]
mod tests;
