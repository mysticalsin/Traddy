//! Single cells: splitting a line, numbers in either decimal style, and the many ways to write a time.
use traddy_domain::*;

/// Cuts a line at the delimiter, respecting quotes. Outer quotes are removed.
pub fn split<'a>(line: &'a str, delim: u8, out: &mut Vec<&'a str>) {
    out.clear();
    let mut start = 0;
    let mut quoted = false;
    // The delimiter and the quote are ASCII, so cutting there never splits a character.
    for (i, b) in line.bytes().enumerate() {
        if b == b'"' {
            quoted = !quoted;
        } else if b == delim && !quoted {
            out.push(unquote(&line[start..i]));
            start = i + 1;
        }
    }
    out.push(unquote(&line[start..]));
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    t.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(t)
}

/// A finite number. A comma is a decimal mark unless the file is comma-separated; when both marks appear the
/// last one is the decimal mark and the other separates thousands.
pub fn parse_number(s: &str, delim: u8) -> Option<f64> {
    if !s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'-' | b'+' | b'e' | b'E')) {
        return None;
    }
    let value = match (s.rfind(','), s.rfind('.')) {
        (None, _) => s.parse::<f64>(),
        (Some(c), Some(d)) if c < d => s.replace(',', "").parse(),
        (Some(_), Some(_)) => s.replace('.', "").replace(',', ".").parse(),
        // "4,000" inside quotes of a comma-separated file could mean four or four thousand. Do not guess.
        (Some(_), None) if delim == b',' => return None,
        (Some(_), None) => s.replace(',', ".").parse(),
    };
    value.ok().filter(|v| v.is_finite())
}

