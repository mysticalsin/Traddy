//! An invented release calendar for practice on generated markets. Names are public and generic; values are
//! random and mean nothing.
use crate::{ledger, title};
use traddy_domain::*;

enum Day {
    /// Every week on this weekday (0 is Sunday).
    Weekly(u32),
    /// The n-th working day of the month.
    Working(u32),
    FirstFriday,
    /// This day of the month, or the next working day.
    Date(u32),
    /// Third Wednesday of the eight decision months.
    Decision,
}

struct Kind {
    title: &'static str,
    impact: Impact,
    day: Day,
    /// Minutes after midnight in New York. 08:30 and 10:00 are when generated markets get their shocks.
    minute: i64,
    /// Typical level, spread between releases, spread around the forecast, unit. `None` for statements.
    values: Option<(f64, f64, f64, &'static str)>,
}

const fn kind(title: &'static str, impact: Impact, day: Day, minute: i64, values: Option<(f64, f64, f64, &'static str)>) -> Kind {
    Kind { title, impact, day, minute, values }
}

const KINDS: [Kind; 16] = [
    kind("Initial Jobless Claims", Impact::Medium, Day::Weekly(4), 510, Some((225.0, 12.0, 7.0, "K"))),
    kind("Nonfarm Payrolls", Impact::High, Day::FirstFriday, 510, Some((165.0, 60.0, 45.0, "K"))),
    kind("Unemployment Rate", Impact::High, Day::FirstFriday, 510, Some((4.2, 0.15, 0.1, "%"))),
    kind("Average Hourly Earnings m/m", Impact::High, Day::FirstFriday, 510, Some((0.3, 0.1, 0.1, "%"))),
    kind("CPI m/m", Impact::High, Day::Date(12), 510, Some((0.3, 0.12, 0.1, "%"))),
    kind("CPI y/y", Impact::High, Day::Date(12), 510, Some((2.9, 0.2, 0.1, "%"))),
    kind("Core CPI m/m", Impact::High, Day::Date(12), 510, Some((0.3, 0.08, 0.08, "%"))),
    kind("PPI m/m", Impact::Medium, Day::Date(14), 510, Some((0.2, 0.2, 0.15, "%"))),
    kind("Retail Sales m/m", Impact::High, Day::Date(16), 510, Some((0.3, 0.5, 0.35, "%"))),
    kind("Empire State Manufacturing Index", Impact::Medium, Day::Date(15), 510, Some((-1.0, 9.0, 7.0, ""))),
    kind("ISM Manufacturing PMI", Impact::High, Day::Working(1), 600, Some((49.5, 1.3, 0.8, ""))),
    kind("ISM Services PMI", Impact::High, Day::Working(3), 600, Some((52.5, 1.4, 0.9, ""))),
    kind("JOLTS Job Openings", Impact::Medium, Day::Working(5), 600, Some((8.1, 0.3, 0.2, "M"))),
    kind("Consumer Confidence", Impact::Medium, Day::Date(25), 600, Some((101.0, 4.0, 3.0, ""))),
    kind("Federal Funds Rate", Impact::High, Day::Decision, 840, Some((4.25, 0.0, 0.0, "%"))),
    kind("FOMC Statement", Impact::High, Day::Decision, 840, None),
];

fn working(days: i64) -> bool {
    let d = civil_from_days(days);
    (1..=5).contains(&weekday(days)) && !matches!((d.m, d.d), (1, 1) | (7, 4) | (12, 25))
}

fn next_working(mut days: i64) -> i64 {
    while !working(days) {
        days += 1;
    }
    days
}

/// Release day in the month that starts on `first`.
fn monthly(day: &Day, first: i64) -> Option<i64> {
    match day {
        Day::Weekly(_) => None,
        Day::Working(n) => {
            let mut d = next_working(first);
            for _ in 1..*n {
                d = next_working(d + 1);
            }
            Some(d)
        }
        Day::FirstFriday => Some(next_working(first + (5 - weekday(first) as i64).rem_euclid(7))),
        Day::Date(n) => Some(next_working(first + *n as i64 - 1)),
        Day::Decision => {
            let month = civil_from_days(first).m;
            [1, 3, 5, 6, 7, 9, 11, 12].contains(&month).then(|| first + (3 - weekday(first) as i64).rem_euclid(7) + 14)
        }
    }
}

/// Result and forecast of the n-th release. They depend on the release alone, so two overlapping calendars with
/// one seed agree, and "previous" is exactly what was published before.
fn values(k: usize, n: i64, seed: u64, spec: (f64, f64, f64, &str)) -> (f64, f64) {
    let (level, spread, miss, unit) = spec;
    let mut r = Rng::new(seed ^ ((k as u64 + 1) << 48) ^ (n as u64).wrapping_mul(0x9E37_79B9));
    let scale = match (KINDS[k].title, unit) {
        ("Federal Funds Rate", _) => 100.0,
        (_, "K") => 1.0,
        _ => 10.0,
    };
    let round = |x: f64| (x * scale).round() / scale;
    let actual = level + spread * r.normal();
    (round(actual), round(actual - miss * r.normal()))
}

