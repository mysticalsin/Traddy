//! The wave state machine: indication, correction, continuation, and every way a wave can fail.
//!
//! Prices are compared as `sign * ticks`, so "higher" always means "further in the wave's direction" and the
//! bearish case is the exact mirror image, not a second implementation.
use crate::config::*;
use crate::series::{push_bounded, tail};
use crate::swings::RawSwing;
use crate::text::{beyond, price, side_word, tf_word};
use traddy_domain::*;

const KEEP_WAVES: usize = 200;
const KEEP_REJECTED: usize = 50;
const KEEP_TRANSITIONS: usize = 64;
const KEEP_UNBROKEN: usize = 50;
/// Structure bars before the averages mean anything.
const MIN_HISTORY: u32 = 15;

/// The wave being tracked, in ticks.
#[derive(Debug, Clone)]
struct Active {
    dir: Direction,
    origin: (Ms, i64),
    broken: RawSwing,
    indicated: (Ms, i64),
    extreme: (Ms, i64),
    /// Furthest point against the wave since the extreme.
    correction: Option<(Ms, i64)>,
    /// Latest confirm-bar swing formed during the correction.
    trigger: Option<i64>,
    /// Confirm bars since the extreme.
    since_extreme: u32,
    /// Structure bars since the indication, then since the correction was first deep enough.
    bars: u32,
    bars_after: u32,
    observed_once: bool,
    confirmed: Option<(Ms, i64)>,
    /// Confirm bars since confirmation.
    usable_for: u32,
}

impl Active {
    fn v(&self, ticks: i64) -> i64 {
        ticks * self.dir.sign()
    }
    fn leg(&self) -> f64 {
        (self.v(self.extreme.1) - self.v(self.origin.1)) as f64
    }
    fn retrace(&self) -> f64 {
        let back = self.correction.map_or(0, |c| self.v(self.extreme.1) - self.v(c.1)).max(0) as f64;
        if self.leg() > 0.0 { back / self.leg() } else { 0.0 }
    }
}

/// Furthest point of a bar with the direction, and against it.
fn front(dir: Direction, b: &Bar) -> i64 {
    if dir == Direction::Long { b.h } else { b.l }
}
fn back(dir: Direction, b: &Bar) -> i64 {
    if dir == Direction::Long { b.l } else { b.h }
}

pub(crate) struct WaveTracker {
    cfg: SignalConfig,
    inst: Instrument,
    snap: WaveSnapshot,
    /// Confirmed structure swings no body has closed beyond yet, oldest first: highs, lows.
    unbroken: [Vec<RawSwing>; 2],
    active: Option<Active>,
    confirmed: Vec<WaveLeg>,
    /// Structure bars still needed before an abstention can end.
    abstain_left: u32,
    in_gap: bool,
    history: u32,
    seq: u32,
    now: Ms,
    out: Vec<WaveTransition>,
}

impl WaveTracker {
    pub fn new(inst: &Instrument, cfg: &SignalConfig, usable: bool) -> Self {
        let mut w = Self {
            cfg: cfg.clone(),
            inst: inst.clone(),
            snap: WaveSnapshot {
                state: WaveState::Unknown,
                direction: None,
                since: 0,
                leg: None,
                transitions: Vec::new(),
                abstain_reasons: Vec::new(),
                rejected: Vec::new(),
                next: String::new(),
                unapproved_rules: cfg.unapproved(None),
            },
            unbroken: [Vec::new(), Vec::new()],
            active: None,
            confirmed: Vec::new(),
            abstain_left: 0,
            in_gap: false,
            history: 0,
            seq: 0,
            now: 0,
            out: Vec::new(),
        };
        w.snap.next = if usable {
            w.next_sentence()
        } else {
            format!("Waves need {} bars or shorter. Load finer data for this market.", tf_word(cfg.confirm_tf))
        };
        w
    }

