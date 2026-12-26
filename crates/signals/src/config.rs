//! The numbers the engine uses and the rule cards they come from.
use traddy_domain::*;

/// Numbers the engine uses, all taken from rule cards. `SignalConfig::from_cards` reads them.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SignalConfig {
    /// Bars on each side that make a swing.
    pub swing_left: u32,
    pub swing_right: u32,
    /// Bar length for indication (15 minutes) and for confirmation (5 minutes).
    pub structure_tf: Tf,
    pub confirm_tf: Tf,
    /// Share of the leg the correction must give back, at least and at most.
    pub min_retrace_frac: f64,
    pub max_retrace_frac: f64,
    /// Structure bars allowed for the correction, then for the continuation.
    pub correction_expiry_bars: u32,
    pub continuation_expiry_bars: u32,
    /// High-impact news window in minutes.
    pub news_blackout_min: u32,
    /// Ids of the gating cards that are approved. Proposals need all of them.
    pub approved: Vec<String>,
    /// The gating card ids themselves.
    pub required: Vec<String>,
}

pub const RULE_SWING: &str = "icc.swing";
pub const RULE_INDICATION: &str = "icc.indication";
pub const RULE_CORRECTION: &str = "icc.correction";
pub const RULE_CONTINUATION: &str = "icc.continuation";
pub const RULE_INVALIDATION: &str = "icc.invalidation";
pub const RULE_EXPIRY: &str = "icc.expiry";
/// Needed for shorts only, on top of the six above.
pub const RULE_BEARISH: &str = "icc.bearish";
/// Sets the news window. It protects even while it is a draft, so it does not gate anything.
pub const RULE_NEWS: &str = "icc.news_blackout";

const REQUIRED: [&str; 6] = [RULE_SWING, RULE_INDICATION, RULE_CORRECTION, RULE_CONTINUATION, RULE_INVALIDATION, RULE_EXPIRY];

