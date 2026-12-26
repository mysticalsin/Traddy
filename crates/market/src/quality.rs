//! Judges whether data is good enough to draw conclusions from.
//!
//! Rules, repeated in every report's notes so nobody has to read the code:
//! * Rejected: fewer than 50 bars, or less than 70 percent of the expected bars.
//! * Degraded: less than 98 percent of the expected bars, a hole of a trading day or more, more than 1 spike
//!   per 2,000 bars, more than 1 percent invalid rows, more than 2 percent of bars outside trading hours
//!   (usually a wrong time zone), or more than 2 percent that open between two full steps of the clock (usually
//!   a file that names each bar by its closing time).
//! * Usable: everything else. Missing volume or spread is reported but does not lower the verdict.
use crate::{calendar, resample::period_end};
use traddy_domain::*;

/// A bar this many times taller than its neighbours is listed. News on one-minute gold stays below it.
const SPIKE: f64 = 20.0;
/// Neighbours looked at on each side.
const AROUND: usize = 50;
const RULES: &str = "Verdict rules: rejected below 50 bars or 70% coverage; degraded below 98% coverage, with a hole of \
a trading day or more, more than 1 spike per 2,000 bars, more than 1% invalid rows, or more than 2% of bars outside \
trading hours or off the clock; otherwise usable.";

pub fn report(id: &str, bars: &[Bar], tf: Tf, instrument: &Instrument, dups: u32, ooo: u32, invalid: u32) -> QualityReport {
    let hours = &instrument.hours;
    let step = tf.ms();
    let mut notes = Vec::new();
    let expected = match (bars.first(), bars.last()) {
        (Some(a), Some(b)) => calendar::expected_bars(hours, tf, aligned(tf, a.t), aligned(tf, b.t) + 1),
        _ => 0,
    };

    let mut gaps = Vec::new();
    let mut missing_total = 0u64;
    for w in bars.windows(2) {
        let (from, to) = (w[0].t + step, w[1].t);
        // Daily files from elsewhere may name a day by another hour, so compare whole periods, not instants.
        let (a, b) = (aligned(tf, w[0].t), aligned(tf, w[1].t));
        if to <= from || b <= a {
            continue;
        }
        let missing = calendar::expected_bars(hours, tf, period_end(tf, a), b);
        if missing > 0 {
            missing_total += missing as u64;
            gaps.push(BarGap { from, to, missing, kind: GapKind::Unexpected });
        }
    }
    gaps.sort_by(|a, b| b.missing.cmp(&a.missing).then(a.from.cmp(&b.from)));
    let largest = gaps.first().map_or(0, |g| g.missing);
    let gap_count = gaps.len();
    gaps.truncate(100);

    let coverage = if expected == 0 {
        0.0
    } else {
        100.0 * (1.0 - missing_total.min(expected as u64) as f64 / expected as f64)
    };
    let spikes = spikes(bars);
    let outside = if tf.minutes() <= 60 {
        bars.iter().filter(|b| !calendar::is_open(hours, b.t) && calendar::next_open(hours, b.t) >= b.t + step).count()
    } else {
        0
    };
    // Hours that open at half past are real: some markets open then. Longer bars follow each platform's own day.
    let off_clock = if tf.minutes() <= 60 { bars.iter().filter(|b| b.t % step.min(30 * MINUTE) != 0).count() } else { 0 };
    let has_volume = bars.iter().any(|b| b.v > 0);
    let has_spread = bars.iter().any(|b| b.s > 0);
    let n = bars.len();
    let day_bars = calendar::expected_bars(hours, tf, REFERENCE_WEEK, REFERENCE_WEEK + 7 * DAY).div_ceil(5).max(1);

    let mut lower = Vec::new();
    if n > 0 && coverage < 98.0 {
        lower.push(format!("{missing_total} of {expected} expected bars are missing ({coverage:.1}% coverage)."));
    }
    if largest >= day_bars && let Some(g) = gaps.first() {
        lower.push(format!("The largest hole runs from {} to {} UTC ({largest} bars).", iso_minute(g.from), iso_minute(g.to)));
    }
    if spikes.len() * 2_000 > n {
        lower.push(format!("{} bars are more than {SPIKE:.0} times taller than their neighbours.", spikes.len()));
    }
    if invalid as usize * 100 > n + invalid as usize {
        lower.push(format!("{invalid} rows were invalid and left out."));
    }
    if outside * 50 > n {
        lower.push(format!(
            "{outside} bars fall outside the trading hours of {}. Check the time zone chosen for the file.",
            instrument.symbol
        ));
    }
    if off_clock * 50 > n {
        lower.push(format!("{off_clock} bars open at odd times such as {} UTC. The file may name each bar by its closing time, and then every bar is one step late.", clock_time(bars, step)));
    }
    let verdict = if n < 50 {
        lower.insert(0, format!("Only {n} bars. At least 50 are needed to say anything."));
        QualityVerdict::Rejected
    } else if coverage < 70.0 {
        QualityVerdict::Rejected
    } else if lower.is_empty() {
        QualityVerdict::Usable
    } else {
        QualityVerdict::Degraded
    };
    notes.append(&mut lower);
    if gap_count > gaps.len() {
        notes.push(format!("{gap_count} unexpected gaps were found; the 100 largest are listed."));
    }
    if gap_count > 0 {
        notes.push("Public holidays are not in the calendar, so a holiday counts as an unexpected gap.".into());
    }
    if n > 0 && !has_volume {
        notes.push("The data has no volume, so volume-weighted prices are unavailable.".into());
    }
    if n > 0 && !has_spread {
        notes.push("The data has no spread; costs fall back to the instrument's typical spread.".into());
    }
    notes.push(RULES.into());

    let count = |x: usize| u32::try_from(x).unwrap_or(u32::MAX);
    let mut spikes = spikes;
    spikes.truncate(100);
    QualityReport {
        dataset_id: id.into(),
        bars: count(n),
        expected_bars: expected,
        coverage_pct: round2(coverage),
        gaps,
        unexpected_missing: missing_total.min(u32::MAX as u64) as u32,
        duplicates_dropped: dups,
        out_of_order_fixed: ooo,
        invalid_dropped: invalid,
        spikes,
        has_volume,
        has_spread,
        verdict,
        notes,
    }
}

