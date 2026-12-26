//! Pairs entry and exit deals. A report without position numbers cannot say which entry an exit belongs to when
//! several were open, so those are paired oldest first and the import says so.
use super::table::{Col, Row, Section};
use super::trades::{Facts, SideCell, build, check_width, side};
use super::{Collected, Reader};
use std::collections::{BTreeMap, HashSet};
use traddy_domain::*;

/// Below this a remaining quantity is rounding noise.
const EPS: f64 = 1e-9;

/// An entry deal, or what is left of it.
struct Lot {
    at: Ms,
    price: f64,
    left: f64,
    /// Entry commission per unit, so a partial close carries its share.
    cost_per_unit: f64,
}

struct Deal<'a> {
    row: &'a Row,
    instrument: Instrument,
    direction: Direction,
    at: Ms,
    price: f64,
    qty: f64,
    cost: f64,
    profit: Option<f64>,
    entry: String,
    book: String,
}

pub fn deals(reader: &Reader, s: &Section, out: &mut Collected) {
    let h = &s.header;
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    for row in &s.rows {
        let direction = match side(h.cell(row, Col::Side)) {
            SideCell::Trade(d) => d,
            SideCell::NotATrade => {
                out.skipped += 1;
                continue;
            }
            SideCell::Unreadable => {
                out.error(row.line, "The type is neither buy nor sell.");
                continue;
            }
        };
        let ticket = h.cell(row, Col::Id);
        if !ticket.is_empty() && !seen.insert(ticket) {
            out.skipped += 1;
            continue;
        }
        let read = || -> Result<Deal, String> {
            check_width(h, row)?;
            let instrument = reader.instrument(h.cell(row, Col::Symbol))?;
            Ok(Deal {
                row,
                direction,
                at: reader.clock.instant(h.cell(row, Col::OpenTime))?,
                price: reader.positive(h.cell(row, Col::OpenPrice), "price")?,
                qty: reader.positive(h.cell(row, Col::Qty), "volume")?,
                cost: reader.cost(h, row)?,
                profit: reader.optional(h.cell(row, Col::Profit), "profit")?,
                entry: h.cell(row, Col::Entry).to_lowercase().chars().filter(|c| c.is_alphabetic()).collect(),
                book: format!("{}|{}", instrument.id, h.cell(row, Col::Position)),
                instrument,
            })
        };
        match read() {
            Ok(d) => list.push(d),
            Err(e) => out.error(row.line, e),
        }
    }
    // Reports can run newest first. Ties keep the file's order.
    if list.first().zip(list.last()).is_some_and(|(a, b)| a.at > b.at) {
        list.reverse();
    }
    list.sort_by_key(|d| d.at);

    let mut books: BTreeMap<(String, Direction), Vec<Lot>> = BTreeMap::new();
    let mut several = 0u32;
    for d in &list {
        // The deal's side is the side of the execution: a sell that goes "out" closes a long.
        let closes = d.direction.flip();
        match d.entry.as_str() {
            "in" => open(&mut books, d, d.qty, d.cost / d.qty),
            "out" | "outby" => {
                close(&mut books, d, closes, d.qty, d.cost, &mut several, out);
            }
            "inout" => {
                let held: f64 = books.get(&(d.book.clone(), closes)).map_or(0.0, |l| l.iter().map(|x| x.left).sum());
                let part = held.min(d.qty);
                close(&mut books, d, closes, part, d.cost * part / d.qty, &mut several, out);
                if d.qty - part > EPS {
                    open(&mut books, d, d.qty - part, d.cost / d.qty);
                }
            }
            _ => out.error(d.row.line, "The direction is neither in nor out."),
        }
    }
    let left = books.values().flatten().filter(|l| l.left > EPS).count();
    if left > 0 {
        out.skipped += left as u32;
        out.notes.push(format!("{left} entries had no exit in this file and were left out. Import again after they close."));
    }
    if several > 0 {
        out.notes.push(format!(
            "{several} exits happened while more than one entry was open. They were paired oldest first, which may differ from your platform."
        ));
    }
}

fn open(books: &mut BTreeMap<(String, Direction), Vec<Lot>>, d: &Deal, qty: f64, cost_per_unit: f64) {
    books.entry((d.book.clone(), d.direction)).or_default().push(Lot { at: d.at, price: d.price, left: qty, cost_per_unit });
}

/// One exit deal becomes one trade, so its reported profit stays whole. The entry price is the average of the
/// entries it used up.
fn close(books: &mut BTreeMap<(String, Direction), Vec<Lot>>, d: &Deal, held: Direction, qty: f64, exit_cost: f64, several: &mut u32, out: &mut Collected) {
    let lots = books.entry((d.book.clone(), held)).or_default();
    let available: f64 = lots.iter().map(|l| l.left).sum();
    if qty <= EPS || available + EPS < qty {
        out.error(d.row.line, "This exit has no matching entry in the file. Export a period that starts before the position was opened.");
        return;
    }
    *several += u32::from(lots.len() > 1);
    let entry_at = lots[0].at;
    let (mut need, mut paid, mut cost) = (qty, 0.0, exit_cost);
    while need > EPS && !lots.is_empty() {
        let lot = &mut lots[0];
        let take = need.min(lot.left);
        paid += take * lot.price;
        cost += take * lot.cost_per_unit;
        lot.left -= take;
        need -= take;
        if lot.left <= EPS {
            lots.remove(0);
        }
    }
    let facts = Facts {
        line: d.row.line,
        ticket: format!("line {}", d.row.line),
        direction: held,
        qty,
        entry_at,
        entry_price: paid / qty,
        exit_at: d.at,
        exit_price: d.price,
        stop: None,
        target: None,
        cost,
        profit: d.profit,
        profit_is_net: false,
    };
    match build(&d.instrument, facts) {
        Ok(t) => out.drafts.push(t),
        Err(e) => out.error(d.row.line, e),
    }
}
