//! When instruments trade, across weekends, daily breaks and daylight-saving changes.
//!
//! How to read [`TradingHours`]: the week runs from `week_open_min` on Sunday to `week_close_min` on Friday. The
//! break repeats on every day. A break that ends earlier than it starts runs through midnight, which is how a
//! market with a short day is written: a share trading 09:30 to 16:00 has a break from 16:00 to 09:30, and a
//! Sunday open of 1440 (never on Sunday). Public holidays and early closes are not known, so callers must not
//! treat a missing holiday as proof of bad data.
use crate::resample::period_end;
use traddy_domain::*;

const DAY_MIN: u32 = 1440;
/// What [`next_open`] answers for hours that never open: far away, yet safe to add to.
pub const NEVER: Ms = Ms::MAX / 4;
/// Dates outside 1970 to 2200 are not market data. Bounding them keeps every sum in range.
pub(crate) const LAST_MS: Ms = 7_258_118_400_000;

/// Open minutes of one local weekday, as up to two `from..to` ranges.
fn open_minutes(h: &TradingHours, wd: u32) -> [(u32, u32); 2] {
    let (from, to) = match wd {
        0 => (h.week_open_min.min(DAY_MIN), DAY_MIN),
        5 => (0, h.week_close_min.min(DAY_MIN)),
        6 => (0, 0),
        _ => (0, DAY_MIN),
    };
    let (a, b) = match (h.break_start_min, h.break_end_min) {
        (Some(s), Some(e)) if s < e => ((0, s), (e, DAY_MIN)),
        (Some(s), Some(e)) if s > e => ((e, s), (0, 0)),
        _ => ((0, DAY_MIN), (0, 0)),
    };
    let clip = |(x, y): (u32, u32)| (x.max(from), y.min(to));
    [clip(a), clip(b)]
}

/// True when a bar opening at `t` is expected to exist.
pub fn is_open(hours: &TradingHours, t: Ms) -> bool {
    let t = t.clamp(0, LAST_MS);
    let local = hours.zone.to_local(t);
    let m = (local.rem_euclid(DAY) / MINUTE) as u32;
    open_minutes(hours, weekday(local.div_euclid(DAY))).iter().any(|&(a, b)| (a..b).contains(&m))
}

/// First instant at or after `t` when the market is open, or [`NEVER`].
pub fn next_open(hours: &TradingHours, t: Ms) -> Ms {
    if is_open(hours, t) {
        return t;
    }
    let t = t.clamp(0, LAST_MS);
    open_intervals(hours, t, t + 9 * DAY).first().map_or(NEVER, |i| i.0)
}

/// Stretches of uninterrupted trading inside `from..to`, in order. Ranges that touch are joined.
pub fn open_intervals(hours: &TradingHours, from: Ms, to: Ms) -> Vec<(Ms, Ms)> {
    let (from, to) = (from.clamp(0, LAST_MS), to.clamp(0, LAST_MS));
    let mut out: Vec<(Ms, Ms)> = Vec::new();
    if from >= to {
        return out;
    }
    let day = |t: Ms| hours.zone.to_local(t).div_euclid(DAY);
    for d in day(from) - 1..=day(to) + 1 {
        for (a, b) in open_minutes(hours, weekday(d)) {
            if a >= b {
                continue;
            }
            let at = |m: u32| hours.zone.from_local(d * DAY + m as Ms * MINUTE);
            let (a, b) = (at(a).max(from), at(b).min(to));
            if a >= b {
                continue;
            }
            match out.last_mut() {
                Some(l) if l.1 >= a => l.1 = l.1.max(b),
                _ => out.push((a, b)),
            }
        }
    }
    out
}

/// Bars of `tf` expected in `from..to`: those opening in the range whose period has any open time in it.
pub fn expected_bars(hours: &TradingHours, tf: Tf, from: Ms, to: Ms) -> u32 {
    let mut n = 0i64;
    let mut last = Ms::MIN;
    let (from, to) = (from.max(0), to.min(LAST_MS));
    // A period can begin before its first open minute, so look one period past the end and then filter.
    for (a, b) in open_intervals(hours, from, to.saturating_add(tf.ms())) {
        if tf.minutes() <= 60 {
            let step = tf.ms();
            let first = a.div_euclid(step).max((last.max(0) / step) + i64::from(last >= 0)).max((from + step - 1) / step);
            let end = ((b - 1).div_euclid(step)).min((to - 1).div_euclid(step));
            if end >= first {
                n += end - first + 1;
                last = end * step;
            }
        } else {
            let mut t = tf.open_of(a);
            while t < b && t < to {
                if t >= from && t > last {
                    n += 1;
                    last = t;
                }
                t = period_end(tf, t);
            }
        }
    }
    n.clamp(0, u32::MAX as i64) as u32
}