/// Any ordinary week, used to count the bars of a normal trading day. Sunday 4 January 2026.
const REFERENCE_WEEK: Ms = 1_767_484_800_000;

/// Long bars are compared by the trading day they belong to; shorter ones by their own open.
fn aligned(tf: Tf, t: Ms) -> Ms {
    tf.open_of(t.clamp(0, calendar::LAST_MS))
}

/// The time of day, with seconds, of the first bar that is off the clock.
fn clock_time(bars: &[Bar], step: Ms) -> String {
    let t = bars.iter().map(|b| b.t).find(|t| t % step.min(30 * MINUTE) != 0).unwrap_or(0).rem_euclid(DAY) / SECOND;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

/// Two decimals are enough to read, and short numbers survive JSON exactly.
fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Tallest first.
fn spikes(bars: &[Bar]) -> Vec<PriceSpike> {
    let n = bars.len();
    // Too few neighbours make any bar look special.
    if n < 20 {
        return vec![];
    }
    let mut sum = Vec::with_capacity(n + 1);
    sum.push(0i128);
    for b in bars {
        sum.push(sum[sum.len() - 1] + b.range() as i128);
    }
    let mut out = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        let (from, to) = (i.saturating_sub(AROUND), (i + AROUND + 1).min(n));
        let others = (sum[to] - sum[from] - b.range() as i128) as f64 / (to - from - 1) as f64;
        // A flat neighbourhood counts as one tick, so a move out of it is measured and nothing divides by zero.
        let times = b.range() as f64 / others.max(1.0);
        if times >= SPIKE {
            out.push(PriceSpike { at: b.t, times_average: round2(times) });
        }
    }
    out.sort_by(|a, b| b.times_average.total_cmp(&a.times_average));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{registry::built_in, resample::resample};

    fn gold() -> Instrument {
        built_in().remove(0)
    }
    /// `days` ordinary weeks of steady minutes from a Sunday open.
    fn steady(weeks: i64) -> Vec<Bar> {
        let start = utc(2026, 3, 1, 0, 0);
        calendar::open_intervals(&gold().hours, start, start + weeks * 7 * DAY)
            .iter()
            .flat_map(|&(a, b)| (a..b).step_by(MINUTE as usize))
            .map(|t| Bar { t, o: 400_000, h: 400_050, l: 399_950, c: 400_010, v: 5, s: 20 })
            .collect()
    }
    fn judge(bars: &[Bar], tf: Tf) -> QualityReport {
        report("d", bars, tf, &gold(), 0, 0, 0)
    }

    #[test]
    fn complete_data_is_usable_across_a_clock_change() {
        let bars = steady(3);
        for tf in Tf::ALL {
            let long = resample(&bars, Tf::M1, tf);
            let r = judge(&long, tf);
            assert_eq!((r.bars, r.unexpected_missing, r.coverage_pct), (r.expected_bars, 0, 100.0), "{tf:?}");
            assert!(r.gaps.is_empty() && r.spikes.is_empty());
            assert_eq!(r.verdict, if tf == Tf::D1 { QualityVerdict::Rejected } else { QualityVerdict::Usable }, "{tf:?}");
        }
    }

    #[test]
    fn holes_are_counted_and_lower_the_verdict() {
        let mut bars = steady(3);
        let from = bars[3000].t;
        bars.drain(3000..3030);
        let r = judge(&bars, Tf::M1);
        assert_eq!((r.gaps.len(), r.gaps[0].missing, r.gaps[0].from, r.unexpected_missing), (1, 30, from, 30));
        assert_eq!(r.verdict, QualityVerdict::Usable);
        // A full day missing is below the verdict line even in a long file.
        let mut long = steady(20);
        long.drain(5000..5000 + 1380);
        let r = judge(&long, Tf::M1);
        assert!(r.coverage_pct > 98.0 && r.verdict == QualityVerdict::Degraded, "{}", r.coverage_pct);
        // Every other bar gone.
        let half: Vec<Bar> = steady(2).into_iter().step_by(2).collect();
        let r = judge(&half, Tf::M1);
        assert!((r.coverage_pct - 50.0).abs() < 0.1 && r.verdict == QualityVerdict::Rejected && r.gaps.len() == 100);
    }

    #[test]
    fn spikes_wrong_zone_and_missing_columns_are_named() {
        let mut bars = steady(1);
        bars[700].h += 5_000;
        let r = judge(&bars, Tf::M1);
        assert_eq!((r.spikes.len(), r.spikes[0].at, r.spikes[0].times_average), (1, bars[700].t, 51.0));
        let shifted: Vec<Bar> = steady(1).iter().map(|b| Bar { t: b.t + 7 * HOUR, v: 0, s: 0, ..*b }).collect();
        let r = judge(&shifted, Tf::M1);
        assert_eq!(r.verdict, QualityVerdict::Degraded);
        assert!(r.notes.iter().any(|n| n.contains("time zone")) && !r.has_volume && !r.has_spread);
    }

    #[test]
    fn bars_named_by_their_last_second_are_pointed_out() {
        let half_past = |shift: Ms| -> Vec<Bar> { steady(3).iter().step_by(60).map(|b| Bar { t: b.t + shift, ..*b }).collect() };
        assert_eq!(judge(&half_past(30 * MINUTE), Tf::H1).verdict, QualityVerdict::Usable);
        for (bars, tf) in [(half_past(59 * MINUTE + 59 * SECOND), Tf::H1), (steady(1).iter().map(|b| Bar { t: b.t + 59 * SECOND, ..*b }).collect(), Tf::M1)] {
            let r = judge(&bars, tf);
            assert_eq!(r.verdict, QualityVerdict::Degraded);
            assert!(r.notes[0].contains(":59 UTC. The file may name each bar by its closing time"), "{:?}", r.notes);
        }
    }

    #[test]
    fn midnight_named_daily_bars_have_no_false_gaps() {
        // Monday to Friday at 00:00 UTC, as many exports write them.
        let bars: Vec<Bar> = (0..200)
            .map(|d| utc(2026, 1, 5, 0, 0) + d * DAY)
            .filter(|t| (1..=5).contains(&weekday(t / DAY)))
            .map(|t| Bar { t, o: 10, h: 12, l: 9, c: 11, v: 1, s: 1 })
            .collect();
        let r = judge(&bars, Tf::D1);
        assert_eq!((r.unexpected_missing, r.verdict), (0, QualityVerdict::Usable));
    }

    #[test]
    fn empty_flat_and_single_bars_do_not_break_the_sums() {
        for bars in [vec![], steady(1)[..1].to_vec(), vec![Bar { t: 0, o: 1, h: 1, l: 1, c: 1, v: 0, s: 0 }; 30]] {
            let r = judge(&bars, Tf::M1);
            assert!(r.verdict == QualityVerdict::Rejected && r.coverage_pct.is_finite());
        }
        let far = [0, Ms::MAX - DAY].map(|t| Bar { t, o: 1, h: i64::MAX, l: 1, c: 1, v: 0, s: 0 });
        judge(&far, Tf::M1);
    }
}
