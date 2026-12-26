//! Numbers as calendars print them: 3.2%, 250K, -1.1B.

pub struct Value {
    pub number: f64,
    pub unit: Option<String>,
}

/// `Ok(None)` for an empty cell, `Err` with a sentence for one that holds something unreadable.
pub fn parse(cell: &str) -> Result<Option<Value>, String> {
    let s: String = cell.trim().replace(['\u{2212}', '\u{2013}'], "-").replace([' ', '\u{a0}'], "");
    if matches!(s.to_lowercase().as_str(), "" | "-" | "--" | "\u{2014}" | "n/a" | "na" | "null" | "none" | "tba") {
        return Ok(None);
    }
    let bad = || format!("\"{}\" is not a number I can read.", cell.trim().chars().take(40).collect::<String>());
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, s.strip_prefix('+').unwrap_or(&s)),
    };
    let rest = rest.trim_start_matches(['$', '\u{20ac}', '\u{a3}', '\u{a5}']);
    let (sign, rest) = match rest.strip_prefix('-') {
        Some(r) if sign > 0.0 => (-1.0, r),
        _ => (sign, rest),
    };
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
    let (digits, suffix) = rest.split_at(end);
    let unit = match suffix.to_lowercase().as_str() {
        "" => None,
        "%" => Some("%"),
        "k" => Some("K"),
        "m" | "mln" => Some("M"),
        "b" | "bn" | "bln" => Some("B"),
        "t" | "tn" | "trln" => Some("T"),
        _ => return Err(bad()),
    };
    let number: f64 = plain(digits).and_then(|d| d.parse().ok()).ok_or_else(bad)?;
    if !number.is_finite() || !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return Err(bad());
    }
    Ok(Some(Value { number: sign * number, unit: unit.map(String::from) }))
}

/// Removes thousands separators and turns a decimal comma into a point.
fn plain(d: &str) -> Option<String> {
    let commas = d.matches(',').count();
    if commas == 0 {
        return Some(d.to_string());
    }
    let grouped = d.split('.').next().unwrap_or("").split(',').skip(1).all(|g| g.len() == 3);
    if grouped && !d.split('.').nth(1).is_some_and(|f| f.contains(',')) && !d.starts_with("0,") {
        return Some(d.replace(',', ""));
    }
    if commas == 1 && !d.contains('.') { Some(d.replace(',', ".")) } else { None }
}

fn scale(unit: Option<&str>) -> (&str, f64) {
    match unit {
        None => ("", 1.0),
        Some("K") => ("", 1e3),
        Some("M") => ("", 1e6),
        Some("B") => ("", 1e9),
        Some("T") => ("", 1e12),
        Some(u) => (u, 1.0),
    }
}

/// The same quantity in another unit, or `None` when the units measure different things.
pub fn convert(x: f64, from: Option<&str>, to: Option<&str>) -> Option<f64> {
    if from == to {
        return Some(x);
    }
    let ((df, sf), (dt, st)) = (scale(from), scale(to));
    // Zero is zero in any unit; some files print a bare 0 next to percentages.
    if x == 0.0 { Some(0.0) } else { (df == dt).then_some(x * sf / st) }
}

/// Size in units of one, so 950K and 1.02M can be compared across releases.
pub fn absolute(x: f64, unit: Option<&str>) -> f64 {
    x * scale(unit).1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_common_forms() {
        for (s, n, u) in [
            ("3.2%", 3.2, Some("%")),
            ("250K", 250.0, Some("K")),
            ("-1.1B", -1.1, Some("B")),
            ("\u{2212}0.3%", -0.3, Some("%")),
            ("1,234", 1234.0, None),
            ("3,2 %", 3.2, Some("%")),
            ("0,125", 0.125, None),
            ("$-1.5T", -1.5, Some("T")),
            ("-$70.2B", -70.2, Some("B")),
            ("+51.2", 51.2, None),
        ] {
            let v = parse(s).unwrap().unwrap();
            assert!((v.number - n).abs() < 1e-12 && v.unit.as_deref() == u, "{s}");
        }
        for s in ["", " ", "-", "N/A"] {
            assert!(parse(s).unwrap().is_none(), "{s}");
        }
    }

    #[test]
    fn refuses_what_is_not_one_number() {
        for s in ["nan", "inf", "5-0-4", "2.12|2.5", "abc", "1.2.3", "3.50%-3.75%", "1e400", "%", "<0.1%", "1,2,3", "1,23.4"] {
            assert!(parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn units_convert_only_within_a_kind() {
        assert_eq!(convert(1.02, Some("M"), Some("K")), Some(1020.0));
        assert_eq!(convert(1.0, Some("%"), Some("K")), None);
        assert_eq!(convert(0.0, None, Some("%")), Some(0.0));
    }
}