    pub fn snapshot(&self) -> &WaveSnapshot {
        &self.snap
    }
    pub fn confirmed(&self) -> &[WaveLeg] {
        tail(&self.confirmed, KEEP_WAVES)
    }
    pub fn in_gap(&self) -> bool {
        self.in_gap
    }
    /// Price range the market is held by: last unbroken high and low.
    pub fn range(&self) -> (Option<i64>, Option<i64>) {
        (self.unbroken[0].last().map(|s| s.ticks), self.unbroken[1].last().map(|s| s.ticks))
    }
    /// Wave start, for deciding which level reactions belong to it.
    pub fn origin_t(&self) -> Option<Ms> {
        self.active.as_ref().map(|a| a.origin.0)
    }
    /// The transitions since the last call.
    pub fn drain(&mut self) -> Vec<WaveTransition> {
        std::mem::take(&mut self.out)
    }
    fn p(&self, ticks: i64) -> String {
        price(&self.inst, ticks)
    }

    // ----- events ---------------------------------------------------------------------------------------

    /// Data is missing between two instants, noticed at the close of the bar after it. Whatever was forming cannot be judged any more.
    pub fn on_gap(&mut self, from: Ms, to: Ms, now: Ms) {
        self.now = now;
        self.unbroken = [Vec::new(), Vec::new()];
        self.abstain_left = self.cfg.swing_left + self.cfg.swing_right + 1;
        self.in_gap = true;
        let reason = format!("Price data is missing from {} to {} UTC.", iso_minute(from), iso_minute(to));
        if let Some(a) = &self.active {
            let (dir, at) = (a.dir, a.confirmed.map_or(a.extreme.1, |c| c.1));
            self.reject(RejectKind::StaleData, Some(dir), at, reason.clone());
        }
        self.active = None;
        if self.snap.state == WaveState::Abstain {
            self.snap.abstain_reasons.push(reason);
        } else if self.snap.state != WaveState::Unknown {
            self.abstain(RULE_INVALIDATION, reason, None);
        }
        self.refresh();
    }

    /// A closed confirm bar (5 minutes).
    pub fn on_confirm(&mut self, bar: &Bar, swings: &[Option<RawSwing>; 2], now: Ms) {
        self.now = now;
        match (self.snap.state, self.active.is_some()) {
            (WaveState::RangeOrNoise, _) => {
                for dir in [Direction::Long, Direction::Short] {
                    if let Some(s) = self.front_swing(dir)
                        && (bar.c - s.ticks) * dir.sign() > 0
                    {
                        self.candidate(dir, bar.c, s.ticks);
                        break;
                    }
                }
            }
            (_, true) => self.advance(bar, swings),
            _ => return,
        }
        self.refresh();
    }

    /// A closed structure bar (15 minutes). `structure` and `confirm` are the bars kept so far, this one included.
    pub fn on_structure(&mut self, bar: &Bar, swings: &[Option<RawSwing>; 2], structure: &[Bar], confirm: &[Bar], now: Ms) {
        self.now = now;
        self.history = self.history.saturating_add(1);
        for s in swings.iter().flatten() {
            let stack = &mut self.unbroken[usize::from(s.kind == SwingKind::Low)];
            stack.push(*s);
            if stack.len() > KEEP_UNBROKEN {
                stack.remove(0);
            }
        }
        if self.active.is_some() {
            self.check_end(bar);
            self.refresh();
            return;
        }
        match self.snap.state {
            WaveState::Unknown => {
                self.abstain_left = self.abstain_left.saturating_sub(1);
                self.in_gap &= self.abstain_left > 0;
                self.consume(bar.c);
                if self.history >= MIN_HISTORY && self.unbroken.iter().all(|u| !u.is_empty()) {
                    self.go(WaveState::RangeOrNoise, None, RULE_SWING, "There is a confirmed swing high and low to measure against.".into(), Some(bar.c));
                }
                self.refresh();
                return;
            }
            WaveState::Abstain => {
                if self.snap.since == now {
                    // The abstention began on a faster candle at this same instant; this candle is part of it.
                    self.refresh();
                    return;
                }
                self.abstain_left = self.abstain_left.saturating_sub(1);
                if self.abstain_left > 0 {
                    self.refresh();
                    return;
                }
                self.in_gap = false;
                self.go(WaveState::RangeOrNoise, None, RULE_SWING, "The reason to abstain has passed. Looking for a new wave.".into(), Some(bar.c));
            }
            _ => {}
        }
        self.look_for_indication(bar, structure, confirm);
        self.refresh();
    }

