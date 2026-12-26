//! Breakdowns: by any label, by R and by day.
use crate::bootstrap::{block_length, mean_ci};
use crate::equity::trading_day_number;
use std::collections::BTreeMap;
use traddy_domain::*;

/// Below this an interval says more about the method than about the trades.
const MIN_FOR_INTERVAL: usize = 5;

/// Groups trades by a key and label, largest groups first.
///
/// A trade may belong to several groups, but counts once in each. `expectancy_r` is empty below 5 trades with a
/// known R. Equal sizes are ordered by key, so the result does not depend on input order.
pub fn buckets<F: Fn(&Trade) -> Vec<(String, String)>>(trades: &[Trade], key: F, seed: u64) -> Vec<Bucket> {
    let mut groups: BTreeMap<String, (String, Vec<&Trade>)> = BTreeMap::new();
    for t in trades {
        let mut seen: Vec<String> = Vec::new();
        for (k, label) in key(t) {
            if !seen.contains(&k) {
                groups.entry(k.clone()).or_insert_with(|| (label, Vec::new())).1.push(t);
                seen.push(k);
            }
        }
    }
    let mut out: Vec<Bucket> = groups
        .into_iter()
        .map(|(key, (label, ts))| {
            let rs: Vec<f64> = ts.iter().filter_map(|t| t.r).filter(|r| r.is_finite()).collect();
            let wins = ts.iter().filter(|t| t.net_micros > 0).count();
            Bucket {
                key,
                label,
                n: ts.len() as u32,
                net_micros: ts.iter().fold(0i64, |a, t| a.saturating_add(t.net_micros)),
                win_rate_pct: Some(wins as f64 / ts.len() as f64 * 100.0),
                expectancy_r: if rs.len() < MIN_FOR_INTERVAL { None } else { mean_ci(&rs, block_length(rs.len()), seed) },
            }
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.n));
    out
}

/// Half-R bins covering the data, clipped to -5..10 with open ends.
///
/// A bin holds `from <= r < to`. When data lies outside -5..10, the first bin also holds everything lower and
/// the last everything higher. Empty bins in between are listed, so the bars of a chart stay evenly spaced.
pub fn r_histogram(trades: &[Trade]) -> Vec<HistBin> {
    const LOW: i64 = -10; // -5 R in half-R steps
    const HIGH: i64 = 19; // the bin 9.5 to 10
    let bins: Vec<i64> =
        trades.iter().filter_map(|t| t.r).filter(|r| r.is_finite()).map(|r| ((r * 2.0).floor() as i64).clamp(LOW, HIGH)).collect();
    let (Some(&a), Some(&b)) = (bins.iter().min(), bins.iter().max()) else { return Vec::new() };
    (a..=b)
        .map(|i| HistBin { from: i as f64 / 2.0, to: (i + 1) as f64 / 2.0, n: bins.iter().filter(|x| **x == i).count() as u32 })
        .collect()
}

/// Net profit per trading date (day rolls at 17:00 New York).
///
/// Oldest first, by exit time. A close stamped inside the weekend closure belongs to Friday. `r` is the sum over
/// trades with a known R, empty when there are none.
pub fn daily(trades: &[Trade]) -> Vec<DayPnl> {
    let mut days: BTreeMap<i64, DayPnl> = BTreeMap::new();
    for t in trades {
        let day = trading_day_number(t.exit_at);
        let d = days.entry(day).or_insert_with(|| DayPnl {
            date: iso_date(civil_from_days(day)),
            net_micros: 0,
            trades: 0,
            r: None,
            note: None,
        });
        d.net_micros = d.net_micros.saturating_add(t.net_micros);
        d.trades += 1;
        if let Some(r) = t.r.filter(|r| r.is_finite()) {
            d.r = Some(d.r.unwrap_or(0.0) + r);
        }
    }
    days.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn buckets_sort_by_size_and_hide_thin_intervals() {
        let mut ts: Vec<Trade> = (0..5).map(|i| trade(i, i + 1, if i < 3 { 10 } else { -10 }, Some(if i < 3 { 1.0 } else { -1.0 }))).collect();
        ts.extend((0..4).map(|i| trade(i, i + 1, 10, Some(1.0))));
        for t in &mut ts[..5] {
            t.instrument_id = "big".into();
        }
        let b = buckets(&ts, |t| vec![(t.instrument_id.clone(), "L".into()), (t.instrument_id.clone(), "again".into())], 1);
        assert_eq!((b[0].key.as_str(), b[0].n, b[0].net_micros), ("big", 5, 10));
        assert_eq!(b[0].win_rate_pct, Some(60.0));
        assert!((b[0].expectancy_r.as_ref().unwrap().value - 0.2).abs() < 1e-12);
        assert_eq!(b[1].n, 4);
        assert!(b[1].expectancy_r.is_none(), "four trades do not earn an interval");
        assert!(buckets(&[], |_| vec![], 1).is_empty());
    }

    #[test]
    fn histogram_edges() {
        let rs = [-9.0, -1.0, -0.99, 0.0, 0.5, 2.0, 40.0, f64::NAN];
        let ts: Vec<Trade> = rs.iter().map(|r| trade(0, 1, 0, Some(*r))).collect();
        let h = r_histogram(&ts);
        assert_eq!((h[0].from, h[h.len() - 1].to), (-5.0, 10.0));
        assert_eq!(h.len(), 30);
        let at = |x: f64| h.iter().find(|b| b.from == x).unwrap().n;
        assert_eq!((at(-5.0), at(-1.0), at(0.0), at(0.5), at(2.0), at(9.5)), (1, 2, 1, 1, 1, 1));
        assert_eq!(h.iter().map(|b| b.n).sum::<u32>(), 7);
        assert_eq!(r_histogram(&ts[4..6]).len(), 4);
        assert!(r_histogram(&[]).is_empty());
    }

    #[test]
    fn days_roll_at_five_pm_new_york() {
        let before = utc(2026, 6, 15, 20, 59);
        let ts = [trade(0, before, 5, Some(1.0)), trade(0, before + MINUTE, 7, None), trade(0, utc(2026, 6, 19, 21, 0), 1, None)];
        let d = daily(&ts);
        assert_eq!(d.iter().map(|x| (x.date.as_str(), x.net_micros)).collect::<Vec<_>>(), [("2026-06-15", 5), ("2026-06-16", 7), ("2026-06-19", 1)]);
        assert_eq!((d[0].r, d[1].r), (Some(1.0), None));
    }
}
