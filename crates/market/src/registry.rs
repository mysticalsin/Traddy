//! Built-in instruments. Spot, CFD, future and ETF versions of one market are different instruments.
use traddy_domain::*;

const CONFIRM: &str = "Typical retail specification, not checked against any broker. Confirm tick size, contract size, \
hours, spread and commission with your own broker before relying on money figures.";

/// Trades nearly around the clock with an hour's break at 17:00 New York.
const METAL_INDEX: TradingHours = TradingHours {
    zone: Zone::NewYork,
    week_open_min: 18 * 60,
    week_close_min: 17 * 60,
    break_start_min: Some(17 * 60),
    break_end_min: Some(18 * 60),
};
const FX: TradingHours = TradingHours {
    zone: Zone::NewYork,
    week_open_min: 17 * 60,
    week_close_min: 17 * 60,
    break_start_min: None,
    break_end_min: None,
};
/// Regular US share hours. The overnight closure is a break that runs through midnight, and a Sunday open of
/// 24:00 means the week begins with Monday's open.
const US_SHARES: TradingHours = TradingHours {
    zone: Zone::NewYork,
    week_open_min: 24 * 60,
    week_close_min: 16 * 60,
    break_start_min: Some(16 * 60),
    break_end_min: Some(9 * 60 + 30),
};

/// One line of the table below.
struct Row {
    id: &'static str,
    name: &'static str,
    kind: InstrumentKind,
    underlying: &'static str,
    tick: f64,
    decimals: u8,
    /// Step, smallest and largest size.
    qty: (f64, f64, f64),
    /// Micros of the quote currency per tick per step.
    tick_value: i64,
    commission: i64,
    spread: i64,
    aliases: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    use InstrumentKind::*;
    let row = |id, name, kind, underlying, tick, decimals, qty, tick_value, commission, spread, aliases| Row {
        id, name, kind, underlying, tick, decimals, qty, tick_value, commission, spread, aliases,
    };
    let lots = (0.01, 0.01, 50.0);
    let index_lots = (0.1, 0.1, 500.0);
    let contracts = (1.0, 1.0, 100.0);
    #[rustfmt::skip]
    let all = vec![
        row("XAUUSD", "Gold against the US dollar (CFD)", Cfd, "gold", 0.01, 2, lots, 10_000, 35_000, 25,
            &["gold", "xau", "spot gold", "gold cfd", "goldusd"][..]),
        row("XAGUSD", "Silver against the US dollar (CFD)", Cfd, "silver", 0.001, 3, lots, 50_000, 35_000, 25,
            &["silver", "xag", "spot silver", "silver cfd", "silverusd"]),
        row("US30", "Dow Jones 30 index (CFD)", Cfd, "us30", 0.1, 1, index_lots, 10_000, 0, 20,
            &["dow", "dow jones", "dow 30", "djia", "dow cfd", "dj30", "ws30", "wallstreet30", "us30usd"]),
        row("NAS100", "Nasdaq-100 index (CFD)", Cfd, "nasdaq100", 0.1, 1, index_lots, 10_000, 0, 15,
            &["nasdaq", "nasdaq 100", "ndx", "nasdaq cfd", "us100", "ustec", "ustech100", "nas100usd"]),
        row("USDJPY", "US dollar against the Japanese yen (spot)", Spot, "usdjpy", 0.001, 3, lots, 1_000_000, 35_000, 8,
            &["yen", "dollar yen", "japanese yen", "spot yen"]),
        row("GC", "Gold futures, 100 oz (COMEX)", Future, "gold", 0.10, 1, contracts, 10_000_000, 2_500_000, 2,
            &["gold", "gold futures"]),
        row("MGC", "Micro gold futures, 10 oz (COMEX)", Future, "gold", 0.10, 1, contracts, 1_000_000, 850_000, 2,
            &["gold", "gold futures", "micro gold"]),
        row("SI", "Silver futures, 5,000 oz (COMEX)", Future, "silver", 0.005, 3, contracts, 25_000_000, 2_500_000, 2,
            &["silver", "silver futures"]),
        row("SIL", "Micro silver futures, 1,000 oz (COMEX)", Future, "silver", 0.005, 3, contracts, 5_000_000, 1_250_000, 2,
            &["silver", "silver futures", "micro silver"]),
        row("NQ", "E-mini Nasdaq-100 futures (CME)", Future, "nasdaq100", 0.25, 2, contracts, 5_000_000, 2_250_000, 2,
            &["nasdaq", "nasdaq 100", "ndx", "nasdaq futures", "e-mini nasdaq"]),
        row("MNQ", "Micro E-mini Nasdaq-100 futures (CME)", Future, "nasdaq100", 0.25, 2, contracts, 500_000, 620_000, 2,
            &["nasdaq", "nasdaq 100", "ndx", "nasdaq futures", "micro nasdaq"]),
        row("YM", "E-mini Dow futures (CBOT)", Future, "us30", 1.0, 0, contracts, 5_000_000, 2_250_000, 2,
            &["dow", "dow jones", "dow 30", "djia", "dow futures", "e-mini dow"]),
        row("MYM", "Micro E-mini Dow futures (CBOT)", Future, "us30", 1.0, 0, contracts, 500_000, 620_000, 2,
            &["dow", "dow jones", "dow 30", "djia", "dow futures", "micro dow"]),
        row("6J", "Japanese yen futures, 12,500,000 yen (CME)", Future, "usdjpy", 0.000_000_5, 7, contracts, 6_250_000, 2_500_000, 1,
            &["yen", "japanese yen", "yen futures"]),
        row("QQQ", "Nasdaq-100 fund (US-listed ETF)", Etf, "nasdaq100", 0.01, 2, (1.0, 1.0, 10_000.0), 10_000, 5_000, 1,
            &["nasdaq", "nasdaq 100", "ndx", "nasdaq etf"]),
    ];
    all
}

