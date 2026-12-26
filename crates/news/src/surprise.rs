//! Better or worse than expected, and by how much compared with what is usual for that release.
use crate::{ledger, title, value};
use std::collections::HashMap;
use traddy_domain::*;

/// Fewer earlier releases than this say nothing about what a usual surprise is.
const MIN_HISTORY: usize = 5;

pub fn score(events: &mut [NewsEvent]) {
    let mut order: Vec<usize> = (0..events.len()).collect();
    order.sort_by_key(|&i| events[i].at);
    // Earlier surprises per event, as (release time, size). Same-time copies must not see each other.
    let mut history: HashMap<(String, String, bool), Vec<(Ms, f64)>> = HashMap::new();
    for i in order {
        let e = &mut events[i];
        e.surprise = Surprise::Unknown;
        e.surprise_z = None;
        let (Some(actual), Some(forecast)) = (e.actual, ledger::forecast_at_release(e)) else { continue };
        let miss = value::absolute(actual - forecast, e.unit.as_deref());
        if !miss.is_finite() {
            continue;
        }
        e.surprise = if (actual - forecast).abs() <= 1e-9 * actual.abs().max(forecast.abs()).max(1.0) {
            Surprise::InLine
        } else {
            match title::higher_is_better(&e.title) {
                Some(up) if up == (miss > 0.0) => Surprise::Better,
                Some(_) => Surprise::Worse,
                None => Surprise::Unknown,
            }
        };
        let past = history.entry((title::key(&e.title), e.currency.clone(), e.provenance == Provenance::Synthetic)).or_default();
        let earlier: Vec<f64> = past.iter().filter(|(t, _)| *t < e.at).map(|(_, x)| *x).collect();
        if earlier.len() >= MIN_HISTORY {
            let usual = (earlier.iter().map(|x| x * x).sum::<f64>() / earlier.len() as f64).sqrt();
            e.surprise_z = Some(miss / usual).filter(|z| usual > 0.0 && z.is_finite());
        }
        past.push((e.at, miss));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::tests::event;

    #[test]
    fn direction_depends_on_the_event() {
        let one = |name: &str, a, f| {
            let mut e = [event(name, 1, a, f)];
            score(&mut e);
            e[0].surprise
        };
        assert_eq!(one("ISM Manufacturing PMI", Some(52.0), Some(50.0)), Surprise::Better);
        assert_eq!(one("Initial Jobless Claims", Some(250.0), Some(240.0)), Surprise::Worse);
        assert_eq!(one("CPI m/m", Some(0.4), Some(0.3)), Surprise::Unknown);
        assert_eq!(one("CPI m/m", Some(0.1 + 0.2), Some(0.3)), Surprise::InLine);
        assert_eq!(one("ISM Manufacturing PMI", Some(52.0), None), Surprise::Unknown);
    }

    #[test]
    fn size_needs_five_earlier_releases_and_ignores_later_ones() {
        let make = |last: f64| {
            let mut e: Vec<_> = (1..=7).map(|i| event("Retail Sales m/m", i, Some(1.0), Some(0.0))).collect();
            e[6].actual = Some(last);
            e.reverse(); // order in memory must not matter
            score(&mut e);
            e.reverse();
            e
        };
        let (a, b) = (make(3.0), make(900.0));
        assert_eq!(a[4].surprise_z, None);
        assert_eq!(a[5].surprise_z, Some(1.0));
        assert_eq!(a[6].surprise_z, Some(3.0));
        assert_eq!(a[..6], b[..6], "a later release changed an earlier score");
    }

    #[test]
    fn no_usual_size_means_no_size() {
        let mut e: Vec<_> = (1..=6).map(|i| event("Retail Sales m/m", i, Some(0.0), Some(0.0))).collect();
        e.push(event("Retail Sales m/m", 7, Some(1.0), Some(0.0)));
        score(&mut e);
        assert_eq!((e[6].surprise, e[6].surprise_z), (Surprise::Better, None));
    }

    #[test]
    fn the_last_forecast_before_the_release_counts() {
        let mut e = [event("Retail Sales m/m", 100, Some(0.5), Some(0.2))];
        e[0].revisions = vec![
            NewsRevision { at: 50, field: "forecast".into(), before: Some(0.2), after: Some(0.6) },
            NewsRevision { at: 150, field: "forecast".into(), before: Some(0.6), after: Some(0.1) },
        ];
        score(&mut e);
        assert_eq!(e[0].surprise, Surprise::Worse);
    }
}