/// Digits after the decimal mark.
pub fn decimals(s: &str) -> u8 {
    s.rfind(['.', ',']).map_or(0, |i| (s.len() - i - 1).min(12) as u8)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stamp {
    /// Written with an offset, or as a count since 1970.
    Instant(Ms),
    /// Wall clock of an unstated zone, as if it were UTC.
    Local(Ms),
}

/// Reads digits into a number and returns the rest.
fn digits(s: &[u8]) -> (i64, usize) {
    let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
    (s[..n].iter().take(18).fold(0, |a, b| a * 10 + i64::from(b - b'0')), n)
}

/// `date` may already hold the time of day. `day_first` settles 03/04/2024.
pub fn parse_time(date: &str, time: Option<&str>, day_first: bool) -> Option<Stamp> {
    let d = date.as_bytes();
    let (a, n) = digits(d);
    if n == d.len() && time.is_none() && n >= 9 && n != 14 {
        let ms = match n {
            9..=11 => a * 1000,
            12 | 13 => a,
            16 => a / 1000,
            _ => return None,
        };
        return in_range(ms).then_some(Stamp::Instant(ms));
    }
    let (day, used) = parse_date(d, day_first)?;
    let rest = &d[used..];
    match time {
        Some(t) => rest.is_empty().then(|| clock(t.as_bytes(), day))?,
        None if rest.is_empty() => finish(day, 0, None),
        None => match rest[0] {
            b'T' | b' ' | b't' | b'_' => clock(rest[1..].trim_ascii(), day),
            b'0'..=b'9' if n == 14 => clock(rest, day),
            _ => None,
        },
    }
}

fn in_range(ms: Ms) -> bool {
    (0..=crate::calendar::LAST_MS).contains(&ms)
}

fn parse_date(d: &[u8], day_first: bool) -> Option<(i64, usize)> {
    let (a, n) = digits(d);
    let (y, m, day, used) = if n == 8 || n == 14 {
        let (x, _) = digits(&d[..8]);
        (x / 10_000, x / 100 % 100, x % 100, 8)
    } else {
        let sep = *d.get(n)?;
        if !matches!(sep, b'.' | b'-' | b'/') {
            return None;
        }
        let (b, nb) = digits(&d[n + 1..]);
        let at = n + 1 + nb;
        if d.get(at) != Some(&sep) {
            return None;
        }
        let (c, nc) = digits(&d[at + 1..]);
        let used = at + 1 + nc;
        match (n, nb, nc) {
            (4, 1..=2, 1..=2) => (a, b, c, used),
            // 02.01.2024 is always day first; with slashes it depends on the file.
            (1..=2, 1..=2, 4) if sep != b'/' || day_first => (c, b, a, used),
            (1..=2, 1..=2, 4) => (c, a, b, used),
            _ => return None,
        }
    };
    if !(1970..=2199).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let date = Date { y: y as i32, m: m as u32, d: day as u32 };
    let days = days_from_civil(date);
    // Refuses 31 February instead of turning it into March.
    (civil_from_days(days) == date).then_some((days, used))
}

/// `hh:mm[:ss[.fff]]` or `hhmm[ss]`, with an optional `Z`, `+02:00`, `+0200` or `+02` behind it.
fn clock(s: &[u8], day: i64) -> Option<Stamp> {
    let (a, n) = digits(s);
    let (h, m, sec, mut at) = if n == 4 || n == 6 {
        if n == 4 { (a / 100, a % 100, 0, n) } else { (a / 10_000, a / 100 % 100, a % 100, n) }
    } else {
        if !(1..=2).contains(&n) || s.get(n) != Some(&b':') {
            return None;
        }
        let (m, nm) = digits(&s[n + 1..]);
        let mut at = n + 1 + nm;
        let mut sec = 0;
        if nm != 2 {
            return None;
        }
        if s.get(at) == Some(&b':') {
            let (x, nx) = digits(&s[at + 1..]);
            if nx != 2 {
                return None;
            }
            (sec, at) = (x, at + 3);
        }
        (a, m, sec, at)
    };
    if s.get(at) == Some(&b'.') {
        // Fractions of a second never matter for a bar.
        at += 1 + digits(&s[at + 1..]).1;
    }
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let of_day = h * HOUR + m * MINUTE + sec * SECOND;
    let zone = s[at..].trim_ascii();
    let offset = match zone {
        [] => None,
        b"Z" | b"z" | b"UTC" | b"GMT" => Some(0),
        [sign @ (b'+' | b'-'), z @ ..] => {
            let (x, nx) = digits(z);
            let minutes = match (nx, z.get(nx)) {
                (2, None) => x * 60,
                (4, None) => x / 100 * 60 + x % 100,
                (2, Some(b':')) if z.len() == 5 => x * 60 + digits(&z[3..]).0,
                _ => return None,
            };
            if minutes > 14 * 60 {
                return None;
            }
            Some(if *sign == b'-' { -minutes } else { minutes })
        }
        _ => return None,
    };
    finish(day, of_day, offset)
}

fn finish(day: i64, of_day: Ms, offset_min: Option<i64>) -> Option<Stamp> {
    let local = day * DAY + of_day;
    Some(match offset_min {
        Some(o) => Stamp::Instant(local - o * MINUTE),
        None => Stamp::Local(local),
    })
}

/// Turns wall-clock times into instants. Remembers the offset of the current day, because working out
/// daylight saving for every row would dominate the import time.
pub struct LocalClock {
    zone: Zone,
    fixed: Option<Ms>,
    day: i64,
    /// Offset valid for all of `day`, unless the clocks change around it.
    shift: Option<Ms>,
}

impl LocalClock {
    pub fn new(zone: Zone, offset_min: Option<i32>) -> Self {
        Self { zone, fixed: offset_min.map(|m| m as Ms * MINUTE), day: i64::MIN, shift: None }
    }

    pub fn instant(&mut self, s: Stamp) -> Ms {
        let local = match s {
            Stamp::Instant(t) => return t,
            Stamp::Local(l) => l,
        };
        if let Some(f) = self.fixed {
            return local - f;
        }
        let day = local.div_euclid(DAY);
        if day != self.day {
            self.day = day;
            // `from_local` looks 12 hours either way; the same offset a day around means no change is near.
            let (a, b) = (self.zone.offset((day - 1) * DAY), self.zone.offset((day + 2) * DAY));
            self.shift = (a == b).then_some(a);
        }
        self.shift.map_or_else(|| self.zone.from_local(local), |s| local - s)
    }
}
