//! Dates and times as calendars write them. Anything that can be read two ways is refused.
use traddy_domain::*;

/// Order of day and month in dates such as 03/14/2026, decided once for the whole file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    DayFirst,
    MonthFirst,
    /// No date in the file settles it.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stamp {
    pub date: Date,
    /// Time of day, when the text has one.
    pub time: Option<Ms>,
    /// Offset from UTC written in the text itself.
    pub offset: Option<Ms>,
}

fn slash_pair(cell: &str) -> Option<(u32, u32)> {
    let date = cell.split([' ', 'T']).next()?;
    let p: Vec<&str> = date.split(['/', '-']).collect();
    if p.len() != 3 || p[2].len() != 4 {
        return None;
    }
    Some((p[0].parse().ok()?, p[1].parse().ok()?))
}

pub fn detect_order<'a>(cells: impl Iterator<Item = &'a str>) -> Order {
    let (mut day_first, mut month_first) = (false, false);
    for (a, b) in cells.filter_map(slash_pair) {
        day_first |= a > 12;
        month_first |= b > 12;
    }
    match (day_first, month_first) {
        (true, false) => Order::DayFirst,
        (false, true) => Order::MonthFirst,
        _ => Order::Unknown,
    }
}

fn date_of(y: i32, m: u32, d: u32) -> Result<Date, String> {
    let date = Date { y, m, d };
    let real = (1970..=2100).contains(&y)
        && (1..=12).contains(&m)
        && (1..=31).contains(&d)
        && civil_from_days(days_from_civil(date)) == date;
    if real { Ok(date) } else { Err("The date does not exist or is out of range.".into()) }
}

fn month_name(word: &str) -> Option<u32> {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let head: String = word.to_lowercase().chars().take(3).collect();
    M.iter().position(|m| *m == head).map(|i| i as u32 + 1)
}

pub fn parse_date(text: &str, order: Order) -> Result<Date, String> {
    let s = text.trim();
    let unreadable = || format!("\"{}\" is not a date I can read.", s.chars().take(40).collect::<String>());
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        let n: u32 = s.parse().map_err(|_| unreadable())?;
        return date_of((n / 10_000) as i32, n / 100 % 100, n % 100);
    }
    let parts: Vec<&str> = s.split(['/', '-', '.', ' ', ',']).filter(|p| !p.is_empty()).collect();
    if let Some(month) = parts.iter().filter(|p| p.starts_with(char::is_alphabetic)).find_map(|p| month_name(p)) {
        let numbers: Vec<u32> = parts
            .iter()
            .filter(|p| p.starts_with(|c: char| c.is_ascii_digit()))
            .filter_map(|p| p.trim_end_matches(char::is_alphabetic).parse().ok())
            .collect();
        return match numbers[..] {
            [_] => Err(format!("\"{s}\" has no year.")),
            [a, b] if a >= 1000 => date_of(a as i32, month, b),
            [a, b] if b >= 1000 => date_of(b as i32, month, a),
            _ => Err(unreadable()),
        };
    }
    let numbers: Vec<u32> = parts.iter().map(|p| p.parse().map_err(|_| unreadable())).collect::<Result<_, _>>()?;
    match numbers[..] {
        [y, m, d] if parts[0].len() == 4 => date_of(y as i32, m, d),
        [a, b, y] if parts[2].len() == 4 => match order {
            // Dotted dates are written day first everywhere they are used.
            _ if s.contains('.') => date_of(y as i32, b, a),
            _ if a == b => date_of(y as i32, a, a),
            Order::DayFirst => date_of(y as i32, b, a),
            Order::MonthFirst => date_of(y as i32, a, b),
            Order::Unknown => Err(format!("\"{s}\" can be read as two different days.")),
        },
        _ => Err(unreadable()),
    }
}

