//! Reads one cell at a time: numbers as different programs print them, and wall-clock times.
use traddy_domain::*;

/// Upper bound for any amount in a statement. Keeps micros inside 64 bits with room for sums.
const MAX_ABS: f64 = 1e11;

fn digits_only(cell: &str) -> String {
    // Spaces (also the non-breaking and narrow kinds) and apostrophes only ever group digits.
    cell.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}' | '\'' | '$' | '€' | '£' | '+'))
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect()
}

/// True when this cell can only be read with a decimal comma: "2650,5", "1.234,56". "1,234" could be either and
/// proves nothing.
pub fn proves_decimal_comma(cell: &str) -> bool {
    let s = digits_only(cell);
    let s = s.trim_start_matches('-');
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') || s.matches(',').count() != 1 {
        return false;
    }
    let comma = s.find(',').unwrap_or(0);
    let after = s.len() - comma - 1;
    match s.rfind('.') {
        Some(dot) => dot < comma,
        None => after != 3 && after > 0,
    }
}

/// `Ok(None)` for an empty cell. `Err` for something that is not a number.
pub fn number(cell: &str, decimal_comma: bool) -> Result<Option<f64>, ()> {
    let s = digits_only(cell);
    if s.is_empty() || matches!(s.as_str(), "-" | "--" | "n/a" | "N/A" | "NA") {
        return Ok(None);
    }
    let (s, negative) = match s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        Some(inner) => (inner.to_string(), true),
        None => (s, false),
    };
    let plain = if decimal_comma {
        // With decimal commas a dot groups thousands, except when it cannot ("2650.5").
        let grouped = s.contains(',') || s.rsplit_once('.').is_some_and(|(_, t)| t.len() == 3);
        if grouped { s.replace('.', "").replace(',', ".") } else { s }
    } else {
        s.replace(',', "")
    };
    if !plain.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E')) {
        return Err(());
    }
    match plain.parse::<f64>() {
        Ok(v) if v.is_finite() && v.abs() <= MAX_ABS => Ok(Some(if negative { -v } else { v })),
        _ => Err(()),
    }
}

/// Order of day and month in dates such as 03/04/2026.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    DayFirst,
    MonthFirst,
    /// Every such date in the file reads both ways.
    Unclear,
}

fn date_parts(cell: &str) -> Vec<&str> {
    let date = cell.trim().split([' ', 'T', ',']).next().unwrap_or("");
    date.split(['.', '-', '/']).collect()
}

/// Looks at every date in the file, because one 25/03 settles how 03/04 must be read.
pub fn date_order<'a>(cells: impl Iterator<Item = &'a str>) -> DateOrder {
    let (mut day, mut month) = (false, false);
    for c in cells {
        if let [a, b, y] = date_parts(c)[..]
            && y.len() == 4
            && let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>())
        {
            day |= a > 12 && b <= 12;
            month |= b > 12 && a <= 12;
        }
    }
    match (day, month) {
        (true, false) => DateOrder::DayFirst,
        (false, true) => DateOrder::MonthFirst,
        _ => DateOrder::Unclear,
    }
}

/// Clock the statement was written on.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub zone: Zone,
    pub offset_min: Option<i32>,
    pub order: DateOrder,
}

impl Clock {
    /// Reads `2026.03.09 13:30:05`, `2026-03-09T13:30Z`, `09/03/2026 13:30`, or epoch seconds or milliseconds.
    /// A time that carries its own offset keeps it.
    pub fn instant(&self, cell: &str) -> Result<Ms, String> {
        let s = cell.trim();
        let bad = || "The time could not be read. Use a form such as 2026-03-09 13:30.".to_string();
        if s.len() >= 10 && s.len() <= 13 && s.chars().all(|c| c.is_ascii_digit()) {
            let v: i64 = s.parse().map_err(|_| bad())?;
            return Ok(if s.len() == 13 { v } else { v * SECOND });
        }
        let parts = date_parts(s);
        let [a, b, c] = parts[..] else { return Err(bad()) };
        let n = |x: &str| x.parse::<u32>().map_err(|_| bad());
        let (y, m, d) = if a.len() == 4 {
            (n(a)?, n(b)?, n(c)?)
        } else if c.len() == 4 {
            match self.order {
                DateOrder::DayFirst => (n(c)?, n(b)?, n(a)?),
                DateOrder::MonthFirst => (n(c)?, n(a)?, n(b)?),
                DateOrder::Unclear if n(a)? == n(b)? => (n(c)?, n(a)?, n(b)?),
                DateOrder::Unclear => {
                    return Err("The date can be read as day first or month first. Write dates as year-month-day.".into());
                }
            }
        } else {
            return Err(bad());
        };
        let date = Date { y: y as i32, m, d };
        if !(1990..=2100).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) || civil_from_days(days_from_civil(date)) != date {
            return Err("The date does not exist. Check the day and the month.".into());
        }
        let rest = s[a.len() + b.len() + c.len() + 2..].trim_start_matches(['T', ',', ' ']);
        let (clock, offset) = split_offset(rest.trim()).ok_or_else(bad)?;
        let local = days_from_civil(date) * DAY + time_of_day(clock).ok_or_else(bad)?;
        Ok(match offset.or(self.offset_min.map(|m| m as i64 * MINUTE)) {
            Some(o) => local - o,
            None => self.zone.from_local(local),
        })
    }
}