    /// Records a proposal. Refused, with the reason on record, while a rule card lacks approval.
    pub fn mark_proposed(&mut self) -> Option<WaveTransition> {
        if self.snap.state != WaveState::WaveConfirmed {
            return None;
        }
        let (dir, close) = self.active.as_ref().and_then(|a| Some((a.dir, a.confirmed?.1)))?;
        let missing = self.cfg.unapproved(Some(dir));
        if !missing.is_empty() {
            self.reject(RejectKind::RuleNotApproved, Some(dir), close, format!("Not proposed. These rule cards are not approved: {}.", missing.join(", ")));
            return None;
        }
        self.go(WaveState::PaperProposal, Some(dir), RULE_CONTINUATION, "A paper proposal was made for this wave.".into(), Some(close));
        self.refresh();
        self.out.pop()
    }

    // ----- rules ----------------------------------------------------------------------------------------

    /// Last confirmed, still unbroken swing in front of a move in `dir`.
    fn front_swing(&self, dir: Direction) -> Option<RawSwing> {
        self.unbroken[usize::from(dir == Direction::Short)].last().copied()
    }

    /// Forgets swings this body closed beyond.
    fn consume(&mut self, close: i64) {
        self.unbroken[0].retain(|s| close <= s.ticks);
        self.unbroken[1].retain(|s| close >= s.ticks);
    }

    fn candidate(&mut self, dir: Direction, close: i64, swing: i64) {
        self.snap.transitions.clear();
        self.snap.abstain_reasons.clear();
        let why = format!(
            "A {} candle closed {} the swing at {}. The {} candle has to close there too.",
            tf_word(self.cfg.confirm_tf),
            beyond(dir),
            self.p(swing),
            tf_word(self.cfg.structure_tf)
        );
        self.go(WaveState::IndicationCandidate, Some(dir), RULE_INDICATION, why, Some(close));
    }

    fn look_for_indication(&mut self, bar: &Bar, structure: &[Bar], confirm: &[Bar]) {
        for dir in [Direction::Long, Direction::Short] {
            let Some(s) = self.front_swing(dir) else { continue };
            if (bar.c - s.ticks) * dir.sign() > 0 {
                let candidate = self.snap.state == WaveState::IndicationCandidate;
                if candidate && self.snap.direction != Some(dir) {
                    self.back_to_range(bar.c);
                }
                if self.snap.state != WaveState::IndicationCandidate {
                    self.candidate(dir, bar.c, s.ticks);
                }
                self.indicate(dir, s, bar, structure, confirm);
                self.consume(bar.c);
                return;
            }
        }
        for dir in [Direction::Long, Direction::Short] {
            if let Some(s) = self.front_swing(dir)
                && (front(dir, bar) - s.ticks) * dir.sign() > 0
            {
                let why = format!(
                    "The {} candle reached {} but closed at {}, back inside the swing at {}. A wick is not a break.",
                    tf_word(self.cfg.structure_tf),
                    self.p(front(dir, bar)),
                    self.p(bar.c),
                    self.p(s.ticks)
                );
                self.reject(RejectKind::WickOnlyBreak, Some(dir), front(dir, bar), why);
            }
        }
        if self.snap.state == WaveState::IndicationCandidate {
            self.back_to_range(bar.c);
        }
    }