impl SignalConfig {
    /// Built-in definitions, none approved.
    pub fn draft() -> Self {
        Self {
            swing_left: 2,
            swing_right: 2,
            structure_tf: Tf::M15,
            confirm_tf: Tf::M5,
            min_retrace_frac: 0.25,
            max_retrace_frac: 0.90,
            correction_expiry_bars: 16,
            continuation_expiry_bars: 12,
            news_blackout_min: 15,
            approved: Vec::new(),
            required: REQUIRED.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// Cards that still need approval before a proposal in this direction. Without a direction, the ones both
    /// directions need.
    pub fn unapproved(&self, direction: Option<Direction>) -> Vec<String> {
        // The built-in six are checked even when `required` was emptied by mistake: an empty list must not
        // mean "nothing to approve".
        let mut need: Vec<&str> = REQUIRED.to_vec();
        need.extend(self.required.iter().map(String::as_str).filter(|r| !REQUIRED.contains(r)));
        if direction == Some(Direction::Short) && !need.contains(&RULE_BEARISH) {
            need.push(RULE_BEARISH);
        }
        need.into_iter().filter(|r| !self.approved.iter().any(|a| a == r)).map(String::from).collect()
    }

    /// The same settings with impossible values replaced, so a damaged stored config cannot stop the engine.
    pub(crate) fn sane(mut self) -> Self {
        let d = Self::draft();
        self.swing_left = self.swing_left.clamp(1, 50);
        self.swing_right = self.swing_right.clamp(1, 50);
        let ok = self.min_retrace_frac > 0.0 && self.max_retrace_frac <= 1.0 && self.min_retrace_frac < self.max_retrace_frac;
        if !ok {
            self.min_retrace_frac = d.min_retrace_frac;
            self.max_retrace_frac = d.max_retrace_frac;
            // The trader approved other numbers than the ones now in use.
            self.approved.retain(|a| a != RULE_CORRECTION);
        }
        self.correction_expiry_bars = self.correction_expiry_bars.clamp(1, 10_000);
        self.continuation_expiry_bars = self.continuation_expiry_bars.clamp(1, 10_000);
        self
    }

    /// The rule cards that define the engine, as drafts for the trader to review.
    pub fn default_cards(now: Ms) -> Vec<RuleCard> {
        let d = Self::draft();
        let p = |key: &str, label: &str, value: f64, min: f64, max: f64, step: f64, unit: &str| CardParam {
            key: key.into(),
            label: label.into(),
            value,
            min,
            max,
            step,
            unit: unit.into(),
            hypothesis: true,
        };
        let card = |id: &str, title: &str, statement: &str, interpretation: &str, params: Vec<CardParam>, counter: &[&str], unclear: &[&str], tests: &[&str]| RuleCard {
            id: id.into(),
            namespace: "ICC".into(),
            title: title.into(),
            statement: statement.into(),
            interpretation: interpretation.into(),
            params,
            evidence: Vec::new(),
            counterexamples: counter.iter().map(|s| s.to_string()).collect(),
            contradicts: Vec::new(),
            ambiguities: unclear.iter().map(|s| s.to_string()).collect(),
            status: CardStatus::Draft,
            reviews: Vec::new(),
            version: 1,
            history: vec![CardVersion { version: 1, at: now, change: "Built-in definition, waiting for review.".into() }],
            gates_proposals: id != RULE_NEWS,
            tests: tests.iter().map(|s| s.to_string()).collect(),
            updated_at: now,
        };
        vec![
            card(
                RULE_SWING,
                "Swing high and swing low",
                "A swing high is higher than the bars before it and is not exceeded by the bars after it. A swing low mirrors it.",
                "The swing exists only from the close of the last bar that confirms it. Nothing earlier may use it.",
                vec![
                    p("swing_left", "Bars before", d.swing_left as f64, 1.0, 10.0, 1.0, "bars"),
                    p("swing_right", "Bars after", d.swing_right as f64, 1.0, 10.0, 1.0, "bars"),
                ],
                &["A high with only one bar after it is not a swing yet.", "Of two equal highs only the first can be the swing."],
                &["How many bars should confirm a swing is an engineering choice, not something a source has stated."],
                &["swing_needs_every_confirming_bar", "nothing_known_at_a_time_changes_later"],
            ),
            card(
                RULE_INDICATION,
                "Indication",
                "A 15-minute candle body closes beyond the last confirmed structural swing that is still unbroken.",
                "Until the 15-minute candle closes, a faster close beyond the swing is only a candidate. A wick that closes back inside is recorded as rejected.",
                vec![],
                &["The wick pierces the swing and the candle closes back inside."],
                &["Whether a very small close beyond the swing should count is not settled."],
                &["wick_only_break_is_never_an_indication", "textbook_wave_walks_every_state"],
            ),
            card(
                RULE_CORRECTION,
                "Correction",
                "After the indication, price gives back part of the leg without erasing it.",
                "The leg runs from the origin swing to the furthest price reached. Entry on the first impulse is never allowed.",
                vec![
                    p("min_retrace_frac", "Least given back", d.min_retrace_frac, 0.05, 0.60, 0.01, "of the leg"),
                    p("max_retrace_frac", "Most given back", d.max_retrace_frac, 0.61, 1.0, 0.01, "of the leg"),
                ],
                &["A shallow pause that resumes at once.", "A pullback that erases almost the whole leg."],
                &["Both limits are hypotheses to be tested on held-out data."],
                &["shallow_pullback_is_incomplete", "deep_pullback_ends_the_wave"],
            ),
            card(
                RULE_CONTINUATION,
                "Continuation",
                "A 5-minute candle body closes back in the direction of the indication, beyond the last 5-minute swing formed during the correction.",
                "For a long this swing is the last lower high. The candle must be closed. If a later 5-minute body closes beyond the end of the correction, the confirmation has failed.",
                vec![],
                &["The 5-minute candle trades beyond the swing but has not closed.", "Price turns without forming a 5-minute swing first."],
                &["What to do when the correction forms no 5-minute swing: the engine waits."],
                &["trigger_wick_does_not_confirm", "failed_confirmation_ends_the_wave"],
            ),
            card(
                RULE_INVALIDATION,
                "Invalidation",
                "A 15-minute body close beyond the origin swing, or an indication in the other direction, ends the wave.",
                "The engine then abstains for at least one 15-minute candle before it looks for a new wave.",
                vec![],
                &["A wick beyond the origin that closes back inside does not end the wave by this rule."],
                &[],
                &["opposite_break_abstains"],
            ),
            card(
                RULE_EXPIRY,
                "Expiry",
                "A correction or a continuation that takes too long is no longer the same wave.",
                "Counted in 15-minute candles after the indication, then after the correction was seen. A confirmed wave stays usable for the second count in 5-minute candles.",
                vec![
                    p("correction_expiry_bars", "Candles for the correction", d.correction_expiry_bars as f64, 2.0, 96.0, 1.0, "bars"),
                    p("continuation_expiry_bars", "Candles for the continuation", d.continuation_expiry_bars as f64, 2.0, 96.0, 1.0, "bars"),
                ],
                &[],
                &["How long a confirmed wave may wait for a decision is an engineering choice."],
                &["correction_that_never_comes_expires", "confirmed_wave_expires_when_ignored"],
            ),
            card(
                RULE_BEARISH,
                "Bearish mirror image",
                "The same rules apply to falling waves with highs and lows exchanged.",
                "Kept as its own card because a rule shown for rising waves is not proof for falling ones. Until it is approved, falling waves are tracked and never proposed.",
                vec![],
                &[],
                &["Whether the source material teaches the mirror image has to be checked by the trader."],
                &["mirrored_prices_mirror_the_wave", "shorts_need_the_bearish_card"],
            ),
            card(
                RULE_NEWS,
                "News window",
                "No new trade close to a scheduled high-impact release.",
                "The window counts on both sides of the release. It protects from the start, approved or not.",
                vec![p("news_blackout_min", "Minutes on each side", d.news_blackout_min as f64, 0.0, 240.0, 1.0, "minutes")],
                &[],
                &["The right length differs between releases."],
                &["blackout_and_stale_data_veto"],
            ),
        ]
    }

    /// Reads parameters and approvals from the stored cards. Anything missing stays unapproved.
    pub fn from_cards(cards: &[RuleCard]) -> Self {
        let mut out = Self::draft();
        for built_in in Self::default_cards(0) {
            // Several versions of one card can be stored: the approved one decides, else the newest.
            let found = cards.iter().filter(|c| c.id == built_in.id).max_by_key(|c| (c.status == CardStatus::Approved, c.version));
            let Some(card) = found else { continue };
            let mut complete = true;
            for wanted in &built_in.params {
                match card.params.iter().find(|p| p.key == wanted.key).and_then(clamped) {
                    Some(v) => out.set(&wanted.key, v),
                    None => complete = false,
                }
            }
            // A card whose number is missing or unreadable cannot vouch for the default used instead.
            if complete && card.status == CardStatus::Approved {
                out.approved.push(card.id.clone());
            }
        }
        out.sane()
    }

    fn set(&mut self, key: &str, v: f64) {
        let whole = v.round().max(0.0) as u32;
        match key {
            "swing_left" => self.swing_left = whole,
            "swing_right" => self.swing_right = whole,
            "min_retrace_frac" => self.min_retrace_frac = v,
            "max_retrace_frac" => self.max_retrace_frac = v,
            "correction_expiry_bars" => self.correction_expiry_bars = whole,
            "continuation_expiry_bars" => self.continuation_expiry_bars = whole,
            "news_blackout_min" => self.news_blackout_min = whole,
            _ => {}
        }
    }
}

/// `f64::clamp` panics on NaN or crossed limits, and stored cards can hold both.
fn clamped(p: &CardParam) -> Option<f64> {
    let fine = p.value.is_finite() && p.min.is_finite() && p.max.is_finite() && p.min <= p.max;
    fine.then(|| p.value.clamp(p.min, p.max))
}
