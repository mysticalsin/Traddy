//! Price levels, how price behaved at each one, and merging of levels that are practically the same.
//!
//! Day and week levels appear with the first bar of a new day; everything else is updated once per structure
//! bar close. A level carries the instant it became known and is not
//! judged on the bar that created it.
use crate::swings::RawSwing;
use crate::text::{price, tf_word};
use traddy_domain::*;

const KEEP_TOUCHES: usize = 12;
const KEEP_SWING_LEVELS: usize = 16;
/// How long a reaction at a level still says something about now.
pub(crate) const REACTION_WINDOW: Ms = 4 * HOUR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    PriorDay { high: bool },
    PriorWeek { high: bool },
    DayOpen,
    Session { which: usize, current: bool, high: bool },
    Swing { tf: Tf, t: Ms, high: bool },
    Round { ticks: i64 },
}

/// What price did at a level, and which direction that favours: 1 up, -1 down, 0 undecided.
#[derive(Debug, Clone, Copy)]
struct Touch {
    at: Ms,
    kind: TouchKind,
    ticks: i64,
    favours: i64,
}

#[derive(Debug, Clone)]
struct RawLevel {
    key: Key,
    id: String,
    label: String,
    ticks: i64,
    created_at: Ms,
    touches: Vec<Touch>,
    status: LevelStatus,
    invalidated_at: Option<Ms>,
    /// Side of the level the last close was on.
    side: i64,
    /// Closes in a row on the new side since a break. 0 when there is no recent break.
    beyond: u32,
    broken: bool,
    near: bool,
    reactions: u32,
    breaks: u32,
}

/// A reaction at a merged level, for the evidence rows.
#[derive(Debug, Clone)]
pub(crate) struct Reaction {
    pub at: Ms,
    pub kind: TouchKind,
    pub favours: i64,
    pub strength: f64,
    pub label: String,
}

#[derive(Debug, Clone, Copy)]
struct Span {
    start: Ms,
    open: i64,
    h: i64,
    l: i64,
    c: i64,
    /// False when the data begins in the middle, so the high and low may be missing the real ones.
    whole: bool,
}

impl Span {
    fn new(start: Ms, b: &Bar, whole: bool) -> Self {
        Self { start, open: b.o, h: b.h, l: b.l, c: b.c, whole }
    }
    fn add(&mut self, b: &Bar) {
        self.h = self.h.max(b.h);
        self.l = self.l.min(b.l);
        self.c = b.c;
    }
}

const SESSIONS: [&str; 3] = ["Asia", "London", "New York"];

fn in_session(which: usize, s: SessionName) -> bool {
    match which {
        0 => s == SessionName::Asia,
        1 => matches!(s, SessionName::London | SessionName::LondonNewYork),
        _ => matches!(s, SessionName::NewYork | SessionName::LondonNewYork),
    }
}

/// Monday of the trading week, as days since the epoch.
fn week_of(day_start: Ms) -> i64 {
    let days = days_from_civil(trading_date(day_start));
    days - (weekday(days) as i64 + 6) % 7
}

/// Round-number spacing: 1, 2 or 5 times a power of ten, close to half a percent of the price.
fn round_step(ticks: i64) -> i64 {
    let target = ticks as f64 * 0.005;
    if target < 1.0 {
        return 1;
    }
    let base = math::pow(10.0, math::log10(target).floor());
    let m = target / base;
    let nice = if m < 1.5 {
        1.0
    } else if m < 3.5 {
        2.0
    } else if m < 7.5 {
        5.0
    } else {
        10.0
    };
    ((nice * base) as i64).max(1)
}

pub(crate) struct LevelBook {
    raw: Vec<RawLevel>,
    published: Vec<Level>,
    reactions: Vec<Reaction>,
    dirty: bool,
    day: Option<Span>,
    prior_close: Option<i64>,
    week: Option<Span>,
    week_key: i64,
    live_session: [Option<Span>; 3],
    session_on: [bool; 3],
}