    fn back_to_range(&mut self, close: i64) {
        let why = format!("The {} candle closed back inside. No indication.", tf_word(self.cfg.structure_tf));
        self.go(WaveState::RangeOrNoise, None, RULE_INDICATION, why, Some(close));
    }

    fn indicate(&mut self, dir: Direction, broken: RawSwing, bar: &Bar, structure: &[Bar], confirm: &[Bar]) {
        // The move started at the furthest point against it since the broken swing.
        let mut origin = (bar.t, back(dir, bar));
        for b in structure.iter().rev().take_while(|b| b.t > broken.t) {
            if (back(dir, b) - origin.1) * dir.sign() < 0 {
                origin = (b.t, back(dir, b));
            }
        }
        // The extreme is timed on confirm bars, so that the correction starts right after it.
        let mut extreme = (bar.t, front(dir, bar));
        for b in confirm.iter().rev().take_while(|b| b.t >= origin.0) {
            let f = front(dir, b);
            if f == extreme.1 && b.t > extreme.0 || (f - extreme.1) * dir.sign() > 0 {
                extreme = (b.t, f);
            }
        }
        self.active = Some(Active {
            dir,
            origin,
            broken,
            indicated: (self.now, bar.c),
            extreme,
            correction: None,
            trigger: None,
            since_extreme: 0,
            bars: 0,
            bars_after: 0,
            observed_once: false,
            confirmed: None,
            usable_for: 0,
        });
        let why = format!(
            "The {} candle body closed at {}, {} the swing at {}. That is the indication, not the entry.",
            tf_word(self.cfg.structure_tf),
            self.p(bar.c),
            beyond(dir),
            self.p(broken.ticks)
        );
        self.go(WaveState::IndicationConfirmed, Some(dir), RULE_INDICATION, why, Some(bar.c));
    }

