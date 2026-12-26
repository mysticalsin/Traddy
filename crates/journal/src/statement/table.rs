//! Splits delimited text into rows and finds the trade tables inside it.
use std::collections::BTreeMap;

pub struct Row {
    /// Line in the file, starting at 1.
    pub line: u32,
    pub cells: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Col {
    Id,
    OpenTime,
    CloseTime,
    Symbol,
    Side,
    Qty,
    OpenPrice,
    ClosePrice,
    Stop,
    Target,
    Cost,
    Swap,
    Profit,
    /// in, out, in/out
    Entry,
    /// Links the deals of one position, when the export has it.
    Position,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One row per closed position (MetaTrader 5 positions, MetaTrader 4, generic).
    Positions,
    /// One row per execution; entries and exits must be paired.
    Deals,
    /// Two rows per trade sharing a number, "Entry long" and "Exit long".
    ListOfTrades,
}

pub struct Header {
    pub layout: Layout,
    pub cols: BTreeMap<Col, Vec<usize>>,
    pub width: usize,
    /// The profit column already has costs taken off.
    pub profit_is_net: bool,
    /// Column names of a MetaTrader report, where costs are negative by definition.
    pub metatrader: bool,
}

pub struct Section {
    pub header: Header,
    pub rows: Vec<Row>,
    /// Lines inside the table with too few cells for a trade: totals, or damaged rows.
    pub short: Vec<u32>,
    /// A line of text that ended the table, and how many rows with figures followed it without a header of their own.
    pub cut: Option<(u32, u32)>,
}

impl Header {
    pub fn cell<'a>(&self, row: &'a Row, col: Col) -> &'a str {
        self.cols.get(&col).and_then(|c| c.first()).and_then(|i| row.cells.get(*i)).map_or("", |s| s.trim())
    }
    pub fn cells<'a>(&self, row: &'a Row, col: Col) -> impl Iterator<Item = &'a str> {
        self.cols.get(&col).into_iter().flatten().filter_map(|i| row.cells.get(*i)).map(|s| s.trim())
    }
}

/// Quotes may hold delimiters, doubled quotes and line breaks.
pub fn split(content: &str, delimiter: char) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut cells, mut cell) = (Vec::new(), String::new());
    let (mut quoted, mut line, mut started) = (false, 1u32, 1u32);
    let mut it = content.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        if quoted {
            match c {
                '"' if it.peek() == Some(&'"') => {
                    it.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                _ => {
                    line += u32::from(c == '\n');
                    cell.push(c);
                }
            }
            continue;
        }
        match c {
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\r' => {}
            '\n' => {
                cells.push(std::mem::take(&mut cell));
                rows.push(Row { line: started, cells: std::mem::take(&mut cells) });
                line += 1;
                started = line;
            }
            _ if c == delimiter => cells.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !cells.is_empty() {
        cells.push(cell);
        rows.push(Row { line: started, cells });
    }
    rows
}

fn plain(cell: &str) -> String {
    cell.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '%').collect()
}

fn column(name: &str) -> Option<Col> {
    Some(match name {
        "ticket" | "deal" | "id" | "tradeid" | "trade" | "tradeno" | "number" => Col::Id,
        "position" | "positionid" => Col::Position,
        "time" | "datetime" | "dateandtime" | "date" | "opentime" | "opendate" | "opendatetime" | "openedat" | "opened" | "openingtime"
        | "entrytime" | "entrydate" | "entrydatetime" | "entryat" | "timeopen" | "dateopened" => Col::OpenTime,
        "time1" | "time2" | "closetime" | "closedate" | "closedatetime" | "closedat" | "closed" | "closingtime" | "exittime" | "exitdate"
        | "exitdatetime" | "exitat" | "timeclose" | "dateclosed" => Col::CloseTime,
        "symbol" | "instrument" | "item" | "market" | "ticker" | "pair" | "asset" | "product" => Col::Symbol,
        "type" | "side" | "buysell" | "longshort" | "action" | "tradetype" => Col::Side,
        "direction" => Col::Entry,
        "volume" | "size" | "quantity" | "qty" | "lots" | "contracts" | "units" | "shares" | "positionsize" | "positionsizeqty" | "sizeqty" => Col::Qty,
        "price" | "openprice" | "entryprice" | "priceopen" | "openingprice" | "avgentryprice" | "entry" => Col::OpenPrice,
        "price1" | "price2" | "closeprice" | "exitprice" | "priceclose" | "closingprice" | "avgexitprice" | "exit" => Col::ClosePrice,
        "sl" | "stoploss" | "stop" | "stopprice" | "initialstop" => Col::Stop,
        "tp" | "takeprofit" | "target" | "targetprice" => Col::Target,
        "commission" | "commissions" | "fee" | "fees" | "taxes" | "charges" | "costs" => Col::Cost,
        "swap" | "financing" | "rollover" | "overnight" => Col::Swap,
        "profit" | "grossprofit" | "grosspnl" | "grosspl" | "pnl" | "pl" | "netprofit" | "netpnl" | "netpl" | "realizedpnl" | "realizedpl" => Col::Profit,
        _ => return None,
    })
}

