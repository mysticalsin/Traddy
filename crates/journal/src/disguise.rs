//! Hides which market and which week a chart shows, without bending what it teaches.
use traddy_domain::*;

const WEEK: Ms = 7 * DAY;
/// Every hidden chart is rescaled so the last known close is this. The usual price of gold or of an index would
/// give the instrument away at a glance; shapes and proportions stay exactly the same.
const HIDDEN_PRICE: f64 = 10_000.0;

/// Whole weeks to move an item's times by, 1 to 10 years ahead. New York and London must be on the same clock
/// before and after, or sessions would sit an hour off. Each item gets its own shift, so the real date shown after
/// one answer does not date the others.
pub fn shift(seed: u64, index: u32, clock: Ms) -> Ms {
    let mut rng = Rng::new(seed ^ 0x5eed_0000).fork(index as u64 + 1);
    let start = rng.below(468);
    let clocks = |t: Ms| [Zone::NewYork.offset(t), Zone::London.offset(t)];
    let same = |weeks: i64| [clock, clock - WEEK, clock - 2 * WEEK].into_iter().all(|t| clocks(t) == clocks(t + weeks * WEEK));
    (0..468)
        .map(|k| 52 + ((start + k) % 468) as i64)
        .find(|w| same(*w))
        .unwrap_or(52 + start as i64)
        * WEEK
}

/// Moves every time. Prices and names stay.
pub fn shift_times(bars: &mut BarsCol, o: &mut Overlays, by: Ms) {
    for t in &mut bars.t {
        *t += by;
    }
    o.as_of += by;
    for l in &mut o.levels {
        l.created_at += by;
        l.touches.iter_mut().for_each(|t| t.at += by);
        l.invalidated_at = l.invalidated_at.map(|t| t + by);
    }
    for s in &mut o.swings {
        s.t += by;
        s.confirmed_at += by;
    }
    for w in &mut o.waves {
        w.origin_t += by;
        w.broken_swing_t += by;
        w.indication_at += by;
        w.extreme_t += by;
        for t in [&mut w.correction_t, &mut w.confirmed_at, &mut w.expires_at] {
            *t = t.map(|t| t + by);
        }
    }
    for s in &mut o.sessions {
        s.from += by;
        s.to += by;
    }
    for n in &mut o.news {
        n.at += by;
    }
}

/// Before the answer: no instrument, no recognisable prices, no names that could carry either, and no waves,
/// because a drawn wave is the answer.
pub fn hide_market(bars: &mut BarsCol, o: &mut Overlays, last_close: f64) {
    let k = if last_close > 0.0 { HIDDEN_PRICE / last_close } else { 1.0 };
    let scale = |p: &mut f64| *p = (*p * k * 1e4).round() / 1e4;
    bars.instrument_id.clear();
    for column in [&mut bars.o, &mut bars.h, &mut bars.l, &mut bars.c] {
        column.iter_mut().for_each(scale);
    }
    o.waves.clear();
    // Round numbers are round only in the real price, so they mean nothing here.
    o.levels.retain(|l| l.kind != LevelKind::RoundNumber);
    for (i, l) in o.levels.iter_mut().enumerate() {
        l.id = format!("level-{}", i + 1);
        l.label = level_words(l.kind).into();
        scale(&mut l.price);
        l.touches.iter_mut().for_each(|t| scale(&mut t.price));
    }
    o.swings.iter_mut().for_each(|s| scale(&mut s.price));
    for (i, n) in o.news.iter_mut().enumerate() {
        n.event_id = format!("release-{}", i + 1);
        n.title = "Scheduled release".into();
        n.currency.clear();
    }
}

fn level_words(k: LevelKind) -> &'static str {
    match k {
        LevelKind::PriorDayHigh => "Prior day high",
        LevelKind::PriorDayLow => "Prior day low",
        LevelKind::PriorWeekHigh => "Prior week high",
        LevelKind::PriorWeekLow => "Prior week low",
        LevelKind::SessionHigh => "Session high",
        LevelKind::SessionLow => "Session low",
        LevelKind::SwingHigh => "Swing high",
        LevelKind::SwingLow => "Swing low",
        LevelKind::DayOpen => "Day open",
        LevelKind::RoundNumber => "Round number",
        LevelKind::Manual => "Marked level",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_keep_the_week_and_the_clocks_even_between_daylight_saving_changes() {
        // 9 to 28 March New York is on summer time and London is not: the hardest weeks to find a partner for.
        for clock in [utc(2026, 3, 20, 13, 30), utc(2026, 3, 9, 13, 30), utc(2026, 7, 1, 8, 0), utc(2026, 10, 28, 14, 0), utc(2026, 12, 25, 12, 0)] {
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..50 {
                let s = shift(seed, 0, clock);
                assert_eq!(s % WEEK, 0);
                assert!((52 * WEEK..=520 * WEEK).contains(&s));
                assert_eq!(session_at(clock + s), session_at(clock), "{}", iso_minute(clock));
                assert_eq!(Zone::NewYork.to_local(clock + s) % WEEK, Zone::NewYork.to_local(clock) % WEEK);
                assert_eq!(s, shift(seed, 0, clock));
                seen.insert(s);
            }
            assert!(seen.len() > 3, "the seed must matter: {seen:?}");
        }
        assert_ne!(shift(1, 0, 0), shift(1, 1, 0), "one revealed date must not date the next item");
    }
}