pub fn built_in() -> Vec<Instrument> {
    let rows = rows();
    rows.iter()
        .map(|r| Instrument {
            id: r.id.into(),
            symbol: r.id.into(),
            name: r.name.into(),
            kind: r.kind,
            underlying: r.underlying.into(),
            quote_ccy: if r.id == "USDJPY" { "JPY" } else { "USD" }.into(),
            tick_size: r.tick,
            price_decimals: r.decimals,
            qty_label: match r.kind {
                InstrumentKind::Future => "contracts",
                InstrumentKind::Etf => "shares",
                InstrumentKind::Cfd | InstrumentKind::Spot => "lots",
            }
            .into(),
            qty_step: r.qty.0,
            min_qty: r.qty.1,
            max_qty: r.qty.2,
            tick_value_micros: r.tick_value,
            convert_by_price: r.id == "USDJPY",
            commission_micros: r.commission,
            typical_spread_ticks: r.spread,
            hours: match r.kind {
                InstrumentKind::Etf => US_SHARES,
                InstrumentKind::Spot => FX,
                InstrumentKind::Cfd | InstrumentKind::Future => METAL_INDEX,
            },
            aliases: r.aliases.iter().map(|a| a.to_string()).collect(),
            not_equivalent: rows
                .iter()
                .filter(|o| o.id != r.id && o.underlying == r.underlying)
                .map(|o| NotEquivalent { instrument_id: o.id.into(), why: why_different(r, o) })
                .collect(),
            verified_at: None,
            note: Some(match r.kind {
                InstrumentKind::Etf => format!("{CONFIRM} Hours are the regular 09:30 to 16:00 session only."),
                InstrumentKind::Future => format!("{CONFIRM} Prices belong to one contract month; months differ."),
                InstrumentKind::Cfd | InstrumentKind::Spot => CONFIRM.into(),
            }),
        })
        .collect()
}

/// Why `b` cannot stand in for `a`, seen from `a`.
fn why_different(a: &Row, b: &Row) -> String {
    use InstrumentKind::*;
    // The yen future counts dollars per yen, so its chart is the other one upside down.
    if a.id == "6J" || b.id == "6J" {
        return "6J is quoted the other way round: dollars per yen, while USDJPY is yen per dollar. When one rises the \
                other falls, so a long in one is a short in the other. 6J is also a dated exchange contract of fixed \
                size with its own price."
            .into();
    }
    match (a.kind, b.kind) {
        (Future, Future) => {
            let ratio = a.tick_value.max(b.tick_value) as f64 / a.tick_value.min(b.tick_value).max(1) as f64;
            let larger = if b.tick_value > a.tick_value { "larger" } else { "smaller" };
            format!(
                "{} is the same market with a contract {ratio:.0} times {larger}. The same number of contracts carries \
                 a different risk, and its order book and fees are its own.",
                b.id
            )
        }
        (Etf, _) | (_, Etf) => {
            let (etf, other) = if a.kind == Etf { (a.id, b.id) } else { (b.id, a.id) };
            format!(
                "{etf} is a share in a fund. It trades 09:30 to 16:00 New York, pays dividends, charges a fee and has a \
                 price about one fortieth of the index. {other} trades nearly around the clock at the index level, so \
                 prices, gaps and sizes do not carry over."
            )
        }
        _ => {
            let (future, other) = if a.kind == Future { (a.id, b.id) } else { (b.id, a.id) };
            format!(
                "{future} is an exchange-traded future with an expiry date, one public price and a fixed contract size. \
                 {other} is a contract with a broker, who sets the price, spread and overnight financing. The two \
                 differ by the cost of carry and by tick value."
            )
        }
    }
}