impl LevelBook {
    pub fn new() -> Self {
        Self {
            raw: Vec::new(),
            published: Vec::new(),
            reactions: Vec::new(),
            dirty: false,
            day: None,
            prior_close: None,
            week: None,
            week_key: i64::MIN,
            live_session: [None; 3],
            session_on: [false; 3],
        }
    }

    pub fn levels(&self) -> &[Level] {
        &self.published
    }
    pub fn reactions(&self) -> &[Reaction] {
        &self.reactions
    }
    /// Close of the previous trading day, else the open of this one.
    pub fn day_reference(&self) -> Option<i64> {
        self.prior_close.or(self.day.map(|d| d.open))
    }

    pub fn on_swings(&mut self, tf: Tf, swings: &[Option<RawSwing>; 2], known_at: Ms) {
        for s in swings.iter().flatten() {
            let high = s.kind == SwingKind::High;
            let word = if high { "high" } else { "low" };
            let id = format!("swing_{word}-{}m-{}", tf.minutes(), s.t);
            self.set(Key::Swing { tf, t: s.t, high }, id, format!("{} swing {word}", tf_word(tf)), s.ticks, known_at);
            let same = |r: &RawLevel| matches!(r.key, Key::Swing { tf: t, .. } if t == tf);
            if self.raw.iter().filter(|r| same(r)).count() > KEEP_SWING_LEVELS
                && let Some(i) = self.raw.iter().position(same)
            {
                self.raw.remove(i);
            }
        }
    }

    /// One closed structure bar, known at `now`.
    pub fn on_bar(&mut self, bar: &Bar, now: Ms, atr: Option<f64>, inst: &Instrument) {
        let near = atr.map_or(1.0, |a| (a * 0.25).max(1.0));
        // A bar that began before the level existed says nothing about it.
        for r in self.raw.iter_mut().filter(|r| r.created_at <= bar.t) {
            r.judge(bar, now, near);
        }
        self.roll_sessions(bar, now);
        self.round_numbers(bar, now, inst);
        self.dirty = true;
    }

    /// Every base bar: running day and week, and the levels that appear when a new one begins.
    pub fn on_base(&mut self, bar: &Bar, now: Ms, day_start: Ms) {
        let date = || iso_date(trading_date(day_start));
        match &mut self.day {
            Some(d) if d.start == day_start => d.add(bar),
            prev => {
                let first = prev.is_none();
                let done = prev.replace(Span::new(day_start, bar, !first || bar.t - day_start <= 2 * HOUR));
                if let Some(d) = done {
                    self.prior_close = Some(d.c);
                    if d.whole {
                        self.set(Key::PriorDay { high: true }, format!("prior_day_high-{}", date()), "Prior day high".into(), d.h, now);
                        self.set(Key::PriorDay { high: false }, format!("prior_day_low-{}", date()), "Prior day low".into(), d.l, now);
                    }
                }
                self.set(Key::DayOpen, format!("day_open-{}", date()), "Day open".into(), bar.o, now);
                let key = week_of(day_start);
                if key != self.week_key {
                    let first = self.week.is_none();
                    // A week is whole when its first bar sits near the weekly open.
                    let whole = !first || (days_from_civil(trading_date(day_start)) == key && bar.t - day_start <= 2 * HOUR);
                    let done = self.week.replace(Span::new(day_start, bar, whole));
                    self.week_key = key;
                    if let Some(w) = done.filter(|w| w.whole) {
                        self.set(Key::PriorWeek { high: true }, format!("prior_week_high-{}", date()), "Prior week high".into(), w.h, now);
                        self.set(Key::PriorWeek { high: false }, format!("prior_week_low-{}", date()), "Prior week low".into(), w.l, now);
                    }
                    return;
                }
            }
        }
        if let Some(w) = &mut self.week {
            w.add(bar);
        }
    }