/// "Price USD" and "Net P&L EUR" carry the currency in the name.
fn known(cell: &str) -> Option<(Col, String)> {
    let p = plain(cell);
    let short = ["usd", "eur", "gbp", "jpy"].iter().find_map(|c| p.strip_suffix(c)).unwrap_or(&p).to_string();
    column(&p).or_else(|| column(&short)).map(|c| (c, short))
}

/// The header of a table of trades, or the columns that were recognised when it is not one.
fn header(row: &Row) -> Result<Header, Vec<Col>> {
    let mut cols: BTreeMap<Col, Vec<usize>> = BTreeMap::new();
    let mut names = Vec::new();
    for (i, cell) in row.cells.iter().enumerate() {
        let Some((mut col, name)) = known(cell) else { continue };
        // MetaTrader prints "Time" and "Price" twice: first the open, then the close.
        if matches!(name.as_str(), "time" | "price" | "date" | "datetime") {
            let close = if col == Col::OpenTime { Col::CloseTime } else { Col::ClosePrice };
            if cols.contains_key(&col) && !cols.contains_key(&close) {
                col = close;
            }
        }
        cols.entry(col).or_default().push(i);
        names.push(name);
    }
    // Without an execution column, "Direction" is where buy and sell stand.
    if !cols.contains_key(&Col::Side)
        && let Some(i) = cols.remove(&Col::Entry)
    {
        cols.insert(Col::Side, i);
    }
    let has = |need: &[Col]| need.iter().all(|c| cols.contains_key(c));
    let named = |n: &str| names.iter().any(|x| x == n);
    let layout = if has(&[Col::OpenTime, Col::CloseTime, Col::Symbol, Col::Side, Col::Qty, Col::OpenPrice, Col::ClosePrice]) {
        Layout::Positions
    } else if has(&[Col::OpenTime, Col::Symbol, Col::Side, Col::Qty, Col::OpenPrice, Col::Entry]) && !cols.contains_key(&Col::ClosePrice) {
        Layout::Deals
    } else if named("trade") && has(&[Col::Id, Col::Side, Col::OpenTime, Col::OpenPrice, Col::Qty]) && !cols.contains_key(&Col::ClosePrice) {
        Layout::ListOfTrades
    } else {
        return Err(cols.into_keys().collect());
    };
    Ok(Header {
        layout,
        cols,
        width: row.cells.len(),
        profit_is_net: names.iter().any(|n| n.starts_with("net")),
        metatrader: named("sl") && named("tp") || layout == Layout::Deals,
    })
}

/// A row of names without any figure: either the title of the next part of a report or the header of a table that
/// is not about closed trades (pending orders, open positions).
fn ends_section(row: &Row) -> bool {
    let filled: Vec<&String> = row.cells.iter().filter(|c| !c.trim().is_empty()).collect();
    let words = filled.iter().all(|c| !c.chars().any(|x| x.is_ascii_digit()));
    match filled.len() {
        0 => false,
        1 => words,
        _ => words && filled.iter().filter(|c| known(c).is_some()).count() >= 3,
    }
}

/// What a row-per-trade table needs, in the words of the error message.
const NEEDED: [(Col, &str); 7] = [
    (Col::OpenTime, "open time"),
    (Col::CloseTime, "close time"),
    (Col::Symbol, "symbol"),
    (Col::Side, "side"),
    (Col::Qty, "quantity"),
    (Col::OpenPrice, "open price"),
    (Col::ClosePrice, "close price"),
];

/// Every table of trades in the file. When there is none: the columns missing from the row that came closest.
pub fn sections(content: &str) -> Result<Vec<Section>, Vec<&'static str>> {
    let mut best: (usize, Vec<Section>) = (0, Vec::new());
    let mut closest: Vec<Col> = Vec::new();
    for delimiter in ['\t', ';', ',', '|'] {
        let mut found: Vec<Section> = Vec::new();
        let mut open = false;
        for row in split(content, delimiter) {
            match header(&row) {
                Ok(h) => {
                    found.push(Section { header: h, rows: Vec::new(), short: Vec::new(), cut: None });
                    open = true;
                    continue;
                }
                Err(cols) if cols.len() > closest.len() => closest = cols,
                Err(_) => {}
            }
            let Some(s) = found.last_mut() else { continue };
            let filled = row.cells.iter().filter(|c| !c.trim().is_empty()).count();
            if ends_section(&row) {
                // The header of another kind of table explains the rows below it. A lone title does not yet.
                s.cut = if filled > 1 { None } else if open { Some((row.line, 0)) } else { s.cut };
                open = false;
            } else if open {
                match filled {
                    0 => {}
                    1..=3 => s.short.push(row.line),
                    _ => s.rows.push(row),
                }
            } else if filled >= 4
                && let Some((_, rows)) = &mut s.cut
            {
                *rows += 1;
            }
        }
        let rows = found.iter().map(|s| s.rows.len() + 1).sum::<usize>();
        if rows > best.0 {
            best = (rows, found);
        }
    }
    if best.0 > 0 {
        return Ok(best.1);
    }
    Err(NEEDED.iter().filter(|(c, _)| !closest.contains(c)).map(|(_, name)| *name).collect())
}