/// Letters and digits only, upper case, so "XAU/USD", "xau usd" and "XAUUSD" are one name.
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect()
}

fn found(query: &str, status: &str, matches: Vec<Instrument>, explanation: String) -> InstrumentMatch {
    InstrumentMatch { query: query.into(), status: status.into(), matches, explanation }
}

/// Finds an instrument by id, symbol or alias. "NASDAQ" or "gold" is ambiguous on purpose.
pub fn resolve(all: &[Instrument], query: &str) -> InstrumentMatch {
    let q = query.trim();
    let k = key(q);
    if k.is_empty() {
        return found(query, "unknown", vec![], "Type an instrument symbol, for example XAUUSD or NQ.".into());
    }
    if let Some(i) = all.iter().find(|i| i.id == q).or_else(|| all.iter().find(|i| key(&i.id) == k || key(&i.symbol) == k)) {
        return found(query, "ok", vec![i.clone()], format!("{} is {}.", i.symbol, i.name));
    }
    if let Some(m) = by_alias(all, query, &k) {
        return m;
    }
    // Continuous and dated futures symbols such as NQ1!, GCZ26 and MNQH2026.
    if let Some(i) = all.iter().find(|i| i.kind == InstrumentKind::Future && is_contract_of(&k, &key(&i.symbol))) {
        let why = format!("Read as {}, {}. Traddy keeps one entry per future and does not track contract months.", i.symbol, i.name);
        return found(query, "ok", vec![i.clone()], why);
    }
    for (root, removed) in without_broker_marks(q) {
        let rk = key(&root);
        // Letters glued to the end are a broker habit; exchange symbols with an extra letter are other products.
        let glued = !removed.starts_with(['.', '_', '-', '#', '+', '!']);
        let direct = all.iter().find(|i| {
            key(&i.symbol) == rk && !(glued && matches!(i.kind, InstrumentKind::Future | InstrumentKind::Etf))
        });
        let hit = match direct {
            Some(i) => Some(i.clone()),
            None => by_alias(all, query, &rk).filter(|m| m.status == "ok").and_then(|m| m.matches.into_iter().next()),
        };
        if let Some(i) = hit {
            let why = format!(
                "Read as {}, {}. \"{removed}\" looks like a mark your broker adds. Check that its tick size and contract \
                 size match, because brokers use such marks for different account types.",
                i.symbol, i.name
            );
            return found(query, "ok", vec![i], why);
        }
    }
    let known: Vec<&str> = all.iter().map(|i| i.symbol.as_str()).collect();
    found(query, "unknown", vec![], format!("No instrument is called \"{q}\". Known symbols: {}.", known.join(", ")))
}

fn by_alias(all: &[Instrument], query: &str, k: &str) -> Option<InstrumentMatch> {
    let hits: Vec<Instrument> = all.iter().filter(|i| i.aliases.iter().any(|a| key(a) == k)).cloned().collect();
    match hits.as_slice() {
        [] => None,
        [one] => {
            let why = format!("{} is {}.", one.symbol, one.name);
            Some(found(query, "ok", hits, why))
        }
        many => {
            let list: Vec<String> = many.iter().map(|i| format!("{} ({})", i.symbol, i.name)).collect();
            let why = format!(
                "\"{}\" can mean {} different instruments: {}. They have different prices, tick values, hours and costs, \
                 so choose the one you trade.",
                query.trim(),
                many.len(),
                list.join("; ")
            );
            Some(found(query, "ambiguous", hits, why))
        }
    }
}

/// `k` is `root` followed by a month letter and a year, or by `1` for the continuous front month.
fn is_contract_of(k: &str, root: &str) -> bool {
    let Some(rest) = k.strip_prefix(root) else { return false };
    if rest == "1" || rest == "2" {
        return true;
    }
    let mut c = rest.chars();
    let month = c.next().is_some_and(|m| "FGHJKMNQUVXZ".contains(m));
    let year = c.as_str();
    month && matches!(year.len(), 1 | 2 | 4) && year.bytes().all(|b| b.is_ascii_digit())
}

