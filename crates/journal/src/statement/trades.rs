//! Turns statement rows into trades, for layouts where a row (or a pair of rows) is a whole trade.
use super::cells::number;
use super::symbols::{from_file_name, resolve};
use super::table::{Col, Header, Row, Section};
use super::{Collected, Reader};
use std::collections::BTreeMap;
use traddy_domain::*;

/// A trade read from the file, before duplicates are removed.
pub struct Draft {
    pub line: u32,
    /// Only used to tell equal fills from repeated rows. Never stored.
    pub ticket: String,
    pub trade: Trade,
    pub mismatch: Option<Mismatch>,
    pub profit_computed: bool,
}

/// Reported and computed profit that do not fit together, in account currency.
pub struct Mismatch {
    pub line: u32,
    pub reported: f64,
    pub computed: f64,
}

impl Mismatch {
    pub fn gap(&self) -> f64 {
        (self.reported - self.computed).abs()
    }
}

/// The figures of one trade, whatever layout they came from.
pub struct Facts {
    pub line: u32,
    pub ticket: String,
    pub direction: Direction,
    pub qty: f64,
    pub entry_at: Ms,
    pub entry_price: f64,
    pub exit_at: Ms,
    pub exit_price: f64,
    pub stop: Option<f64>,
    pub target: Option<f64>,
    /// Commission, fees and swap as one cost. Positive was paid.
    pub cost: f64,
    pub profit: Option<f64>,
    pub profit_is_net: bool,
}

pub enum SideCell {
    Trade(Direction),
    /// Deposits, credits and pending orders: not trades.
    NotATrade,
    Unreadable,
}

pub fn side(cell: &str) -> SideCell {
    match cell.trim().to_lowercase().as_str() {
        "buy" | "long" | "b" | "bought" => SideCell::Trade(Direction::Long),
        "sell" | "short" | "s" | "sold" => SideCell::Trade(Direction::Short),
        "" => SideCell::Unreadable,
        x if x.contains("limit") || x.contains("stop") => SideCell::NotATrade,
        x if ["balance", "credit", "deposit", "withdraw", "correction", "bonus", "commission", "dividend", "interest", "charge", "tax"]
            .iter()
            .any(|w| x.contains(w)) =>
        {
            SideCell::NotATrade
        }
        _ => SideCell::Unreadable,
    }
}

impl Reader<'_> {
    pub fn instrument(&self, symbol: &str) -> Result<Instrument, String> {
        let shown: String = symbol.trim().chars().take(24).collect();
        if shown.is_empty() {
            return Err("The symbol is empty.".into());
        }
        let mut m = resolve(self.instruments, symbol);
        match (m.status.as_str(), m.matches.pop()) {
            ("ok", Some(i)) => Ok(i),
            ("ambiguous", Some(last)) => {
                let ids: Vec<String> = m.matches.into_iter().chain([last]).map(|i| i.id).collect();
                Err(format!(
                    "The symbol \"{shown}\" fits more than one instrument ({}). Replace it in the file with the one you traded and import again.",
                    ids.join(", ")
                ))
            }
            _ => Err(format!("The symbol \"{shown}\" is not a known instrument. Add it as an alias to the instrument it means and import again.")),
        }
    }

    pub fn optional(&self, cell: &str, what: &str) -> Result<Option<f64>, String> {
        number(cell, self.decimal_comma).map_err(|()| format!("The {what} is not a number."))
    }

    pub fn positive(&self, cell: &str, what: &str) -> Result<f64, String> {
        match self.optional(cell, what)? {
            Some(v) if v > 0.0 => Ok(v),
            Some(_) => Err(format!("The {what} must be more than zero.")),
            None => Err(format!("The {what} is empty.")),
        }
    }

    /// Commission, fees and taxes (sign depends on the file) and swap (always credited when positive).
    pub fn cost(&self, header: &Header, row: &Row) -> Result<f64, String> {
        let mut total = 0.0;
        for c in header.cells(row, Col::Cost) {
            total += self.cost_sign * self.optional(c, "commission")?.unwrap_or(0.0);
        }
        for c in header.cells(row, Col::Swap) {
            total -= self.optional(c, "swap")?.unwrap_or(0.0);
        }
        Ok(total)
    }
}

/// More filled cells than columns means a thousands comma split a number. Everything after it sits in the wrong
/// column, so the row must not be read at all.
pub fn check_width(header: &Header, row: &Row) -> Result<(), String> {
    let used = row.cells.iter().rposition(|c| !c.trim().is_empty()).map_or(0, |i| i + 1);
    if used > header.width {
        return Err("The row has more cells than the header has columns. Put quotes around numbers that contain commas.".into());
    }
    Ok(())
}

