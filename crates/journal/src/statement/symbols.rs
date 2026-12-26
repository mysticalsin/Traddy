//! Finds the instrument behind a broker's symbol. The registry does the matching, so an import and the search box
//! agree on what a name means.
use traddy_domain::*;
use traddy_market::registry;

/// "OANDA:XAUUSD" names the venue first.
pub fn resolve(instruments: &[Instrument], symbol: &str) -> InstrumentMatch {
    registry::resolve(instruments, symbol.rsplit(':').next().unwrap_or(symbol))
}

/// The one instrument a file name mentions, for exports that leave the symbol out of the table.
pub fn from_file_name(instruments: &[Instrument], file_name: &str) -> Option<Instrument> {
    let mut found: Vec<Instrument> = Vec::new();
    let stem = file_name.strip_suffix(".csv").unwrap_or(file_name);
    for token in stem.split(['_', ' ', ',', '(', ')', '[', ']', '/', '\\']) {
        // Short tokens such as "SI" in a strategy's name prove too little, unless a venue stands before them.
        if token.chars().filter(|c| c.is_alphanumeric()).count() < 4 && !token.contains(':') {
            continue;
        }
        let m = resolve(instruments, token);
        if m.status == "ok" && m.matches.iter().all(|i| !found.iter().any(|f| f.id == i.id)) {
            found.extend(m.matches);
        }
    }
    if found.len() == 1 { found.pop() } else { None }
}
