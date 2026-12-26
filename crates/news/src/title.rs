//! Which event a title names. Providers spell the same release differently, so titles are compared by key.

/// Comparison form of a title: lower case, one spelling for common variants, no punctuation.
pub fn key(title: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for raw in title.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '/' || c == '&')) {
        match raw {
            "" => {}
            "m/m" | "mom" => words.push("mm".into()),
            "y/y" | "yoy" => words.push("yy".into()),
            "q/q" | "qoq" => words.push("qq".into()),
            "speaks" | "speak" | "testifies" | "testimony" | "speech" => words.push("speech".into()),
            _ => words.extend(raw.split('/').filter(|w| !w.is_empty()).map(String::from)),
        }
    }
    let mut k = format!(" {} ", words.join(" "));
    // Same release, different house style.
    for (from, to) in [
        (" non farm ", " nonfarm "),
        (" nonfarm employment change ", " nonfarm payrolls "),
        (" unemployment claims ", " initial jobless claims "),
        (" consumer price index ", " cpi "),
        (" inflation rate ", " cpi "),
        (" fomc member ", " fed "),
    ] {
        k = k.replace(from, to);
    }
    k.trim().to_string()
}

fn has(key: &str, phrase: &str) -> bool {
    format!(" {key} ").contains(&format!(" {phrase} "))
}

/// True when every word of `query` is in `title`. "Core" is never dropped silently: CPI and core CPI are
/// different numbers.
pub fn matches(query: &str, title: &str) -> bool {
    let (q, t) = (key(query), key(title));
    if q.is_empty() {
        return false;
    }
    q == t || (q.split(' ').all(|w| has(&t, w)) && has(&q, "core") == has(&t, "core"))
}

/// Whether a higher number is better for the economy. `None` means nobody should assume.
///
/// Inflation and interest rates come first: whether a high reading is "good" depends on the moment, so they
/// stay unknown even when another word in the title would match.
pub fn higher_is_better(title: &str) -> Option<bool> {
    const NEITHER: [&str; 12] = [
        "cpi", "ppi", "pce", "inflation", "price", "prices", "deflator", "earnings", "funds rate", "interest rate",
        "rate decision", "yield",
    ];
    const LOWER: [&str; 6] =
        ["unemployment rate", "jobless claims", "unemployment claims", "continuing claims", "claimant count", "job cuts"];
    const HIGHER: [&str; 23] = [
        "pmi", "ism manufacturing", "ism services", "retail sales", "payrolls", "payroll", "employment change",
        "employment rate", "manufacturing index", "empire state", "gdp", "durable goods", "industrial production",
        "consumer confidence", "consumer sentiment", "job openings", "jolts", "housing starts", "building permits",
        "new home sales", "existing home sales", "budget balance", "trade balance",
    ];
    let k = key(title);
    let any = |list: &[&str]| list.iter().any(|p| has(&k, p));
    if any(&NEITHER) {
        None
    } else if any(&LOWER) {
        Some(false)
    } else if any(&HIGHER) {
        Some(true)
    } else {
        None
    }
}

/// The report a number is published in. Numbers from one report come out together and cannot be told apart in
/// the price, so they do not count as overlapping each other.
fn report(title: &str) -> Option<&'static str> {
    const REPORTS: [(&str, &[&str]); 9] = [
        ("employment report", &["nonfarm payrolls", "unemployment rate", "hourly earnings", "participation rate"]),
        ("jobless claims", &["jobless claims", "continuing claims"]),
        ("cpi", &["cpi"]),
        ("ppi", &["ppi"]),
        ("retail sales", &["retail sales"]),
        ("fed decision", &["fomc statement", "federal funds rate", "fomc economic projections", "fed interest rate decision"]),
        ("ism manufacturing", &["ism manufacturing"]),
        ("ism services", &["ism services"]),
        ("gdp", &["gdp"]),
    ];
    let k = key(title);
    REPORTS.iter().find(|(_, ps)| ps.iter().any(|p| has(&k, p))).map(|(r, _)| *r)
}

pub fn same_report(a: &str, b: &str) -> bool {
    key(a) == key(b) || report(a).is_some_and(|r| report(b) == Some(r))
}

pub fn is_speech(title: &str) -> bool {
    let k = key(title);
    ["speech", "speeches", "speaker", "speakers", "press conference", "remarks", "hearing"].iter().any(|p| has(&k, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_meet_and_core_stays_apart() {
        assert_eq!(key("CPI m/m"), key("Consumer Price Index MoM"));
        assert_eq!(key("Non-Farm Employment Change"), key("Nonfarm Payrolls"));
        assert!(matches("CPI", "CPI y/y"));
        assert!(!matches("CPI m/m", "Core CPI m/m"));
        assert!(!matches("CPI m/m", "CPI y/y"));
        assert!(!matches("", "CPI"));
        assert!(matches("Fed Doe Speech", "FOMC Member Doe Speaks"));
    }

    #[test]
    fn direction_is_known_only_where_it_is_plain() {
        assert_eq!(higher_is_better("Unemployment Rate"), Some(false));
        assert_eq!(higher_is_better("Employment Rate"), Some(true));
        assert_eq!(higher_is_better("Initial Jobless Claims"), Some(false));
        assert_eq!(higher_is_better("ISM Manufacturing PMI"), Some(true));
        assert_eq!(higher_is_better("ISM Manufacturing Prices"), None);
        assert_eq!(higher_is_better("GDP Price Index"), None);
        assert_eq!(higher_is_better("CPI m/m"), None);
        assert_eq!(higher_is_better("Widget Shipments"), None);
    }

    #[test]
    fn reports_group_what_is_published_together() {
        assert!(same_report("Nonfarm Payrolls", "Unemployment Rate"));
        assert!(same_report("CPI m/m", "Core CPI y/y"));
        assert!(!same_report("CPI m/m", "Retail Sales m/m"));
        assert!(!same_report("Something", "Else"));
        assert!(is_speech("Fed Chair Example Speaks") && !is_speech("CPI m/m"));
    }
}