pub fn positions(reader: &Reader, s: &Section, out: &mut Collected) {
    let h = &s.header;
    for row in &s.rows {
        let direction = match side(h.cell(row, Col::Side)) {
            SideCell::Trade(d) => d,
            SideCell::NotATrade => {
                out.skipped += 1;
                continue;
            }
            SideCell::Unreadable => {
                out.error(row.line, "The side is neither buy nor sell.");
                continue;
            }
        };
        let read = || -> Result<Draft, String> {
            check_width(h, row)?;
            let instrument = reader.instrument(h.cell(row, Col::Symbol))?;
            let id = h.cell(row, Col::Id);
            build(
                &instrument,
                Facts {
                    line: row.line,
                    ticket: if id.is_empty() { h.cell(row, Col::Position) } else { id }.to_string(),
                    direction,
                    qty: reader.positive(h.cell(row, Col::Qty), "quantity")?,
                    entry_at: reader.clock.instant(h.cell(row, Col::OpenTime))?,
                    entry_price: reader.positive(h.cell(row, Col::OpenPrice), "open price")?,
                    exit_at: reader.clock.instant(h.cell(row, Col::CloseTime))?,
                    exit_price: reader.positive(h.cell(row, Col::ClosePrice), "close price")?,
                    stop: reader.optional(h.cell(row, Col::Stop), "stop")?,
                    target: reader.optional(h.cell(row, Col::Target), "target")?,
                    cost: reader.cost(h, row)?,
                    profit: reader.optional(h.cell(row, Col::Profit), "profit")?,
                    profit_is_net: h.profit_is_net,
                },
            )
        };
        match read() {
            Ok(d) => out.drafts.push(d),
            Err(e) => out.error(row.line, e),
        }
    }
}

/// TradingView writes two rows per trade and leaves the symbol to the file name.
pub fn list_of_trades(reader: &Reader, s: &Section, file_name: &str, out: &mut Collected) {
    let h = &s.header;
    let from_name = from_file_name(reader.instruments, file_name);
    let mut pairs: BTreeMap<u64, Vec<&Row>> = BTreeMap::new();
    for row in &s.rows {
        match h.cell(row, Col::Id).parse::<u64>() {
            Ok(n) => pairs.entry(n).or_default().push(row),
            Err(_) => out.error(row.line, "The trade number is missing."),
        }
    }
    out.notes.push("TradingView's list of trades usually comes from its strategy tester. Those are tester results, not real fills.".into());
    out.notes.push("Its profit already includes commission, so no separate cost is shown.".into());
    for rows in pairs.values() {
        let line = rows[0].line;
        let kind = |r: &Row| h.cell(r, Col::Side).to_lowercase();
        let (entry, exit) = match rows[..] {
            [a, b] if kind(a).starts_with("entry") && kind(b).starts_with("exit") => (a, b),
            [a, b] if kind(a).starts_with("exit") && kind(b).starts_with("entry") => (b, a),
            // Still open when the list was exported.
            [a] if kind(a).starts_with("entry") => {
                out.skipped += 1;
                continue;
            }
            _ => {
                out.error(line, "A trade needs exactly one entry row and one exit row with the same number.");
                continue;
            }
        };
        // An open trade is listed with an exit that has not happened.
        if h.cell(exit, Col::OpenPrice).is_empty() || h.cell(exit, Col::OpenTime).is_empty() {
            out.skipped += 1;
            continue;
        }
        let read = || -> Result<Draft, String> {
            check_width(h, entry)?;
            check_width(h, exit)?;
            let direction = match (kind(entry).contains("long"), kind(entry).contains("short")) {
                (true, false) => Direction::Long,
                (false, true) => Direction::Short,
                _ => return Err("The type is neither long nor short.".into()),
            };
            let symbol = h.cell(entry, Col::Symbol);
            let instrument = if !symbol.is_empty() {
                reader.instrument(symbol)?
            } else {
                from_name.clone().ok_or("The file does not say which instrument this is. Keep TradingView's file name, or add a Symbol column.")?
            };
            build(
                &instrument,
                Facts {
                    line,
                    ticket: h.cell(entry, Col::Id).to_string(),
                    direction,
                    qty: reader.positive(h.cell(entry, Col::Qty), "quantity")?,
                    entry_at: reader.clock.instant(h.cell(entry, Col::OpenTime))?,
                    entry_price: reader.positive(h.cell(entry, Col::OpenPrice), "entry price")?,
                    exit_at: reader.clock.instant(h.cell(exit, Col::OpenTime))?,
                    exit_price: reader.positive(h.cell(exit, Col::OpenPrice), "exit price")?,
                    stop: None,
                    target: None,
                    cost: 0.0,
                    profit: reader.optional(h.cell(exit, Col::Profit), "profit")?,
                    profit_is_net: true,
                },
            )
        };
        match read() {
            Ok(d) => out.drafts.push(d),
            Err(e) => out.error(line, e),
        }
    }
}