pub fn generate(from: Ms, to: Ms, seed: u64) -> Vec<NewsEvent> {
    // The range calendars and time zones are defined for; also keeps absurd requests finite.
    let (from, to) = (from.max(utc(1980, 1, 1, 0, 0)), to.min(utc(2100, 1, 1, 0, 0)));
    let mut out = Vec::new();
    if from > to {
        return out;
    }
    let (first, last) = (from.div_euclid(DAY) - 1, to.div_euclid(DAY) + 1);
    let mut add = |k: usize, n: i64, days: i64| {
        let kind = &KINDS[k];
        let at = Zone::NewYork.from_local(days * DAY + kind.minute * MINUTE);
        if !(from..=to).contains(&at) {
            return;
        }
        let now = kind.values.map(|v| values(k, n, seed, v));
        let before = kind.values.map(|v| values(k, n - 1, seed, v).0);
        out.push(NewsEvent {
            id: ledger::event_id(kind.title, "USD", at, Provenance::Synthetic),
            at,
            currency: "USD".into(),
            title: kind.title.into(),
            impact: kind.impact,
            actual: now.map(|v| v.0),
            forecast: now.map(|v| v.1),
            previous: before,
            unit: kind.values.map(|v| v.3.to_string()).filter(|u| !u.is_empty()),
            provider_color: None,
            surprise: Surprise::Unknown,
            surprise_z: None,
            is_speech: title::is_speech(kind.title),
            source: "Synthetic calendar (invented values)".into(),
            source_url: None,
            provenance: Provenance::Synthetic,
            revisions: vec![],
        });
    };
    let start = civil_from_days(first);
    for (k, kind) in KINDS.iter().enumerate() {
        if let Day::Weekly(wd) = kind.day {
            let mut d = first + (wd as i64 - weekday(first) as i64).rem_euclid(7);
            while d <= last {
                add(k, d.div_euclid(7), if working(d) { d } else { d - 1 });
                d += 7;
            }
            continue;
        }
        let (mut y, mut m) = (start.y, start.m);
        loop {
            let month = days_from_civil(Date { y, m, d: 1 });
            if month > last {
                break;
            }
            if let Some(d) = monthly(&kind.day, month) {
                add(k, y as i64 * 12 + m as i64, d);
            }
            (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        }
    }
    out.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    crate::surprise::score(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn schedule_follows_the_new_york_clock_all_year() {
        let e = generate(utc(2026, 1, 1, 0, 0), utc(2026, 12, 31, 23, 0), 7);
        assert!(e.len() > 150 && e.windows(2).all(|w| w[0].at <= w[1].at));
        assert_eq!(e.iter().map(|e| &e.id).collect::<HashSet<_>>().len(), e.len());
        for x in &e {
            let local = Zone::NewYork.to_local(x.at);
            assert!([510, 600, 840].contains(&(local.rem_euclid(DAY) / MINUTE)) && working(local.div_euclid(DAY)), "{x:?}");
            assert_eq!(x.provenance, Provenance::Synthetic);
        }
        let payrolls: Vec<Ms> = e.iter().filter(|e| e.title == "Nonfarm Payrolls").map(|e| e.at).collect();
        assert_eq!(payrolls.len(), 12);
        assert!(payrolls.contains(&utc(2026, 3, 6, 13, 30)) && payrolls.contains(&utc(2026, 4, 3, 12, 30)));
        assert_eq!(e.iter().filter(|e| e.title == "FOMC Statement").count(), 8);
    }

    #[test]
    fn same_seed_same_calendar_whatever_the_range() {
        let (a, b) = (utc(2026, 2, 1, 0, 0), utc(2026, 6, 1, 0, 0));
        assert_eq!(generate(a, b, 1), generate(a, b, 1));
        assert_ne!(generate(a, b, 1), generate(a, b, 2));
        let wide = generate(utc(2026, 1, 1, 0, 0), b, 1);
        for e in generate(a, b, 1) {
            let w = wide.iter().find(|w| w.id == e.id).unwrap();
            assert_eq!((w.actual, w.forecast, w.previous), (e.actual, e.forecast, e.previous));
        }
        let pmi: Vec<_> = wide.iter().filter(|e| e.title == "ISM Services PMI").collect();
        assert!(pmi.windows(2).all(|w| w[1].previous == w[0].actual));
    }

    #[test]
    fn odd_ranges_do_not_panic() {
        assert!(generate(10, 0, 1).is_empty());
        assert!(!generate(i64::MIN, utc(1980, 3, 1, 0, 0), 1).is_empty());
        assert!(generate(i64::MAX, i64::MAX, 1).is_empty());
    }
}