    /// Correction and continuation, one confirm bar at a time.
    fn advance(&mut self, bar: &Bar, swings: &[Option<RawSwing>; 2]) {
        let Some(mut a) = self.active.take() else { return };
        let (dir, sign) = (a.dir, a.dir.sign());
        if a.confirmed.is_some() {
            a.usable_for += 1;
            let end = a.correction.map_or(a.origin.1, |c| c.1);
            if (bar.c - end) * sign < 0 {
                let why = format!("A {} candle closed at {}, beyond the end of the correction at {}. The confirmation failed.", tf_word(self.cfg.confirm_tf), self.p(bar.c), self.p(end));
                self.fail(RejectKind::FailedConfirmation, RULE_CONTINUATION, dir, why, bar.c);
            } else if a.usable_for >= self.cfg.continuation_expiry_bars {
                self.expire_confirmed(dir, bar.c);
            } else {
                self.active = Some(a);
            }
            return;
        }
        if self.snap.state == WaveState::IndicationConfirmed {
            self.go(WaveState::CorrectionPending, Some(dir), RULE_CORRECTION, "The first impulse is never an entry. Waiting for a correction.".into(), Some(bar.c));
        }
        for s in swings.iter().flatten() {
            let in_front = (s.kind == SwingKind::High) == (dir == Direction::Long);
            if in_front && s.t > a.extreme.0 && (s.ticks - a.extreme.1) * sign < 0 {
                a.trigger = Some(s.ticks);
            }
        }
        a.since_extreme = a.since_extreme.saturating_add(1);
        let low = back(dir, bar);
        if a.correction.is_none_or(|c| (low - c.1) * sign < 0) {
            a.correction = Some((bar.t, low));
        }
        let frac = a.retrace();
        if frac > self.cfg.max_retrace_frac {
            let why = format!("The pullback gave back {:.0}% of the leg, more than the {:.0}% allowed. The impulse is erased.", frac * 100.0, self.cfg.max_retrace_frac * 100.0);
            self.fail(RejectKind::DeepCorrection, RULE_CORRECTION, dir, why, low);
            return;
        }
        if frac >= self.cfg.min_retrace_frac && self.snap.state == WaveState::CorrectionPending {
            a.observed_once = true;
            let why = format!("Price gave back {:.0}% of the leg, down to the allowed zone at {}.", frac * 100.0, self.p(low));
            let why = if dir == Direction::Short { why.replace("down to", "up to") } else { why };
            self.go(WaveState::CorrectionObserved, Some(dir), RULE_CORRECTION, why, Some(low));
        }
        if self.snap.state == WaveState::CorrectionObserved
            && let Some(t) = a.trigger
        {
            let why = format!("The correction formed a {} swing at {}. A close beyond it confirms the continuation.", tf_word(self.cfg.confirm_tf), self.p(t));
            self.go(WaveState::ContinuationPending, Some(dir), RULE_CONTINUATION, why, Some(t));
        }
        let line = a.trigger.unwrap_or(a.extreme.1);
        if (bar.c - line) * sign > 0 {
            if self.snap.state == WaveState::ContinuationPending {
                a.confirmed = Some((self.now, bar.c));
                let why = format!("A {} candle body closed at {}, {} {}. The wave is confirmed.", tf_word(self.cfg.confirm_tf), self.p(bar.c), beyond(dir), self.p(line));
                self.active = Some(a);
                self.go(WaveState::WaveConfirmed, Some(dir), RULE_CONTINUATION, why, Some(bar.c));
                self.on_confirmed(dir, bar.c);
                return;
            }
            if self.snap.state == WaveState::CorrectionPending && a.since_extreme > self.cfg.swing_right {
                let why = format!("Price resumed after giving back only {:.0}% of the leg. At least {:.0}% is needed.", frac * 100.0, self.cfg.min_retrace_frac * 100.0);
                self.reject(RejectKind::IncompleteCorrection, Some(dir), bar.c, why);
                a.trigger = None;
            }
        }
        let high = front(dir, bar);
        if (high - a.extreme.1) * sign > 0 {
            // The leg grew, so what looked like the correction was part of the impulse.
            a.extreme = (bar.t, high);
            a.correction = None;
            a.trigger = None;
            a.since_extreme = 0;
            if self.snap.state != WaveState::CorrectionPending {
                let why = format!("Price reached a new extreme at {} without a confirming close. The correction starts again.", self.p(high));
                self.go(WaveState::CorrectionPending, Some(dir), RULE_CORRECTION, why, Some(high));
            }
        }
        self.active = Some(a);
    }

    fn on_confirmed(&mut self, dir: Direction, close: i64) {
        self.refresh();
        if let Some(leg) = self.snap.leg.clone() {
            push_bounded(&mut self.confirmed, leg, KEEP_WAVES);
        }
        let missing = self.cfg.unapproved(Some(dir));
        if !missing.is_empty() {
            let why = format!("The wave is confirmed but cannot be proposed. These rule cards are not approved: {}.", missing.join(", "));
            self.reject(RejectKind::RuleNotApproved, Some(dir), close, why);
        }
    }

    /// Invalidation and expiry, one structure bar at a time.
    fn check_end(&mut self, bar: &Bar) {
        let Some(mut a) = self.active.take() else { return };
        let (dir, sign) = (a.dir, a.dir.sign());
        let tf = tf_word(self.cfg.structure_tf);
        if (bar.c - a.origin.1) * sign < 0 {
            let why = format!("The {tf} candle body closed at {}, beyond the origin at {}. The wave is over.", self.p(bar.c), self.p(a.origin.1));
            return self.fail(RejectKind::Opposed, RULE_INVALIDATION, dir, why, bar.c);
        }
        if let Some(s) = self.front_swing(dir.flip())
            && (bar.c - s.ticks) * sign < 0
        {
            // The opposing swing stays on the list: if the next candle also closes beyond it, that is an
            // indication of its own. One candle that contradicts a wave is a reason to stand aside first.
            let why = format!("The {tf} candle body closed at {}, beyond the opposite swing at {}. Two directions contradict each other.", self.p(bar.c), self.p(s.ticks));
            return self.fail(RejectKind::Opposed, RULE_INVALIDATION, dir, why, bar.c);
        }
        self.consume(bar.c);
        if a.confirmed.is_none() {
            let expired = if a.observed_once {
                a.bars_after += 1;
                (a.bars_after >= self.cfg.continuation_expiry_bars).then_some((a.bars_after, "without a confirmed continuation"))
            } else {
                a.bars += 1;
                (a.bars >= self.cfg.correction_expiry_bars).then_some((a.bars, "without a large enough correction"))
            };
            if let Some((n, what)) = expired {
                let why = format!("{n} candles of {} minutes passed {what}. The setup expired.", self.cfg.structure_tf.minutes());
                return self.fail(RejectKind::Expired, RULE_EXPIRY, dir, why, bar.c);
            }
        }
        self.active = Some(a);
    }