/// Splits `13:30+02:00` into the clock part and the offset.
fn split_offset(s: &str) -> Option<(&str, Option<Ms>)> {
    if let Some(x) = s.strip_suffix(['Z', 'z']) {
        return Some((x.trim(), Some(0)));
    }
    let Some(at) = s.rfind(['+', '-']) else { return Some((s, None)) };
    let sign = if s[at..].starts_with('-') { -1 } else { 1 };
    let digits: String = s[at + 1..].chars().filter(|c| *c != ':').collect();
    if !matches!(digits.len(), 2 | 4) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let h: i64 = digits[..2].parse().ok()?;
    let m: i64 = if digits.len() == 4 { digits[2..].parse().ok()? } else { 0 };
    (h <= 14 && m < 60).then_some((s[..at].trim(), Some(sign * (h * HOUR + m * MINUTE))))
}

fn time_of_day(s: &str) -> Option<Ms> {
    if s.is_empty() {
        return Some(0);
    }
    let upper = s.to_ascii_uppercase();
    let (body, half) = match (upper.strip_suffix("AM"), upper.strip_suffix("PM")) {
        (Some(b), _) => (b.trim(), Some(0)),
        (_, Some(b)) => (b.trim(), Some(12)),
        _ => (upper.as_str(), None),
    };
    let mut it = body.split(':');
    let mut h: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let sec: f64 = it.next().map_or(Some(0.0), |x| x.parse().ok())?;
    if let Some(add) = half {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + add;
    }
    (it.next().is_none() && (0..24).contains(&h) && (0..60).contains(&m) && (0.0..60.0).contains(&sec))
        .then(|| h * HOUR + m * MINUTE + (sec * 1000.0).round() as Ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC: Clock = Clock { zone: Zone::Utc, offset_min: None, order: DateOrder::Unclear };

    #[test]
    fn numbers_with_any_grouping() {
        for (cell, comma, want) in [
            ("1 234.56", false, 1234.56),
            ("-1\u{a0}234\u{202f}567.5", false, -1_234_567.5),
            ("1,234.56", false, 1234.56),
            ("1,234", false, 1234.0),
            ("1.234,56", true, 1234.56),
            ("2650,5", true, 2650.5),
            ("1.234", true, 1234.0),
            ("2650.55", true, 2650.55),
            ("(12.5)", false, -12.5),
            ("\u{2212}3", false, -3.0),
            ("$1,000", false, 1000.0),
        ] {
            assert_eq!(number(cell, comma), Ok(Some(want)), "{cell}");
        }
        assert_eq!(number(" ", false), Ok(None));
        for bad in ["abc", "1e400", "NaN", "inf", "1.2.3", "12-3", "9999999999999"] {
            assert_eq!(number(bad, false), Err(()), "{bad}");
        }
        assert!(proves_decimal_comma("2650,5") && proves_decimal_comma("1.234,567"));
        assert!(!proves_decimal_comma("1,234") && !proves_decimal_comma("1,234.5") && !proves_decimal_comma("gold, spot"));
    }

    #[test]
    fn times_in_every_form() {
        let want = utc(2026, 3, 9, 13, 30);
        for s in ["2026.03.09 13:30:00", "2026-03-09 13:30", "2026-03-09T13:30Z", "2026-03-09T15:30:00+02:00", "2026/03/09 1:30 PM", "1773063000", "1773063000000"] {
            assert_eq!(UTC.instant(s), Ok(want), "{s}");
        }
        for s in ["", "x", "2026.13.01 00:00", "2026-02-30 10:00", "2026-03-09 25:00", "2026-03-09 13:3x", "03/04/2026 10:00", "é026-03-09", "2026-03-09 10:00+é"] {
            assert!(UTC.instant(s).is_err(), "{s}");
        }
        assert_eq!(date_order(["03/04/2026", "25/03/2026"].into_iter()), DateOrder::DayFirst);
        assert_eq!(date_order(["03/25/2026"].into_iter()), DateOrder::MonthFirst);
        assert_eq!(date_order(["25/03/2026", "03/25/2026"].into_iter()), DateOrder::Unclear);
    }

    #[test]
    fn server_time_follows_daylight_saving() {
        let c = Clock { zone: Zone::BrokerNyClose, ..UTC };
        // The week before the change the server is two hours ahead of UTC, the week after three.
        assert_eq!(c.instant("2026.03.06 15:30"), Ok(utc(2026, 3, 6, 13, 30)));
        assert_eq!(c.instant("2026.03.09 15:30"), Ok(utc(2026, 3, 9, 12, 30)));
        assert_eq!(Clock { offset_min: Some(60), ..c }.instant("2026.03.09 15:30"), Ok(utc(2026, 3, 9, 14, 30)));
    }
}