    fn roll_sessions(&mut self, bar: &Bar, now: Ms) {
        let name = session_at(bar.t);
        for which in 0..3 {
            let on = in_session(which, name);
            let starts = on && !self.session_on[which];
            self.session_on[which] = on;
            if !on {
                continue;
            }
            if starts {
                for high in [true, false] {
                    self.raw.retain(|r| r.key != Key::Session { which, current: false, high });
                    if let Some(r) = self.raw.iter_mut().find(|r| r.key == Key::Session { which, current: true, high }) {
                        r.key = Key::Session { which, current: false, high };
                        r.label = format!("Previous {} {}", SESSIONS[which], if high { "high" } else { "low" });
                    }
                }
                self.live_session[which] = Some(Span::new(bar.t, bar, true));
            } else if let Some(s) = &mut self.live_session[which] {
                s.add(bar);
            }
            let Some(s) = self.live_session[which] else { continue };
            let slug = ["asia", "london", "new_york"][which];
            for (high, ticks) in [(true, s.h), (false, s.l)] {
                let word = if high { "high" } else { "low" };
                self.set(Key::Session { which, current: true, high }, format!("{slug}_{word}-{}", s.start), format!("{} {word}", SESSIONS[which]), ticks, now);
            }
        }
    }

    fn round_numbers(&mut self, bar: &Bar, now: Ms, inst: &Instrument) {
        let step = round_step(bar.c);
        let below = bar.c.div_euclid(step) * step;
        for k in -1..=2 {
            let ticks = below.saturating_add(k * step);
            let key = Key::Round { ticks };
            if ticks > 0 && !self.raw.iter().any(|r| r.key == key) {
                self.set(key, format!("round-{ticks}"), format!("Round {}", price(inst, ticks)), ticks, now);
            }
        }
        self.raw.retain(|r| !matches!(r.key, Key::Round { ticks } if (ticks - bar.c).abs() > step.saturating_mul(4)));
    }

    /// Adds a level, or moves it. A level that moved is a new level: it was not known before now.
    fn set(&mut self, key: Key, id: String, label: String, ticks: i64, now: Ms) {
        let fresh = RawLevel {
            key,
            id,
            label,
            ticks,
            created_at: now,
            touches: Vec::new(),
            status: LevelStatus::Fresh,
            invalidated_at: None,
            side: 0,
            beyond: 0,
            broken: false,
            near: false,
            reactions: 0,
            breaks: 0,
        };
        self.dirty = true;
        match self.raw.iter_mut().find(|r| r.key == key) {
            Some(r) if r.ticks == ticks && r.id == fresh.id => {}
            Some(r) => *r = fresh,
            None => self.raw.push(fresh),
        }
    }

    /// Rebuilds the merged list after changes.
    pub fn publish(&mut self, now: Ms, atr: Option<f64>, inst: &Instrument) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        self.published.clear();
        self.reactions.clear();
        let merge = atr.map_or(0.0, |a| a * 0.25);
        let mut order: Vec<usize> = (0..self.raw.len()).collect();
        order.sort_by_key(|i| (self.raw[*i].ticks, self.raw[*i].created_at));
        let mut at = 0;
        while at < order.len() {
            let floor = self.raw[order[at]].ticks;
            let mut end = at + 1;
            while end < order.len() && {
                let gap = (self.raw[order[end]].ticks - floor) as f64;
                gap == 0.0 || gap < merge
            } {
                end += 1;
            }
            self.publish_group(&order[at..end], now, inst);
            at = end;
        }
    }

    fn publish_group(&mut self, group: &[usize], now: Ms, inst: &Instrument) {
        // The most important member gives the price, the history and the id; the others lend their names.
        let Some(&lead) = group.iter().max_by(|a, b| {
            let (a, b) = (&self.raw[**a], &self.raw[**b]);
            a.weight().total_cmp(&b.weight()).then(b.created_at.cmp(&a.created_at)).then(b.ticks.cmp(&a.ticks))
        }) else {
            return;
        };
        let r = &self.raw[lead];
        let mut label = r.label.clone();
        let mut names = 1;
        for i in group {
            let other = &self.raw[*i].label;
            if *i != lead && names < 4 && !label.split(" + ").any(|l| l == other) {
                label.push_str(" + ");
                label.push_str(other);
                names += 1;
            }
        }
        let age_days = ((now - r.created_at) as f64 / DAY as f64).clamp(0.0, 10.0);
        let strength = (r.weight() + 0.07 * r.reactions.min(4) as f64 + 0.05 * (names - 1) as f64 - 0.1 * r.breaks.min(3) as f64 - 0.02 * age_days).clamp(0.0, 1.0);
        if let Some(t) = r.touches.iter().rev().find(|t| t.favours != 0) {
            self.reactions.push(Reaction { at: t.at, kind: t.kind, favours: t.favours, strength, label: label.clone() });
        }
        let level = Level {
            id: r.id.clone(),
            kind: r.kind(),
            price: inst.to_price(r.ticks),
            tf: match r.key {
                Key::Swing { tf, .. } => Some(tf),
                _ => None,
            },
            created_at: r.created_at,
            touches: r.touches.iter().map(|t| LevelTouch { at: t.at, kind: t.kind, price: inst.to_price(t.ticks) }).collect(),
            status: r.status,
            invalidated_at: r.invalidated_at,
            strength,
            label,
        };
        self.published.push(level);
    }
}

