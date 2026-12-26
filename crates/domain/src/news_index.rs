use crate::{Impact, MINUTE, Ms, NewsContext, NewsRef};

/// Scheduled releases sorted by time. Release times are public in advance, so looking ahead at the schedule is
/// not lookahead; looking ahead at results would be, and results are not in here.
#[derive(Debug, Clone, Default)]
pub struct NewsIndex {
    events: Vec<NewsRef>,
    /// Stretches of time a calendar was loaded for, in order.
    covers: Vec<(Ms, Ms)>,
}

/// Every normal week has several scheduled releases, so a longer hole between two of them means that no calendar was
/// loaded for it. Unknown is not the same as quiet.
const LONGEST_QUIET: Ms = 10 * 24 * 60 * MINUTE;

impl NewsIndex {
    pub fn new(mut events: Vec<NewsRef>, covers: Option<(Ms, Ms)>) -> Self {
        events.sort_by_key(|e| e.at);
        let mut ranges = Vec::new();
        if let Some((mut from, to)) = covers {
            let inside: Vec<Ms> = events.iter().map(|e| e.at).filter(|t| (from..=to).contains(t)).collect();
            for w in inside.windows(2) {
                if w[1] - w[0] > LONGEST_QUIET {
                    ranges.push((from, w[0]));
                    from = w[1];
                }
            }
            ranges.push((from, to));
        }
        Self { events, covers: ranges }
    }

    pub fn events(&self) -> &[NewsRef] {
        &self.events
    }

    pub fn covers(&self, t: Ms) -> bool {
        self.covers.iter().any(|(a, b)| (*a..=*b).contains(&t))
    }

    /// Events in `from..=to` with at least this impact.
    pub fn between(&self, from: Ms, to: Ms, min: Impact) -> impl Iterator<Item = &NewsRef> {
        let start = self.events.partition_point(|e| e.at < from);
        self.events[start..].iter().take_while(move |e| e.at <= to).filter(move |e| e.impact >= min)
    }

    /// The nearest event around `t` inside the window, if any.
    pub fn near(&self, t: Ms, minutes_before: u32, minutes_after: u32, min: Impact) -> Option<&NewsRef> {
        // An event is near when now is up to `before` minutes ahead of it or up to `after` minutes past it.
        self.between(t - minutes_after as i64 * MINUTE, t + minutes_before as i64 * MINUTE, min)
            .min_by_key(|e| (e.at - t).abs())
    }

    /// Minutes until (positive) or since (negative) the nearest high-impact event within a day.
    pub fn minutes_to_nearest(&self, t: Ms) -> Option<i32> {
        self.near(t, 1440, 1440, Impact::High).map(|e| ((e.at - t) / MINUTE) as i32)
    }

    pub fn context(&self, t: Ms, blackout_min: u32) -> NewsContext {
        let after = self.events.partition_point(|e| e.at <= t);
        let next = self.events[after..].iter().find(|e| e.impact >= Impact::Medium).cloned();
        let last = self.events[..after].iter().rev().find(|e| e.impact >= Impact::Medium).cloned();
        let hit = if blackout_min == 0 { None } else { self.near(t, blackout_min, blackout_min, Impact::High) };
        let covered = self.covers(t);
        let note = match (&hit, covered) {
            (Some(e), _) => format!("{} is within {blackout_min} minutes.", e.title),
            (None, true) => "No high-impact release is close.".into(),
            (None, false) => "No calendar covers this time, so upcoming news is unknown.".into(),
        };
        NewsContext { next, last, blackout: hit.is_some(), note, calendar_covers: covered }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_between_two_calendars_is_not_covered() {
        let day = 24 * 60 * MINUTE;
        let at = |d: i64| NewsRef { event_id: format!("e{d}"), at: d * day, title: "Release".into(), impact: Impact::Medium, currency: "USD".into() };
        let ix = NewsIndex::new([1, 4, 9, 160, 163].map(at).to_vec(), Some((0, 170 * day)));
        assert!([0, 1, 9, 160, 170].iter().all(|d| ix.covers(d * day)));
        assert!([10, 80, 159, 171].iter().all(|d| !ix.covers(d * day)));
        assert!(ix.context(80 * day, 15).note.contains("unknown"));
    }

    #[test]
    fn blackout_window_is_symmetric_and_inclusive() {
        let e = NewsRef { event_id: "e".into(), at: 100 * MINUTE, title: "CPI".into(), impact: Impact::High, currency: "USD".into() };
        let ix = NewsIndex::new(vec![e], Some((0, 1000 * MINUTE)));
        assert!(ix.context(85 * MINUTE, 15).blackout);
        assert!(ix.context(115 * MINUTE, 15).blackout);
        assert!(!ix.context(84 * MINUTE, 15).blackout);
        assert!(!ix.context(116 * MINUTE, 15).blackout);
        assert!(!ix.context(100 * MINUTE, 0).blackout);
        assert_eq!(ix.minutes_to_nearest(90 * MINUTE), Some(10));
        assert!(!ix.context(2000 * MINUTE, 15).calendar_covers);
    }
}