/// Ways to read a broker's spelling: the name without a prefix, without what follows a separator, or without
/// a short run of letters at the end. Returns the remaining name and what was taken off.
fn without_broker_marks(q: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let body = q.trim_start_matches(['#', '.', '_', '-', '+']);
    let prefix = &q[..q.len() - body.len()];
    if !prefix.is_empty() {
        out.push((body.to_string(), prefix.to_string()));
    }
    if let Some(at) = body.find(['.', '_', '-', '#', '+', '!']).filter(|&at| at > 0) {
        out.push((body[..at].to_string(), body[at..].to_string()));
    }
    let lower = body.to_lowercase();
    for suffix in ["micro", "cash", "raw", "ecn", "pro", "std", "spot", "m", "c", "r", "i", "z", "s"] {
        if lower.len() == body.len() && lower.ends_with(suffix) && body.is_char_boundary(body.len() - suffix.len()) {
            let at = body.len() - suffix.len();
            out.push((body[..at].to_string(), body[at..].to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(id: &str) -> Instrument {
        built_in().into_iter().find(|i| i.id == id).unwrap()
    }

    #[test]
    fn one_unit_of_size_earns_the_right_money() {
        // (instrument, quantity, price move, expected quote-currency result)
        for (id, qty, from, to, want) in [
            ("XAUUSD", 1.0, 4000.0, 4001.0, 100.0),
            ("XAGUSD", 1.0, 50.0, 50.1, 500.0),
            ("US30", 1.0, 45000.0, 45001.0, 1.0),
            ("NAS100", 2.0, 24000.0, 24010.0, 20.0),
            ("GC", 1.0, 4000.0, 4001.0, 100.0),
            ("MGC", 1.0, 4000.0, 4001.0, 10.0),
            ("SI", 1.0, 50.0, 50.01, 50.0),
            ("SIL", 1.0, 50.0, 50.01, 10.0),
            ("NQ", 1.0, 24000.0, 24001.0, 20.0),
            ("MNQ", 1.0, 24000.0, 24001.0, 2.0),
            ("YM", 1.0, 45000.0, 45001.0, 5.0),
            ("MYM", 1.0, 45000.0, 45001.0, 0.5),
            ("6J", 1.0, 0.0066, 0.0066005, 6.25),
            ("QQQ", 100.0, 600.0, 601.0, 100.0),
        ] {
            let i = get(id);
            let pnl = i.pnl_micros(i.to_ticks(to) - i.to_ticks(from), i.to_steps(qty), to);
            assert_eq!(pnl, (want * 1e6) as i64, "{id}");
        }
        // One lot of USDJPY moving one yen earns 100,000 yen, worth 100,000 / 150 dollars.
        let yen = get("USDJPY");
        assert_eq!(yen.pnl_micros(1000, yen.to_steps(1.0), 150.0), 666_666_667);
    }

    #[test]
    fn table_is_consistent_and_unverified() {
        let all = built_in();
        assert_eq!(all.len(), 15);
        for i in &all {
            assert!(i.verified_at.is_none() && i.note.as_ref().unwrap().contains("Confirm"), "{}", i.id);
            assert_eq!(i.to_ticks(i.to_price(12_345)), 12_345, "{}", i.id);
            for n in &i.not_equivalent {
                let other = all.iter().find(|o| o.id == n.instrument_id).unwrap();
                assert_eq!(other.underlying, i.underlying);
                assert!(other.not_equivalent.iter().any(|m| m.instrument_id == i.id));
            }
        }
        assert!(get("USDJPY").not_equivalent[0].why.contains("other way round"));
        assert!(get("GC").not_equivalent.iter().any(|n| n.instrument_id == "MGC" && n.why.contains("10 times smaller")));
        assert_eq!(get("NAS100").not_equivalent.len(), 3);
    }

    #[test]
    fn names_resolve() {
        let all = built_in();
        for (q, n) in [("nasdaq", 4), ("NASDAQ 100", 4), ("gold", 3), ("Dow", 3), ("silver", 3), ("yen", 2)] {
            let m = resolve(&all, q);
            assert_eq!((m.status.as_str(), m.matches.len()), ("ambiguous", n), "{q}");
            assert!(m.explanation.contains("choose"));
        }
        for (q, id) in [
            ("XAUUSD", "XAUUSD"), ("xau/usd", "XAUUSD"), ("nq", "NQ"), ("SIL", "SIL"), ("us100", "NAS100"),
            ("XAUUSD.r", "XAUUSD"), ("XAUUSDm", "XAUUSD"), ("#US30", "US30"), ("US30.cash", "US30"), ("US100.cash", "NAS100"),
            ("USDJPY_ecn", "USDJPY"), ("#XAUUSDm", "XAUUSD"), ("NQ1!", "NQ"), ("GCZ26", "GC"), ("MNQH2027", "MNQ"), ("6JM7", "6J"),
        ] {
            let m = resolve(&all, q);
            assert_eq!((m.status.as_str(), m.matches.first().map(|i| i.id.as_str())), ("ok", Some(id)), "{q}");
        }
        assert!(resolve(&all, "XAUUSD.r").explanation.contains("broker"));
        for q in ["", "  ", "#", "EURUSD", "NQX", "é", "ßm", "XAUUSD EURUSD", "..", "SIm", "gold.r"] {
            let m = resolve(&all, q);
            assert!(m.status == "unknown" && m.matches.is_empty() && !m.explanation.is_empty(), "{q}: {}", m.status);
        }
    }
}