impl RawLevel {
    fn kind(&self) -> LevelKind {
        let hl = |high: bool, h: LevelKind, l: LevelKind| if high { h } else { l };
        match self.key {
            Key::PriorDay { high } => hl(high, LevelKind::PriorDayHigh, LevelKind::PriorDayLow),
            Key::PriorWeek { high } => hl(high, LevelKind::PriorWeekHigh, LevelKind::PriorWeekLow),
            Key::DayOpen => LevelKind::DayOpen,
            Key::Session { high, .. } => hl(high, LevelKind::SessionHigh, LevelKind::SessionLow),
            Key::Swing { high, .. } => hl(high, LevelKind::SwingHigh, LevelKind::SwingLow),
            Key::Round { .. } => LevelKind::RoundNumber,
        }
    }

    /// Starting strength by kind. A sorting aid chosen by hand, not a measured probability.
    fn weight(&self) -> f64 {
        match self.key {
            Key::PriorWeek { .. } => 0.60,
            Key::PriorDay { .. } => 0.55,
            Key::Swing { tf, .. } if tf.minutes() >= 60 => 0.50,
            Key::Session { .. } => 0.40,
            Key::DayOpen => 0.35,
            Key::Swing { .. } => 0.30,
            Key::Round { .. } => 0.20,
        }
    }

    fn touch(&mut self, at: Ms, kind: TouchKind, ticks: i64, favours: i64) {
        if self.touches.len() >= KEEP_TOUCHES {
            self.touches.remove(0);
        }
        self.touches.push(Touch { at, kind, ticks, favours });
    }