/// Session bands for a chart: one span each time Asia, London, the London and New York overlap, or New York
/// runs. Quiet and closed hours have no band.
pub fn session_spans(from: Ms, to: Ms) -> Vec<SessionSpan> {
    let (from, to) = (from.clamp(0, LAST_MS), to.clamp(0, LAST_MS));
    let mut out: Vec<SessionSpan> = Vec::new();
    if from >= to {
        return out;
    }
    // Every instant at which `session_at` can change its answer.
    let mut edges = vec![from, to];
    for d in from.div_euclid(DAY) - 1..=to.div_euclid(DAY) + 1 {
        let clocks = [
            (Zone::Tokyo, &[540, 1080][..]),
            (Zone::London, &[480, 990][..]),
            (Zone::NewYork, &[480, 1020, 1080][..]),
        ];
        for (z, mins) in clocks {
            edges.extend(mins.iter().map(|m| z.from_local(d * DAY + m * MINUTE)).filter(|e| (from..to).contains(e)));
        }
    }
    edges.sort_unstable();
    edges.dedup();
    for w in edges.windows(2) {
        let name = session_at(w[0]);
        match out.last_mut() {
            Some(l) if l.name == name && l.to == w[0] => l.to = w[1],
            _ if matches!(name, SessionName::Closed | SessionName::OffHours) => {}
            _ => out.push(SessionSpan { name, from: w[0], to: w[1] }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::built_in;

    fn hours(id: &str) -> TradingHours {
        built_in().into_iter().find(|i| i.id == id).unwrap().hours
    }

    #[test]
    fn metals_and_yen_weeks() {
        let gold = hours("XAUUSD");
        let yen = hours("USDJPY");
        // Winter: 18:00 New York is 23:00 UTC. Sunday 11 January 2026.
        assert!(!is_open(&gold, utc(2026, 1, 11, 22, 59)) && is_open(&gold, utc(2026, 1, 11, 23, 0)));
        assert!(!is_open(&yen, utc(2026, 1, 11, 21, 59)) && is_open(&yen, utc(2026, 1, 11, 22, 0)));
        // Friday close and the daily break.
        assert!(is_open(&gold, utc(2026, 1, 16, 21, 59)) && !is_open(&gold, utc(2026, 1, 16, 22, 0)));
        assert!(!is_open(&gold, utc(2026, 1, 13, 22, 30)) && is_open(&yen, utc(2026, 1, 13, 22, 30)));
        assert_eq!(next_open(&gold, utc(2026, 1, 16, 22, 0)), utc(2026, 1, 18, 23, 0));
        assert_eq!(next_open(&gold, utc(2026, 1, 13, 22, 0)), utc(2026, 1, 13, 23, 0));
        assert_eq!(next_open(&gold, utc(2026, 1, 13, 12, 34)), utc(2026, 1, 13, 12, 34));
    }

    #[test]
    fn both_clock_changes_move_the_sunday_open() {
        let gold = hours("XAUUSD");
        // The Friday before each change to the Sunday of it.
        assert_eq!(next_open(&gold, utc(2026, 3, 6, 22, 0)), utc(2026, 3, 8, 22, 0));
        assert_eq!(next_open(&gold, utc(2026, 10, 30, 21, 0)), utc(2026, 11, 1, 23, 0));
        for friday in [utc(2026, 3, 6, 22, 0), utc(2026, 10, 30, 21, 0), utc(2026, 6, 5, 21, 0)] {
            let next = next_open(&gold, friday);
            // Every trading week is 5 days of 23 hours, whatever the clocks did.
            assert_eq!(expected_bars(&gold, Tf::M1, next, next + 6 * DAY), 5 * 23 * 60);
            assert_eq!(expected_bars(&gold, Tf::D1, friday, friday + 7 * DAY), 5);
            assert_eq!(expected_bars(&hours("USDJPY"), Tf::H1, next - HOUR, next + 6 * DAY), 120);
        }
    }

    #[test]
    fn short_day_shares() {
        let qqq = hours("QQQ");
        assert!(!is_open(&qqq, utc(2026, 1, 12, 14, 29)) && is_open(&qqq, utc(2026, 1, 12, 14, 30)));
        assert!(is_open(&qqq, utc(2026, 1, 12, 20, 59)) && !is_open(&qqq, utc(2026, 1, 12, 21, 0)));
        assert!(!is_open(&qqq, utc(2026, 1, 12, 0, 30)), "no Sunday evening session");
        assert_eq!(next_open(&qqq, utc(2026, 1, 16, 21, 0)), utc(2026, 1, 19, 14, 30));
        let week = (utc(2026, 1, 11, 0, 0), utc(2026, 1, 18, 0, 0));
        assert_eq!(expected_bars(&qqq, Tf::M1, week.0, week.1), 5 * 390);
        // 09:30 opens in the middle of an hour, so an hourly chart has seven bars a day.
        assert_eq!(expected_bars(&qqq, Tf::H1, week.0, week.1), 35);
        assert_eq!(expected_bars(&qqq, Tf::D1, week.0, week.1), 5);
    }

    #[test]
    fn counting_agrees_with_asking_minute_by_minute() {
        for id in ["XAUUSD", "USDJPY", "QQQ"] {
            let h = hours(id);
            for start in [utc(2026, 3, 5, 7, 13), utc(2026, 10, 29, 3, 7)] {
                for tf in Tf::ALL {
                    let end = start + 6 * DAY + 77 * MINUTE;
                    let mut opens: Vec<Ms> = (0..(end + tf.ms() - start) / MINUTE)
                        .map(|i| start + i * MINUTE)
                        .filter(|&t| is_open(&h, t))
                        .map(|t| tf.open_of(t))
                        .filter(|t| (start..end).contains(t))
                        .collect();
                    opens.dedup();
                    assert_eq!(expected_bars(&h, tf, start, end) as usize, opens.len(), "{id} {tf:?}");
                }
                let iv = open_intervals(&h, start, start + 9 * DAY);
                for i in 0..9 * 1440 {
                    let t = start + i * MINUTE;
                    assert_eq!(is_open(&h, t), iv.iter().any(|x| (x.0..x.1).contains(&t)), "{id} {}", iso_minute(t));
                }
            }
        }
    }

    #[test]
    fn spans_agree_with_session_at_through_clock_changes() {
        for start in [utc(2026, 3, 5, 0, 0), utc(2026, 3, 26, 0, 0), utc(2026, 10, 22, 0, 0), utc(2026, 10, 29, 0, 0)] {
            let spans = session_spans(start, start + 8 * DAY);
            for i in 0..8 * 1440 {
                let t = start + i * MINUTE;
                let found: Vec<_> = spans.iter().filter(|s| (s.from..s.to).contains(&t)).collect();
                match session_at(t) {
                    SessionName::Closed | SessionName::OffHours => assert!(found.is_empty()),
                    name => assert!(found.len() == 1 && found[0].name == name, "{}", iso_minute(t)),
                }
            }
        }
        let monday = session_spans(utc(2026, 6, 15, 0, 0), utc(2026, 6, 16, 0, 0));
        let names: Vec<_> = monday.iter().map(|s| s.name).collect();
        use SessionName::*;
        assert_eq!(names, [Asia, London, LondonNewYork, NewYork]);
    }

    #[test]
    fn nonsense_never_panics() {
        let mut h = hours("XAUUSD");
        for (a, b) in [(Ms::MIN, Ms::MAX), (5, 5), (10, 0), (Ms::MAX, Ms::MAX), (Ms::MIN, 3)] {
            let _ = (is_open(&h, a), next_open(&h, b), expected_bars(&h, Tf::D1, a, b), session_spans(a, b).len());
        }
        h.break_start_min = Some(0);
        h.break_end_min = Some(99_999);
        h.week_open_min = u32::MAX;
        assert_eq!(next_open(&h, utc(2026, 1, 1, 0, 0)), NEVER);
        assert_eq!(expected_bars(&h, Tf::M1, 0, DAY * 30), 0);
    }
}
