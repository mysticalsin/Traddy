//! Course-Grounded ICC Wave State Machine.
//!
//! Enforces every mandatory invariant from CLI_AND_WAVE_SPEC.md, CONFLUENCE_ENGINE.md,
//! and Tony's recovered ICC Operational Manual:
//! - Closed-bar confirmation only (unclosed bars rejected)
//! - Explicit approved rules required (blocks unverified namespaces)
//! - No-Trade Zone abstention while inside active swing bounds
//! - 15m candle BODY close beyond structural swing ("Boss") for Indication; wick-only breaks REJECTED
//! - Pullback / Correction into FVG or discount/premium zone (never enter on initial impulse!)
//! - 5m Continuation CHoCH inside London/NY volume window
//! - Structural stop-loss anchored strictly behind Local Creator
//! - Rejected setups tracked as first-class evidence; no LLM may override state transitions.

use crate::rules::RuleRegistry;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use traddy_domain::{classify_session, is_icc_volume_window, Candle, Side, Timeframe, WaveConfig};
use traddy_indicators::{CausalSwingDetector, FairValueGap, FvgDetector, SwingKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WaveState {
    Unknown,
    RangeOrNoise,
    NoTradeZone,
    LevelApproach,
    Reaction,
    IndicationCandidate,
    IndicationConfirmed,
    CorrectionPending,
    CorrectionObserved,
    ContinuationPending,
    WaveConfirmed,
    PaperCandidate,
    Abstain,
    Invalidated,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveTransition {
    pub timestamp_ms: i64,
    pub from: WaveState,
    pub to: WaveState,
    pub reason: String,
    pub source_rule_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RejectedSetup {
    pub id: String,
    pub symbol: String,
    pub timestamp_ms: i64,
    pub direction: Option<Side>,
    pub rejection_code: String,
    pub detail: String,
    pub source_rule_id: String,
    pub price_at_rejection: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveSetupProposal {
    pub id: String,
    pub symbol: String,
    pub timestamp_ms: i64,
    pub side: Side,
    pub entry_price: Decimal,
    pub structural_stop_loss: Decimal,
    pub tp1_price: Decimal,
    pub tp2_runner_target: Decimal,
    pub rr_ratio_tp2: Decimal,
    pub indication_bos_level: Decimal,
    pub original_creator_level: Decimal,
    pub local_creator_level: Decimal,
    pub fvg_id: Option<String>,
    pub source_rule_ids: Vec<String>,
}

#[derive(Debug, Clone)]
struct ActiveIndication {
    side: Side,
    bos_level: Decimal,
    original_creator: Decimal,
    impulse_extreme: Decimal,
    confirmed_at_ms: i64,
    bars_since_indication: usize,
    correction_extreme: Option<Decimal>,
    correction_choch_trigger: Option<Decimal>,
    matched_fvg_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WaveStateMachine {
    pub symbol: String,
    pub config: WaveConfig,
    pub state: WaveState,
    m15_swings: CausalSwingDetector,
    m5_swings: CausalSwingDetector,
    m15_fvg: FvgDetector,
    active: Option<ActiveIndication>,
    last_m15_close_ms: Option<i64>,
    last_m5_close_ms: Option<i64>,
    pub transitions: Vec<WaveTransition>,
    pub rejected_setups: Vec<RejectedSetup>,
    pub proposals: Vec<WaveSetupProposal>,
    seq: u64,
}

impl WaveStateMachine {
    pub fn new(symbol: &str, config: WaveConfig) -> Self {
        Self {
            symbol: symbol.to_string(),
            config,
            state: WaveState::Unknown,
            m15_swings: CausalSwingDetector::new(2, 2),
            m5_swings: CausalSwingDetector::new(2, 2),
            m15_fvg: FvgDetector::default(),
            active: None,
            last_m15_close_ms: None,
            last_m5_close_ms: None,
            transitions: Vec::new(),
            rejected_setups: Vec::new(),
            proposals: Vec::new(),
            seq: 0,
        }
    }

    fn transition(&mut self, ts: i64, to: WaveState, reason: impl Into<String>, rule_id: &str) {
        if self.state != to {
            let from = self.state;
            self.state = to;
            self.transitions.push(WaveTransition {
                timestamp_ms: ts,
                from,
                to,
                reason: reason.into(),
                source_rule_id: rule_id.to_string(),
            });
        }
    }

    fn record_rejection(
        &mut self,
        ts: i64,
        side: Option<Side>,
        code: &str,
        detail: impl Into<String>,
        rule_id: &str,
        price: Decimal,
    ) {
        self.seq += 1;
        self.rejected_setups.push(RejectedSetup {
            id: format!("REJ-{}-{}", self.symbol, self.seq),
            symbol: self.symbol.clone(),
            timestamp_ms: ts,
            direction: side,
            rejection_code: code.to_string(),
            detail: detail.into(),
            source_rule_id: rule_id.to_string(),
            price_at_rejection: price,
        });
    }

    pub fn active_fvgs(&self) -> Vec<&FairValueGap> {
        self.m15_fvg.active_gaps()
    }

    pub fn latest_m15_swings(&self) -> (Option<Decimal>, Option<Decimal>) {
        (
            self.m15_swings.latest_high().map(|s| s.price),
            self.m15_swings.latest_low().map(|s| s.price),
        )
    }

    /// Processes a 15-minute bar (Phase 1 Indication & Phase 2 Correction context).
    pub fn on_m15_bar(&mut self, bar: &Candle, registry: &RuleRegistry) {
        if self.config.require_approved_rules && !registry.has_approved_wave_rules() {
            self.transition(
                bar.close_time_ms,
                WaveState::Abstain,
                "Missing approved source-linked wave rules",
                "ICC-R03-15M-BODY-BOS",
            );
            self.record_rejection(
                bar.close_time_ms,
                None,
                "UNAPPROVED_RULES",
                "Execution blocked: approved wave rules absent",
                "ICC-R03-15M-BODY-BOS",
                bar.close,
            );
            return;
        }
        if self.config.require_closed_bars && !bar.is_closed {
            self.record_rejection(
                bar.close_time_ms,
                None,
                "UNCLOSED_BAR",
                "15m bar not closed; closed-bar confirmation mandatory",
                "ICC-R03-15M-BODY-BOS",
                bar.close,
            );
            return;
        }
        if let Some(prev_ts) = self.last_m15_close_ms {
            if bar.close_time_ms <= prev_ts {
                self.record_rejection(
                    bar.close_time_ms,
                    None,
                    "DUPLICATE_OR_OUT_OF_ORDER_BAR",
                    format!("15m bar close_time_ms {} <= previous {}", bar.close_time_ms, prev_ts),
                    "DATA_INFRASTRUCTURE.md",
                    bar.close,
                );
                return;
            }
            // Severe data gap (> 4 x 15m = 1 hour) voids stale in-flight wave state fail-closed
            if bar.close_time_ms - prev_ts > Timeframe::M15.duration_ms() * 4 && self.active.is_some() {
                let s = self.active.take().map(|a| a.side);
                self.transition(
                    bar.close_time_ms,
                    WaveState::Expired,
                    "Active indication reset on >60m 15m data gap",
                    "DATA_INFRASTRUCTURE.md",
                );
                self.record_rejection(
                    bar.close_time_ms,
                    s,
                    "DATA_GAP_RESET",
                    format!("Gap of {}ms voided pending indication", bar.close_time_ms - prev_ts),
                    "DATA_INFRASTRUCTURE.md",
                    bar.close,
                );
            }
        }
        self.last_m15_close_ms = Some(bar.close_time_ms);

        // Snapshot latest confirmed swings BEFORE pushing current bar (causal!)
        let prev_high = self.m15_swings.latest_high().cloned();
        let prev_low = self.m15_swings.latest_low().cloned();

        self.m15_swings.push_closed(bar);
        self.m15_fvg.push_closed(bar);

        // If an indication is already active, check invalidation / expiry / impulse extension
        if let Some(ref mut ind) = self.active {
            ind.bars_since_indication += 1;
            let invalidated = match ind.side {
                Side::Buy => bar.close < ind.original_creator,
                Side::Sell => bar.close > ind.original_creator,
            };
            if invalidated {
                let oc = ind.original_creator;
                let s = ind.side;
                self.active = None;
                self.transition(
                    bar.close_time_ms,
                    WaveState::Invalidated,
                    format!("15m body closed beyond Original Creator {oc}"),
                    "ICC-R01-HTF-BIAS",
                );
                self.record_rejection(
                    bar.close_time_ms,
                    Some(s),
                    "ORIGINAL_CREATOR_BROKEN",
                    format!("Body closed past Original Creator {oc}"),
                    "ICC-R01-HTF-BIAS",
                    bar.close,
                );
                return;
            }
            if ind.bars_since_indication > 24 {
                let s = ind.side;
                self.active = None;
                self.transition(
                    bar.close_time_ms,
                    WaveState::Expired,
                    "Indication expired after 24 15m bars without confirmed continuation",
                    "ICC-R04-FVG-CORRECTION",
                );
                self.record_rejection(
                    bar.close_time_ms,
                    Some(s),
                    "INDICATION_EXPIRED",
                    "Setup timed out awaiting correction/continuation",
                    "ICC-R04-FVG-CORRECTION",
                    bar.close,
                );
                return;
            }
            // Update impulse extreme
            match ind.side {
                Side::Buy if bar.high > ind.impulse_extreme => ind.impulse_extreme = bar.high,
                Side::Sell if bar.low < ind.impulse_extreme => ind.impulse_extreme = bar.low,
                _ => {}
            }
            return;
        }

        // Need both confirmed swing high & swing low to delineate No-Trade Zone vs BOS
        let (Some(sh), Some(sl)) = (prev_high, prev_low) else {
            self.transition(
                bar.close_time_ms,
                WaveState::RangeOrNoise,
                "Awaiting confirmed 15m swing high and low",
                "ICC-R02-NO-TRADE-ZONE",
            );
            return;
        };

        // Check bullish BOS vs wick-only sweep
        if bar.high > sh.price && bar.close <= sh.price {
            self.record_rejection(
                bar.close_time_ms,
                Some(Side::Buy),
                "WICK_ONLY_BREAK",
                format!(
                    "15m wick reached {} above swing high {} but body closed at {} (rejected per ICC Sec 2.2/3.2)",
                    bar.high, sh.price, bar.close
                ),
                "ICC-R03-15M-BODY-BOS",
                bar.close,
            );
            self.transition(
                bar.close_time_ms,
                WaveState::Reaction,
                "Wick-only liquidity sweep reaction observed at swing high boundary",
                "ICC-R03-15M-BODY-BOS",
            );
            self.transition(
                bar.close_time_ms,
                WaveState::NoTradeZone,
                "Wick-only sweep above swing high rejected; remains in No-Trade Zone",
                "ICC-R03-15M-BODY-BOS",
            );
            return;
        }

        // Check bearish BOS vs wick-only sweep
        if bar.low < sl.price && bar.close >= sl.price {
            self.record_rejection(
                bar.close_time_ms,
                Some(Side::Sell),
                "WICK_ONLY_BREAK",
                format!(
                    "15m wick reached {} below swing low {} but body closed at {} (rejected per ICC Sec 2.2/3.2)",
                    bar.low, sl.price, bar.close
                ),
                "ICC-R03-15M-BODY-BOS",
                bar.close,
            );
            self.transition(
                bar.close_time_ms,
                WaveState::Reaction,
                "Wick-only liquidity sweep reaction observed at swing low boundary",
                "ICC-R03-15M-BODY-BOS",
            );
            self.transition(
                bar.close_time_ms,
                WaveState::NoTradeZone,
                "Wick-only sweep below swing low rejected; remains in No-Trade Zone",
                "ICC-R03-15M-BODY-BOS",
            );
            return;
        }

        // Genuine 15m BODY CLOSE bullish Indication BOS
        if bar.close > sh.price && bar.body_high() > sh.price {
            self.active = Some(ActiveIndication {
                side: Side::Buy,
                bos_level: sh.price,
                original_creator: sl.price,
                impulse_extreme: bar.high,
                confirmed_at_ms: bar.close_time_ms,
                bars_since_indication: 0,
                correction_extreme: None,
                correction_choch_trigger: None,
                matched_fvg_id: None,
            });
            self.transition(
                bar.close_time_ms,
                WaveState::IndicationConfirmed,
                format!("15m body close {} > swing high {} (Original Creator {})", bar.close, sh.price, sl.price),
                "ICC-R03-15M-BODY-BOS",
            );
            self.transition(
                bar.close_time_ms,
                WaveState::CorrectionPending,
                "Awaiting pullback into FVG or discount zone (no entry on initial impulse)",
                "ICC-R04-FVG-CORRECTION",
            );
            return;
        }

        // Genuine 15m BODY CLOSE bearish Indication BOS
        if bar.close < sl.price && bar.body_low() < sl.price {
            self.active = Some(ActiveIndication {
                side: Side::Sell,
                bos_level: sl.price,
                original_creator: sh.price,
                impulse_extreme: bar.low,
                confirmed_at_ms: bar.close_time_ms,
                bars_since_indication: 0,
                correction_extreme: None,
                correction_choch_trigger: None,
                matched_fvg_id: None,
            });
            self.transition(
                bar.close_time_ms,
                WaveState::IndicationConfirmed,
                format!("15m body close {} < swing low {} (Original Creator {})", bar.close, sl.price, sh.price),
                "ICC-R03-15M-BODY-BOS",
            );
            self.transition(
                bar.close_time_ms,
                WaveState::CorrectionPending,
                "Awaiting pullback into FVG or premium zone (no entry on initial impulse)",
                "ICC-R04-FVG-CORRECTION",
            );
            return;
        }

        // Check boundary approach inside No-Trade Zone (within 12% of structural range)
        let span = (sh.price - sl.price).abs();
        let approach_band = span * dec!(0.12);
        if span > Decimal::ZERO
            && ((sh.price - bar.high).abs() <= approach_band || (bar.low - sl.price).abs() <= approach_band)
        {
            self.transition(
                bar.close_time_ms,
                WaveState::LevelApproach,
                format!(
                    "Price {} approaching confirmed swing boundary [{}, {}] — awaiting genuine body close BOS",
                    bar.close, sl.price, sh.price
                ),
                "ICC-R02-NO-TRADE-ZONE",
            );
            return;
        }

        // Inside Swing High / Swing Low => strict No-Trade Zone
        self.transition(
            bar.close_time_ms,
            WaveState::NoTradeZone,
            format!("Price {} strictly inside No-Trade Zone [{}, {}]", bar.close, sl.price, sh.price),
            "ICC-R02-NO-TRADE-ZONE",
        );
    }

    /// Processes a 5-minute bar (Phase 2 Correction observation & Phase 3 CHoCH Continuation confirmation).
    pub fn on_m5_bar(&mut self, bar: &Candle, registry: &RuleRegistry) -> Option<WaveSetupProposal> {
        if self.config.require_approved_rules && !registry.has_approved_wave_rules() {
            return None;
        }
        if self.config.require_closed_bars && !bar.is_closed {
            self.record_rejection(
                bar.close_time_ms,
                None,
                "UNCLOSED_5M_BAR",
                "Unclosed 5m confirmation candle rejected",
                "ICC-R05-5M-CHOCH-SESSION",
                bar.close,
            );
            return None;
        }
        if let Some(prev_ts) = self.last_m5_close_ms {
            if bar.close_time_ms <= prev_ts {
                self.record_rejection(
                    bar.close_time_ms,
                    None,
                    "DUPLICATE_OR_OUT_OF_ORDER_5M_BAR",
                    format!("5m bar close_time_ms {} <= previous {}", bar.close_time_ms, prev_ts),
                    "DATA_INFRASTRUCTURE.md",
                    bar.close,
                );
                return None;
            }
        }
        self.last_m5_close_ms = Some(bar.close_time_ms);

        let prev_m5_high = self.m5_swings.latest_high().cloned();
        let prev_m5_low = self.m5_swings.latest_low().cloned();
        self.m5_swings.push_closed(bar);

        let ind = self.active.clone()?;
        // Never allow entry on the very same candle as the initial impulse!
        if bar.close_time_ms <= ind.confirmed_at_ms {
            return None;
        }

        // Check invalidation against Original Creator on 5m close
        let creator_broken = match ind.side {
            Side::Buy => bar.close < ind.original_creator,
            Side::Sell => bar.close > ind.original_creator,
        };
        if creator_broken {
            self.active = None;
            self.transition(
                bar.close_time_ms,
                WaveState::Invalidated,
                "5m close broke Original Creator",
                "ICC-R01-HTF-BIAS",
            );
            return None;
        }

        // Phase 2: Observe Correction into discount/premium (<50% of impulse leg OR active 15m FVG)
        let midpoint = (ind.original_creator + ind.impulse_extreme) / dec!(2);
        let matching_fvg = self
            .m15_fvg
            .all_gaps()
            .iter()
            .rev()
            .find(|g| {
                g.direction == ind.side
                    && g.created_at_ms <= bar.close_time_ms
                    && bar.low <= g.zone_high
                    && bar.high >= g.zone_low
            })
            .map(|g| g.id.clone());

        let in_correction_zone = match ind.side {
            Side::Buy => bar.low <= midpoint || matching_fvg.is_some() || bar.low <= ind.bos_level,
            Side::Sell => bar.high >= midpoint || matching_fvg.is_some() || bar.high >= ind.bos_level,
        };

        if matches!(self.state, WaveState::CorrectionPending) && in_correction_zone {
            if let Some(ref mut active_mut) = self.active {
                active_mut.correction_extreme = Some(match ind.side {
                    Side::Buy => bar.low,
                    Side::Sell => bar.high,
                });
                active_mut.correction_choch_trigger = Some(match ind.side {
                    Side::Buy => bar.high,
                    Side::Sell => bar.low,
                });
                active_mut.matched_fvg_id = matching_fvg.clone();
            }
            self.transition(
                bar.close_time_ms,
                WaveState::CorrectionObserved,
                format!(
                    "Pullback entered {} zone{}",
                    if ind.side == Side::Buy { "discount/retest" } else { "premium/retest" },
                    matching_fvg
                        .as_ref()
                        .map(|id| format!(" + FVG {id}"))
                        .unwrap_or_default()
                ),
                "ICC-R04-FVG-CORRECTION",
            );
            self.transition(
                bar.close_time_ms,
                WaveState::ContinuationPending,
                "Awaiting 5m CHoCH confirmation candle breaking local pullback counter-swing",
                "ICC-R05-5M-CHOCH-SESSION",
            );
            return None;
        }

        // Track deepest pullback & descending lower-high (bull) / ascending higher-low (bear) for 5m CHoCH
        if matches!(self.state, WaveState::ContinuationPending) {
            let current_trigger = self
                .active
                .as_ref()
                .and_then(|a| a.correction_choch_trigger)
                .unwrap_or_else(|| match ind.side {
                    Side::Buy => prev_m5_high.as_ref().map(|s| s.price).unwrap_or(ind.bos_level),
                    Side::Sell => prev_m5_low.as_ref().map(|s| s.price).unwrap_or(ind.bos_level),
                });

            // Phase 3: Closed 5m body break of the pullback's local lower-high (Buy) or higher-low (Sell)
            let choch_confirmed = match ind.side {
                Side::Buy => bar.is_bullish() && bar.close > current_trigger,
                Side::Sell => bar.is_bearish() && bar.close < current_trigger,
            };

            if !choch_confirmed {
                if let Some(ref mut active_mut) = self.active {
                    active_mut.correction_extreme = Some(match (ind.side, active_mut.correction_extreme) {
                        (Side::Buy, Some(prev)) => prev.min(bar.low),
                        (Side::Buy, None) => bar.low,
                        (Side::Sell, Some(prev)) => prev.max(bar.high),
                        (Side::Sell, None) => bar.high,
                    });
                    // Update local counter-swing barrier as pullback steps deeper (ICC Sec 3.2)
                    match ind.side {
                        Side::Buy if bar.is_bearish() => {
                            active_mut.correction_choch_trigger = Some(match active_mut.correction_choch_trigger {
                                Some(prev) => prev.min(bar.high),
                                None => bar.high,
                            });
                        }
                        Side::Sell if bar.is_bullish() => {
                            active_mut.correction_choch_trigger = Some(match active_mut.correction_choch_trigger {
                                Some(prev) => prev.max(bar.low),
                                None => bar.low,
                            });
                        }
                        _ => {}
                    }
                }
                return None;
            }

            // Session liquidity window filter (ICC Sec 3.1: London ~08:00 EST, NY ~09:30 EST)
            let session = classify_session(bar.close_time_ms);
            if self.config.enforce_session_windows && !is_icc_volume_window(session) {
                self.record_rejection(
                    bar.close_time_ms,
                    Some(ind.side),
                    "OUTSIDE_SESSION_WINDOW",
                    format!("5m CHoCH occurred during {:?}, outside London/NY liquidity windows (ICC Sec 3.1)", session),
                    "ICC-R05-5M-CHOCH-SESSION",
                    bar.close,
                );
                return None;
            }

            let updated = self.active.take().unwrap();
            let local_creator = updated
                .correction_extreme
                .unwrap_or(updated.original_creator);
            let tick = traddy_domain::InstrumentRegistry::canonical()
                .resolve(&self.symbol)
                .map(|s| s.tick_size)
                .unwrap_or_else(|_| (bar.close * dec!(0.0001)).max(dec!(0.00001)));
            // Tick-aligned structural buffer: 20 ticks for fine-tick instruments (XAUUSD 0.01 -> 0.20, 6J 0.0000005 -> 0.000010,
            // USDJPY 0.001 -> 0.020), or 2 ticks for wide-tick futures (GC 0.10 -> 0.20, MNQ/NQ 0.25 -> 0.50, YM 1.0 -> 2.0).
            let buffer_ticks = if tick >= dec!(0.10) { dec!(2) } else { dec!(20) };
            let buffer = tick * buffer_ticks;
            let stop = match updated.side {
                Side::Buy => local_creator - buffer,
                Side::Sell => local_creator + buffer,
            };
            let risk_dist = (bar.close - stop).abs();
            if stop <= Decimal::ZERO || risk_dist <= Decimal::ZERO {
                self.record_rejection(
                    bar.close_time_ms,
                    Some(updated.side),
                    "INVALID_STOP_DISTANCE",
                    "Invalid non-positive structural stop price or zero stop distance",
                    "ICC-R06-RISK-COMMAND",
                    bar.close,
                );
                return None;
            }

            // ICC Sec 4.2: TP1 at 1.5R (opposing swing liquidity) and TP2 Runner at 3.0R (1:3-1:4 target)
            let (tp1, tp2) = match updated.side {
                Side::Buy => (bar.close + risk_dist * dec!(1.5), bar.close + risk_dist * dec!(3.0)),
                Side::Sell => (bar.close - risk_dist * dec!(1.5), bar.close - risk_dist * dec!(3.0)),
            };

            self.transition(
                bar.close_time_ms,
                WaveState::WaveConfirmed,
                format!("5m CHoCH confirmed in {:?} window; genuine ICC wave complete", session),
                "ICC-R05-5M-CHOCH-SESSION",
            );
            self.transition(
                bar.close_time_ms,
                WaveState::PaperCandidate,
                "Emitting paper-only wave candidate for Confluence, Adversarial & Risk gates",
                "ICC-R06-RISK-COMMAND",
            );

            self.seq += 1;
            let proposal = WaveSetupProposal {
                id: format!("WAVE-{}-{}", self.symbol, self.seq),
                symbol: self.symbol.clone(),
                timestamp_ms: bar.close_time_ms,
                side: updated.side,
                entry_price: bar.close,
                structural_stop_loss: stop,
                tp1_price: tp1,
                tp2_runner_target: tp2,
                rr_ratio_tp2: dec!(3.0),
                indication_bos_level: updated.bos_level,
                original_creator_level: updated.original_creator,
                local_creator_level: local_creator,
                fvg_id: updated.matched_fvg_id,
                source_rule_ids: vec![
                    "ICC-R01-HTF-BIAS".into(),
                    "ICC-R03-15M-BODY-BOS".into(),
                    "ICC-R04-FVG-CORRECTION".into(),
                    "ICC-R05-5M-CHOCH-SESSION".into(),
                    "ICC-R06-RISK-COMMAND".into(),
                ],
            };
            self.proposals.push(proposal.clone());
            // Reset to NoTradeZone awaiting next structural wave
            self.state = WaveState::NoTradeZone;
            return Some(proposal);
        }

        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveBenchmarkScenarioResult {
    pub scenario_id: String,
    pub expected_wave: bool,
    pub detected_wave: bool,
    pub expected_rejection_code: Option<String>,
    pub observed_rejection_codes: Vec<String>,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveBenchmarkReport {
    pub total_scenarios: usize,
    pub true_positives: usize,
    pub false_positives: usize,
    pub true_negatives: usize,
    pub false_negatives: usize,
    pub precision: f64,
    pub recall: f64,
    pub f1_score: f64,
    pub wick_sweep_rejection_rate: f64,
    pub scenarios: Vec<WaveBenchmarkScenarioResult>,
}

/// Deterministic labeled wave recognition benchmark (`CLI_AND_WAVE_SPEC.md` + `QUALITY_SCORECARD.md`).
/// Evaluates precision, recall, F1, wick-only rejection, No-Trade Zone abstention,
/// off-session filtering, duplicate/unclosed bar guards, and Original Creator invalidation.
pub fn run_wave_labeled_benchmark() -> WaveBenchmarkReport {
    let reg = RuleRegistry::seeded_from_verified_manifest();
    let cfg = WaveConfig {
        require_approved_rules: true,
        require_closed_bars: true,
        allow_wick_only_break: false,
        indication_minutes: 15,
        confirmation_minutes: 5,
        enforce_session_windows: true,
    };

    let make_bar = |tf: Timeframe, open_ms: i64, o: Decimal, h: Decimal, l: Decimal, c: Decimal, closed: bool| Candle {
        symbol: "XAUUSD".into(),
        timeframe: tf,
        open_time_ms: open_ms,
        close_time_ms: open_ms + tf.duration_ms(),
        open: o,
        high: h,
        low: l,
        close: c,
        volume: dec!(250),
        spread_ticks: 10,
        is_closed: closed,
        source: "WAVE_BENCHMARK_FIXTURE".into(),
        is_synthetic: true,
    };

    // Base timestamp: 2026-11-02 12:30 UTC (07:30 EST -> inside ICC London/NY window; 14:30 UTC = 09:30 EST)
    let ny_base: i64 = 1_793_622_600_000;
    // Helper creating 10 baseline M15 bars establishing swing low = 2640.00 (idx 2) and swing high = 2655.00 (idx 7)
    let seed_swings = |start_ms: i64| -> Vec<Candle> {
        let pts = [
            (dec!(2648), dec!(2650), dec!(2646), dec!(2647)),
            (dec!(2647), dec!(2648), dec!(2643), dec!(2644)),
            (dec!(2644), dec!(2645), dec!(2640), dec!(2643)), // Swing Low = 2640
            (dec!(2643), dec!(2648), dec!(2642), dec!(2647)),
            (dec!(2647), dec!(2651), dec!(2646), dec!(2650)), // confirms SL=2640
            (dec!(2650), dec!(2653), dec!(2649), dec!(2652)),
            (dec!(2652), dec!(2654), dec!(2650), dec!(2653)),
            (dec!(2653), dec!(2655), dec!(2651), dec!(2652)), // Swing High = 2655
            (dec!(2652), dec!(2653), dec!(2648), dec!(2649)),
            (dec!(2649), dec!(2651), dec!(2647), dec!(2650)), // confirms SH=2655
        ];
        pts.iter()
            .enumerate()
            .map(|(i, &(o, h, l, c))| make_bar(Timeframe::M15, start_ms + (i as i64) * 900_000, o, h, l, c, true))
            .collect()
    };

    let mut scenarios = Vec::new();
    let mut wick_scenarios_total = 0usize;
    let mut wick_scenarios_rejected = 0usize;

    // 1. Clean Bullish ICC Wave (15m body BOS > 2655 + 5m pullback into discount + 5m CHoCH in NY session)
    {
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(ny_base);
        let bos_open = ny_base + 10 * 900_000; // 15:00 UTC (10:00 EST -> NY window!)
        m15.push(make_bar(Timeframe::M15, bos_open, dec!(2650), dec!(2662), dec!(2649), dec!(2660), true));
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        let m5_start = bos_open + 900_000;
        let m5_bars = [
            make_bar(Timeframe::M5, m5_start, dec!(2660), dec!(2660.5), dec!(2652), dec!(2653), true), // pullback into discount (<2655)
            make_bar(Timeframe::M5, m5_start + 300_000, dec!(2653), dec!(2654), dec!(2649.5), dec!(2650.5), true), // lower high trigger = 2654
            make_bar(Timeframe::M5, m5_start + 600_000, dec!(2650.5), dec!(2657), dec!(2650), dec!(2656.5), true), // bullish 5m CHoCH > 2654!
        ];
        for b in &m5_bars {
            fsm.on_m5_bar(b, &reg);
        }
        let detected = !fsm.proposals.is_empty() && fsm.proposals[0].side == Side::Buy;
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-01-BULL-ICC-WAVE".into(),
            expected_wave: true,
            detected_wave: detected,
            expected_rejection_code: None,
            observed_rejection_codes: fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect(),
            passed: detected,
            detail: "Clean bullish 15m body BOS > 2655, discount pullback, and 5m CHoCH in NY session".into(),
        });
    }

    // 2. Clean Bearish ICC Wave (15m body BOS < 2640 + 5m premium pullback + 5m bearish CHoCH in NY session)
    {
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(ny_base);
        let bos_open = ny_base + 10 * 900_000;
        m15.push(make_bar(Timeframe::M15, bos_open, dec!(2648), dec!(2649), dec!(2632), dec!(2634), true));
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        let m5_start = bos_open + 900_000;
        let m5_bars = [
            make_bar(Timeframe::M5, m5_start, dec!(2634), dec!(2643), dec!(2633.5), dec!(2642), true), // pullback into premium (>2640)
            make_bar(Timeframe::M5, m5_start + 300_000, dec!(2642), dec!(2645), dec!(2641), dec!(2644), true), // higher low trigger = 2641
            make_bar(Timeframe::M5, m5_start + 600_000, dec!(2644), dec!(2644.5), dec!(2637), dec!(2638), true), // bearish 5m CHoCH < 2641!
        ];
        for b in &m5_bars {
            fsm.on_m5_bar(b, &reg);
        }
        let detected = !fsm.proposals.is_empty() && fsm.proposals[0].side == Side::Sell;
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-02-BEAR-ICC-WAVE".into(),
            expected_wave: true,
            detected_wave: detected,
            expected_rejection_code: None,
            observed_rejection_codes: fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect(),
            passed: detected,
            detail: "Clean bearish 15m body BOS < 2640, premium pullback, and 5m CHoCH in NY session".into(),
        });
    }

    // 3. Bullish Wick-Only Sweep (high 2659 > 2655, close 2654 <= 2655) -> MUST REJECT!
    {
        wick_scenarios_total += 1;
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(ny_base);
        let sweep_open = ny_base + 10 * 900_000;
        m15.push(make_bar(Timeframe::M15, sweep_open, dec!(2651), dec!(2659), dec!(2650), dec!(2654), true));
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        let rej: Vec<String> = fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect();
        let has_wick_rej = rej.iter().any(|c| c == "WICK_ONLY_BREAK");
        if has_wick_rej && fsm.proposals.is_empty() {
            wick_scenarios_rejected += 1;
        }
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-03-WICK-SWEEP-HIGH".into(),
            expected_wave: false,
            detected_wave: !fsm.proposals.is_empty(),
            expected_rejection_code: Some("WICK_ONLY_BREAK".into()),
            observed_rejection_codes: rej,
            passed: fsm.proposals.is_empty() && has_wick_rej,
            detail: "15m upper wick sweeps swing high without body close; must reject as WICK_ONLY_BREAK".into(),
        });
    }

    // 4. Bearish Wick-Only Sweep (low 2636 < 2640, close 2641 >= 2640) -> MUST REJECT!
    {
        wick_scenarios_total += 1;
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(ny_base);
        let sweep_open = ny_base + 10 * 900_000;
        m15.push(make_bar(Timeframe::M15, sweep_open, dec!(2643), dec!(2644), dec!(2636), dec!(2641), true));
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        let rej: Vec<String> = fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect();
        let has_wick_rej = rej.iter().any(|c| c == "WICK_ONLY_BREAK");
        if has_wick_rej && fsm.proposals.is_empty() {
            wick_scenarios_rejected += 1;
        }
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-04-WICK-SWEEP-LOW".into(),
            expected_wave: false,
            detected_wave: !fsm.proposals.is_empty(),
            expected_rejection_code: Some("WICK_ONLY_BREAK".into()),
            observed_rejection_codes: rej,
            passed: fsm.proposals.is_empty() && has_wick_rej,
            detail: "15m lower wick sweeps swing low without body close; must reject as WICK_ONLY_BREAK".into(),
        });
    }

    // 5. No-Trade Zone Chop strictly inside [2640, 2655] -> 0 proposals!
    {
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(ny_base);
        for k in 0..4 {
            let open = ny_base + (10 + k) * 900_000;
            m15.push(make_bar(Timeframe::M15, open, dec!(2647), dec!(2650), dec!(2645), dec!(2648), true));
        }
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-05-NO-TRADE-ZONE".into(),
            expected_wave: false,
            detected_wave: !fsm.proposals.is_empty(),
            expected_rejection_code: None,
            observed_rejection_codes: fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect(),
            passed: fsm.proposals.is_empty() && fsm.state == WaveState::NoTradeZone,
            detail: "Price oscillating inside swing bounds stays in NoTradeZone with zero signals".into(),
        });
    }

    // 6. Off-session (Asia dead zone 02:30 UTC) 5m CHoCH -> MUST reject OUTSIDE_SESSION_WINDOW!
    {
        let asia_base: i64 = 1_793_583_000_000; // 2026-11-02 01:30 UTC -> BOS at 04:00 UTC (Asia)
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(asia_base);
        let bos_open = asia_base + 10 * 900_000;
        m15.push(make_bar(Timeframe::M15, bos_open, dec!(2650), dec!(2662), dec!(2649), dec!(2660), true));
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        let m5_start = bos_open + 900_000;
        let m5_bars = [
            make_bar(Timeframe::M5, m5_start, dec!(2660), dec!(2660.5), dec!(2652), dec!(2653), true),
            make_bar(Timeframe::M5, m5_start + 300_000, dec!(2653), dec!(2654), dec!(2649.5), dec!(2650.5), true),
            make_bar(Timeframe::M5, m5_start + 600_000, dec!(2650.5), dec!(2657), dec!(2650), dec!(2656.5), true),
        ];
        for b in &m5_bars {
            fsm.on_m5_bar(b, &reg);
        }
        let rej: Vec<String> = fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect();
        let has_sess_rej = rej.iter().any(|c| c == "OUTSIDE_SESSION_WINDOW");
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-06-OFF-SESSION-FILTER".into(),
            expected_wave: false,
            detected_wave: !fsm.proposals.is_empty(),
            expected_rejection_code: Some("OUTSIDE_SESSION_WINDOW".into()),
            observed_rejection_codes: rej,
            passed: fsm.proposals.is_empty() && has_sess_rej,
            detail: "5m CHoCH outside London/NY liquidity windows is rejected as OUTSIDE_SESSION_WINDOW".into(),
        });
    }

    // 7. Original Creator Invalidation after BOS -> WaveState::Invalidated + ORIGINAL_CREATOR_BROKEN
    {
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg.clone());
        let mut m15 = seed_swings(ny_base);
        let bos_open = ny_base + 10 * 900_000;
        m15.push(make_bar(Timeframe::M15, bos_open, dec!(2650), dec!(2662), dec!(2649), dec!(2660), true));
        // Next 15m bar breaks below Original Creator 2640!
        m15.push(make_bar(Timeframe::M15, bos_open + 900_000, dec!(2660), dec!(2660), dec!(2635), dec!(2636), true));
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        let rej: Vec<String> = fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect();
        let has_oc = rej.iter().any(|c| c == "ORIGINAL_CREATOR_BROKEN");
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-07-ORIGINAL-CREATOR-INVALIDATION".into(),
            expected_wave: false,
            detected_wave: !fsm.proposals.is_empty(),
            expected_rejection_code: Some("ORIGINAL_CREATOR_BROKEN".into()),
            observed_rejection_codes: rej,
            passed: fsm.proposals.is_empty() && has_oc && fsm.state == WaveState::Invalidated,
            detail: "15m close past Original Creator invalidates pending wave with zero false trigger".into(),
        });
    }

    // 8. Duplicate/out-of-order + unclosed bar guard
    {
        let mut fsm = WaveStateMachine::new("XAUUSD", cfg);
        let m15 = seed_swings(ny_base);
        for b in &m15 {
            fsm.on_m15_bar(b, &reg);
        }
        // Re-inject duplicate bar + unclosed breakout bar
        fsm.on_m15_bar(m15.last().unwrap(), &reg);
        let unclosed_bos = make_bar(Timeframe::M15, ny_base + 10 * 900_000, dec!(2650), dec!(2665), dec!(2649), dec!(2664), false);
        fsm.on_m15_bar(&unclosed_bos, &reg);
        let rej: Vec<String> = fsm.rejected_setups.iter().map(|r| r.rejection_code.clone()).collect();
        let has_dup = rej.iter().any(|c| c == "DUPLICATE_OR_OUT_OF_ORDER_BAR");
        let has_unclosed = rej.iter().any(|c| c == "UNCLOSED_BAR");
        scenarios.push(WaveBenchmarkScenarioResult {
            scenario_id: "BENCH-08-DATA-INTEGRITY-GUARDS".into(),
            expected_wave: false,
            detected_wave: !fsm.proposals.is_empty(),
            expected_rejection_code: Some("DUPLICATE_OR_OUT_OF_ORDER_BAR".into()),
            observed_rejection_codes: rej,
            passed: fsm.proposals.is_empty() && has_dup && has_unclosed,
            detail: "Duplicate timestamps and unclosed bars are rejected fail-closed".into(),
        });
    }

    let mut tp = 0usize;
    let mut fp = 0usize;
    let mut tn = 0usize;
    let mut fn_ = 0usize;
    for s in &scenarios {
        match (s.expected_wave, s.detected_wave) {
            (true, true) => tp += 1,
            (false, true) => fp += 1,
            (false, false) => tn += 1,
            (true, false) => fn_ += 1,
        }
    }
    let precision = if tp + fp > 0 { tp as f64 / (tp + fp) as f64 } else { 1.0 };
    let recall = if tp + fn_ > 0 { tp as f64 / (tp + fn_) as f64 } else { 1.0 };
    let f1_score = if precision + recall > 0.0 {
        (2.0 * precision * recall / (precision + recall) * 1000.0).round() / 1000.0
    } else {
        0.0
    };
    let wick_sweep_rejection_rate = if wick_scenarios_total > 0 {
        wick_scenarios_rejected as f64 / wick_scenarios_total as f64
    } else {
        1.0
    };

    WaveBenchmarkReport {
        total_scenarios: scenarios.len(),
        true_positives: tp,
        false_positives: fp,
        true_negatives: tn,
        false_negatives: fn_,
        precision: (precision * 1000.0).round() / 1000.0,
        recall: (recall * 1000.0).round() / 1000.0,
        f1_score,
        wick_sweep_rejection_rate,
        scenarios,
    }
}

pub fn timeframe_label(tf: Timeframe) -> &'static str {
    tf.label()
}

pub fn swing_kind_label(k: SwingKind) -> &'static str {
    match k {
        SwingKind::High => "SWING_HIGH",
        SwingKind::Low => "SWING_LOW",
    }
}