/// Profit in account currency for a price move, in floating point so absurd input cannot overflow.
fn value(i: &Instrument, qty: f64, ticks: i64, at_price: f64) -> f64 {
    let quote = ticks as f64 * (qty / i.qty_step) * i.tick_value_micros as f64 / 1e6;
    if i.convert_by_price && at_price > 0.0 { quote / at_price } else { quote }
}

fn micros(amount: f64) -> Result<i64, String> {
    let m = (amount * 1e6).round();
    if m.is_finite() && m.abs() < 9e17 { Ok(m as i64) } else { Err("An amount in this row is too large to be real.".into()) }
}

pub fn build(i: &Instrument, f: Facts) -> Result<Draft, String> {
    if !(i.tick_size > 0.0 && i.qty_step > 0.0) {
        return Err(format!("The instrument {} has no valid tick size or quantity step.", i.id));
    }
    if f.exit_at < f.entry_at {
        return Err("The close is before the open.".into());
    }
    let tick = |p: f64| i.to_ticks(p);
    let (entry, exit) = (tick(f.entry_price), tick(f.exit_price));
    if entry <= 0 || exit <= 0 {
        return Err(format!("The price is below one tick of {}. Check the symbol.", i.id));
    }
    let sign = f.direction.sign();
    let moved = (exit - entry) * sign;
    let computed = value(i, f.qty, moved, f.exit_price);
    // What the price move alone earned, as far as the file tells.
    let gross = f.profit.map(|p| if f.profit_is_net { p + f.cost } else { p });
    let mismatch = gross
        .filter(|g| (g - computed).abs() > 1.0 && (g - computed).abs() > 0.1 * computed.abs().max(g.abs()))
        .map(|g| Mismatch { line: f.line, reported: g, computed });
    let gross_value = gross.unwrap_or(computed);
    let stop = f.stop.filter(|s| *s > 0.0).map(tick);
    let risk_ticks = stop.map(|s| (entry - s) * sign).filter(|r| *r > 0);
    let risk = risk_ticks.map(|r| {
        // When the broker's contract is worth more or less than ours, the file's own profit gives the true scale.
        let per_tick = if mismatch.is_some() && moved != 0 && gross_value * (moved as f64) > 0.0 {
            gross_value / moved as f64
        } else {
            value(i, f.qty, 1, i.to_price(stop.unwrap_or(entry)))
        };
        per_tick * r as f64 + f.cost.max(0.0)
    });
    let (gross_micros, commission_micros) = (micros(gross_value)?, micros(f.cost)?);
    let net_micros = gross_micros - commission_micros;
    let risk_micros = risk.map(micros).transpose()?.filter(|r| *r > 0);
    let trade = Trade {
        id: String::new(),
        source: TradeSource::Reported,
        provenance: Provenance::Reported,
        session_id: None,
        account_id: None,
        dataset_id: None,
        instrument_id: i.id.clone(),
        direction: f.direction,
        qty: f.qty,
        entry_at: f.entry_at,
        entry_price: i.to_price(entry),
        exit_at: f.exit_at,
        exit_price: i.to_price(exit),
        stop_loss: stop.map(|s| i.to_price(s)),
        take_profit: f.target.filter(|t| *t > 0.0).map(|t| i.to_price(tick(t))),
        exit_reason: ExitReason::Reported,
        gross_micros,
        commission_micros,
        net_micros,
        risk_micros,
        r: risk_micros.map(|r| net_micros as f64 / r as f64),
        mae_r: None,
        mfe_r: None,
        market_session: session_at(f.entry_at),
        regime: VolRegime::Unknown,
        setup: None,
        wave_state: None,
        evidence_score: None,
        news_minutes: None,
        proposal_id: None,
        plan: None,
        tags: Vec::new(),
        mistakes: Vec::new(),
        note: String::new(),
        rating: None,
        playbook_id: None,
        screenshots: Vec::new(),
        reviewed_at: None,
    };
    Ok(Draft { line: f.line, ticket: f.ticket, trade, mismatch, profit_computed: gross.is_none() })
}