    /// Classifies what one closed bar did at this level. `near` is the distance that counts as "at" it.
    fn judge(&mut self, b: &Bar, now: Ms, near: f64) {
        let p = self.ticks;
        let close_side = (b.c - p).signum();
        if self.side == 0 {
            self.side = if (b.o - p).signum() != 0 { (b.o - p).signum() } else { close_side };
            if self.side == 0 {
                return;
            }
        }
        let side = self.side;
        // Furthest point towards and through the level, as a distance past it.
        let through = if side > 0 { p - b.l } else { b.h - p };
        if close_side == -side {
            self.side = close_side;
            self.beyond = 1;
            self.broken = true;
            self.breaks += 1;
            self.status = LevelStatus::Broken;
            self.touch(now, TouchKind::Break, b.c, close_side);
            self.near = true;
            return;
        }
        if self.beyond == 1 && close_side == side {
            // Second close beyond in a row: the market accepts the other side.
            self.beyond = 2;
            self.invalidated_at = Some(now);
            self.touch(now, TouchKind::Acceptance, b.c, side);
            return;
        }
        if through >= 0 {
            let away = (b.c - p).abs() as f64;
            if self.broken && self.beyond >= 2 {
                self.status = LevelStatus::Flipped;
                self.reactions += 1;
                self.broken = false;
                self.touch(now, TouchKind::Retest, if side > 0 { b.l } else { b.h }, side);
            } else if away >= near * 0.5 {
                self.reactions += 1;
                if self.status == LevelStatus::Fresh {
                    self.status = LevelStatus::Tested;
                }
                self.touch(now, TouchKind::Rejection, if side > 0 { b.l } else { b.h }, side);
            } else {
                // Through the level, and the close stayed right at it: nobody has won yet.
                if self.status == LevelStatus::Fresh {
                    self.status = LevelStatus::Tested;
                }
                self.touch(now, TouchKind::WickOnly, if side > 0 { b.l } else { b.h }, 0);
            }
            self.near = true;
        } else if -through as f64 <= near {
            if !self.near {
                self.touch(now, TouchKind::Approach, if side > 0 { b.l } else { b.h }, 0);
            }
            self.near = true;
        } else {
            self.near = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(ticks: i64) -> RawLevel {
        let mut b = LevelBook::new();
        b.set(Key::Round { ticks }, "x".into(), "x".into(), ticks, 0);
        b.raw.remove(0)
    }
    fn kinds(p: i64, bars: &[(i64, i64, i64, i64)]) -> (Vec<TouchKind>, RawLevel) {
        let mut l = level(p);
        for (i, (o, h, lo, c)) in bars.iter().enumerate() {
            l.judge(&Bar { t: i as Ms, o: *o, h: *h, l: *lo, c: *c, v: 0, s: 0 }, i as Ms + 1, 4.0);
        }
        (l.touches.iter().map(|t| t.kind).collect(), l)
    }

    #[test]
    fn touches_are_classified_at_the_close() {
        use TouchKind::*;
        assert_eq!(kinds(100, &[(80, 85, 79, 84), (84, 97, 84, 90)]).0, [Approach]);
        assert_eq!(kinds(100, &[(80, 102, 79, 90)]).0, [Rejection]);
        assert_eq!(kinds(100, &[(80, 100, 79, 90)]).0, [Rejection], "touching the level exactly is a touch");
        assert_eq!(kinds(100, &[(80, 102, 79, 99)]).0, [WickOnly], "through it but closing right at it");
        let (k, l) = kinds(100, &[(90, 105, 89, 104), (104, 110, 103, 109), (109, 112, 108, 110), (110, 111, 99, 108)]);
        assert_eq!(k, [Break, Acceptance, Retest]);
        assert_eq!((l.status, l.invalidated_at), (LevelStatus::Flipped, Some(2)));
        // One close beyond that does not hold is two breaks and never an acceptance.
        let (k, l) = kinds(100, &[(90, 105, 89, 104), (104, 105, 90, 92)]);
        assert_eq!((k, l.invalidated_at), (vec![Break, Break], None));
    }

    #[test]
    fn support_and_resistance_mirror() {
        let up = [(80, 85, 79, 84), (84, 103, 84, 90), (90, 105, 89, 104), (104, 110, 103, 109), (109, 110, 99, 107)];
        let down: Vec<_> = up.iter().map(|(o, h, l, c)| (200 - o, 200 - l, 200 - h, 200 - c)).collect();
        assert_eq!(kinds(100, &up).0, kinds(100, &down).0);
    }

    #[test]
    fn round_steps_fit_the_market() {
        assert_eq!(round_step(400_000), 2_000); // gold at 4,000.00: every 20.00
        assert_eq!(round_step(150_000), 1_000); // dollar yen at 150.000: every 1.000
        assert_eq!(round_step(1), 1);
        assert!(round_step(i64::MAX) > 0);
    }

    #[test]
    fn close_levels_merge_and_keep_both_names() {
        let inst = crate::testkit::gold();
        let mut b = LevelBook::new();
        b.set(Key::DayOpen, "a".into(), "Day open".into(), 1_000, 5);
        b.set(Key::PriorDay { high: true }, "b".into(), "Prior day high".into(), 1_020, 9);
        b.set(Key::Round { ticks: 1_100 }, "c".into(), "Round".into(), 1_100, 5);
        b.publish(10, Some(100.0), &inst); // merges below 25 ticks
        assert_eq!(b.published.len(), 2);
        assert_eq!(b.published[0].label, "Prior day high + Day open");
        assert_eq!((b.published[0].kind, b.published[0].created_at), (LevelKind::PriorDayHigh, 9));
        b.dirty = true;
        b.publish(10, Some(60.0), &inst);
        assert_eq!(b.published.len(), 3);
    }
}