    fn expire_confirmed(&mut self, dir: Direction, close: i64) {
        if self.snap.state == WaveState::PaperProposal {
            // A proposal was made: the cycle is complete and nothing went wrong.
            self.go(WaveState::RangeOrNoise, None, RULE_EXPIRY, "The proposed wave has run its course. Looking for a new one.".into(), Some(close));
            return;
        }
        let why = format!("{} candles of {} minutes passed since the confirmation and nobody acted. It is too late to enter this wave.", self.cfg.continuation_expiry_bars, self.cfg.confirm_tf.minutes());
        self.fail(RejectKind::Expired, RULE_EXPIRY, dir, why, close);
    }

    // ----- bookkeeping ----------------------------------------------------------------------------------

    fn fail(&mut self, kind: RejectKind, rule: &str, dir: Direction, why: String, at: i64) {
        self.active = None;
        self.reject(kind, Some(dir), at, why.clone());
        self.abstain_left = 1;
        self.abstain(rule, why, Some(at));
    }

    fn abstain(&mut self, rule: &str, why: String, at: Option<i64>) {
        self.snap.abstain_reasons = vec![why.clone()];
        self.go(WaveState::Abstain, None, rule, why, at);
    }

    fn reject(&mut self, kind: RejectKind, direction: Option<Direction>, at: i64, reason: String) {
        self.snap.rejected.insert(0, RejectedSetup { at: self.now, kind, direction, price: self.inst.to_price(at), reason });
        self.snap.rejected.truncate(KEEP_REJECTED);
    }

    fn go(&mut self, to: WaveState, direction: Option<Direction>, rule: &str, reason: String, at: Option<i64>) {
        self.seq = self.seq.wrapping_add(1);
        let t = WaveTransition {
            seq: self.seq,
            at: self.now,
            from: self.snap.state,
            to,
            // An ending names the wave it ended.
            direction: direction.or(self.snap.direction),
            rule_id: rule.into(),
            reason,
            price: at.map(|p| self.inst.to_price(p)),
        };
        self.snap.state = to;
        self.snap.direction = direction;
        self.snap.since = self.now;
        if self.snap.transitions.len() >= KEEP_TRANSITIONS {
            self.snap.transitions.remove(0);
        }
        self.snap.transitions.push(t.clone());
        self.out.push(t);
    }

    fn refresh(&mut self) {
        self.snap.leg = self.active.as_ref().map(|a| self.leg(a));
        self.snap.unapproved_rules = self.cfg.unapproved(self.snap.direction);
        self.snap.next = self.next_sentence();
    }