/// Reads `8:30am`, `08:30`, `13:30:00.000Z`, `13:30+01:00`. Returns time of day and any written offset.
pub fn parse_time(text: &str) -> Result<(Ms, Option<Ms>), String> {
    let bad = || format!("\"{}\" is not a time I can read.", text.trim().chars().take(40).collect::<String>());
    let mut s = text.trim().to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace(' ', "");
    let mut offset = None;
    if let Some(r) = s.strip_suffix('z').or(s.strip_suffix("utc")).or(s.strip_suffix("gmt")) {
        offset = Some(0);
        s = r.to_string();
    } else if let Some(i) = s.rfind(['+', '-']).filter(|i| *i > 0) {
        let sign = if s[i..].starts_with('-') { -1 } else { 1 };
        let digits: String = s[i + 1..].replace(':', "");
        if !matches!(digits.len(), 2 | 4) || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let h: i64 = digits[..2].parse().map_err(|_| bad())?;
        let m: i64 = if digits.len() == 4 { digits[2..].parse().map_err(|_| bad())? } else { 0 };
        if h > 14 || m > 59 {
            return Err(bad());
        }
        offset = Some(sign * (h * HOUR + m * MINUTE));
        s.truncate(i);
        s = s.trim_end_matches("utc").trim_end_matches("gmt").to_string();
    }
    let half = if s.ends_with("am") { Some(0) } else if s.ends_with("pm") { Some(12) } else { None };
    if half.is_some() {
        s.truncate(s.len() - 2);
    }
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 || (parts.len() == 1 && half.is_none()) {
        return Err(bad());
    }
    let number = |p: &str| -> Result<i64, String> {
        let whole = p.split('.').next().unwrap_or("");
        let clean = p.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        if clean && (1..=2).contains(&whole.len()) { whole.parse().map_err(|_| bad()) } else { Err(bad()) }
    };
    let mut h = number(parts[0])?;
    let m = parts.get(1).map_or(Ok(0), |p| number(p))?;
    let sec = parts.get(2).map_or(Ok(0), |p| number(p))?;
    if let Some(add) = half {
        if !(1..=12).contains(&h) {
            return Err(bad());
        }
        h = h % 12 + add;
    }
    if h > 23 || m > 59 || sec > 59 {
        return Err(bad());
    }
    Ok((h * HOUR + m * MINUTE + sec * SECOND, offset))
}

/// A date cell that may also hold the time.
pub fn parse_stamp(text: &str, order: Order) -> Result<Stamp, String> {
    let s = text.trim();
    if matches!(s.len(), 10 | 13) && s.bytes().all(|b| b.is_ascii_digit()) {
        let n: i64 = s.parse().map_err(|_| "The timestamp is out of range.".to_string())?;
        let t = if s.len() == 10 { n * SECOND } else { n };
        let date = civil_from_days(t.div_euclid(DAY));
        date_of(date.y, date.m, date.d)?;
        return Ok(Stamp { date, time: Some(t.rem_euclid(DAY)), offset: Some(0) });
    }
    let Some(colon) = s.find(':') else {
        return Ok(Stamp { date: parse_date(s, order)?, time: None, offset: None });
    };
    // The time starts after the last blank or T before its first colon.
    let cut = s[..colon].rfind([' ', 'T']).ok_or_else(|| "A time without a date.".to_string())?;
    let (time, offset) = parse_time(&s[cut + 1..])?;
    Ok(Stamp { date: parse_date(&s[..cut], order)?, time: Some(time), offset })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let d = Date { y: 2026, m: 3, d: 14 };
        for s in ["2026-03-14", "2026/3/14", "20260314", "14.03.2026", "Mar 14, 2026", "Sat 14 March 2026", "March 14th 2026"] {
            assert_eq!(parse_date(s, Order::Unknown), Ok(d), "{s}");
        }
        assert_eq!(parse_date("03/14/2026", Order::MonthFirst), Ok(d));
        assert_eq!(parse_date("14/03/2026", Order::DayFirst), Ok(d));
        for s in ["03/04/2026", "Mar 14", "2026-02-30", "2026-13-01", "9999-01-01", "", "x", "1/2/26", "99999999999/1/2026"] {
            assert!(parse_date(s, Order::Unknown).is_err(), "{s}");
        }
    }

    #[test]
    fn times() {
        for (s, h, m) in [("8:30am", 8, 30), ("12:00am", 0, 0), ("12:15 PM", 12, 15), ("8 a.m.", 8, 0), ("23:59:59", 23, 59)] {
            let (t, o) = parse_time(s).unwrap();
            assert_eq!((t / MINUTE, o), (h * 60 + m, None), "{s}");
        }
        assert_eq!(parse_time("13:30:00.000Z"), Ok((13 * HOUR + 30 * MINUTE, Some(0))));
        assert_eq!(parse_time("13:30-05:00"), Ok((13 * HOUR + 30 * MINUTE, Some(-5 * HOUR))));
        for s in ["24:00", "13:00pm", "0:30am", "8", "8:3x", "", "8:60", "::", "+", "8:30+99", "\u{e9}:30"] {
            assert!(parse_time(s).is_err(), "{s}");
        }
    }

    #[test]
    fn stamps_and_order() {
        let s = parse_stamp("2026-03-06T13:30:00+01:00", Order::Unknown).unwrap();
        assert_eq!((s.time, s.offset), (Some(13 * HOUR + 30 * MINUTE), Some(HOUR)));
        assert_eq!(parse_stamp("Mar 6, 2026 8:30am", Order::Unknown).unwrap().time, Some(8 * HOUR + 30 * MINUTE));
        assert_eq!(parse_stamp("1772803800", Order::Unknown).unwrap().offset, Some(0));
        assert_eq!(detect_order(["03/04/2026", "03/14/2026"].into_iter()), Order::MonthFirst);
        assert_eq!(detect_order(["14/03/2026 08:00"].into_iter()), Order::DayFirst);
        assert_eq!(detect_order(["14/03/2026", "03/14/2026"].into_iter()), Order::Unknown);
    }
}