    fn leg(&self, a: &Active) -> WaveLeg {
        let px = |t: i64| self.inst.to_price(t);
        let left = |used: u32, of: u32, tf: Tf| of.saturating_sub(used) as i64 * tf.ms();
        let expires = if a.confirmed.is_some() {
            left(a.usable_for, self.cfg.continuation_expiry_bars, self.cfg.confirm_tf)
        } else if a.observed_once {
            left(a.bars_after, self.cfg.continuation_expiry_bars, self.cfg.structure_tf)
        } else {
            left(a.bars, self.cfg.correction_expiry_bars, self.cfg.structure_tf)
        };
        // Expiry counts candles, so a closed market moves this estimate later. It ends on a candle's close.
        let step = if a.confirmed.is_some() { self.cfg.confirm_tf } else { self.cfg.structure_tf }.ms();
        let anchor = self.now.div_euclid(step) * step;
        WaveLeg {
            direction: a.dir,
            origin_t: a.origin.0,
            origin_price: px(a.origin.1),
            broken_swing_t: a.broken.t,
            broken_swing_price: px(a.broken.ticks),
            indication_at: a.indicated.0,
            indication_close: px(a.indicated.1),
            extreme_t: a.extreme.0,
            extreme_price: px(a.extreme.1),
            correction_t: a.correction.map(|c| c.0),
            correction_price: a.correction.map(|c| px(c.1)),
            retrace_frac: a.correction.map(|_| a.retrace()),
            trigger_price: a.trigger.map(px),
            confirmed_at: a.confirmed.map(|c| c.0),
            confirmed_close: a.confirmed.map(|c| px(c.1)),
            invalidation_price: px(a.origin.1),
            expires_at: Some(anchor + expires),
        }
    }

    fn next_sentence(&self) -> String {
        let (s, c) = (tf_word(self.cfg.structure_tf), tf_word(self.cfg.confirm_tf));
        let a = self.active.as_ref();
        match self.snap.state {
            WaveState::Unknown => format!("Waiting for enough history: a confirmed {s} swing high and swing low."),
            WaveState::RangeOrNoise => match self.range() {
                (Some(h), Some(l)) => format!("Waiting for a {s} close above {} or below {}.", self.p(h), self.p(l)),
                (Some(h), None) => format!("Waiting for a {s} close above {}, or for a new swing low.", self.p(h)),
                (None, Some(l)) => format!("Waiting for a {s} close below {}, or for a new swing high.", self.p(l)),
                (None, None) => format!("Waiting for a new confirmed {s} swing."),
            },
            WaveState::IndicationCandidate => {
                let dir = self.snap.direction.unwrap_or(Direction::Long);
                let at = self.front_swing(dir).map_or_else(|| "the swing".into(), |w| self.p(w.ticks));
                format!("Waiting for the {s} candle to close {} {at}.", beyond(dir))
            }
            WaveState::IndicationConfirmed | WaveState::CorrectionPending => a.map_or_else(String::new, |a| {
                let depth = a.v(a.extreme.1) as f64 - a.leg() * self.cfg.min_retrace_frac;
                // Rounded away from the extreme: the sentence must not name a price that is one tick too shallow.
                let at = depth.floor() as i64 * a.dir.sign();
                format!("Waiting for a correction to {} or {}.", self.p(at), if a.dir == Direction::Long { "lower" } else { "higher" })
            }),
            WaveState::CorrectionObserved => format!("Waiting for a {c} swing to form inside the correction."),
            WaveState::ContinuationPending => a.and_then(|a| Some((a.dir, a.trigger?))).map_or_else(String::new, |(d, t)| format!("Waiting for a {c} close {} {}.", beyond(d), self.p(t))),
            WaveState::WaveConfirmed => {
                let missing = &self.snap.unapproved_rules;
                let dir = self.snap.direction.unwrap_or(Direction::Long);
                if missing.is_empty() {
                    format!("The {} wave is confirmed. Decide before it expires, or let it pass.", side_word(dir))
                } else {
                    format!("The {} wave is confirmed, but these rule cards need approval first: {}.", side_word(dir), missing.join(", "))
                }
            }
            WaveState::PaperProposal => "A paper proposal was made. Waiting for the wave to finish.".into(),
            WaveState::Abstain => format!("Standing aside for {} more {s} {}.", self.abstain_left.max(1), if self.abstain_left > 1 { "candles" } else { "candle" }),
        }
    }
}
