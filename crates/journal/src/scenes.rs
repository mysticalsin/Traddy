//! Finds moments in recorded data where the definitions give a clear answer: trade this way, or wait.
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::{SignalConfig, SignalEngine};

/// Structure bars shown after the answer and used to measure what price did next.
const HORIZON_STRUCTURE_BARS: i64 = 16;
/// Structure bars that must exist first, so there is a chart to read.
const WARM_UP_BARS: usize = 60;
/// Structure bars without a wave before a stretch counts as a range.
const RANGE_BARS: i64 = 8;
/// The target used to judge a right trade is at least this many times the risk.
const MIN_REWARD_R: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SceneKind {
    /// Every step is there: the answer is the wave's direction.
    Genuine,
    WickBreak,
    IncompleteCorrection,
    DeepCorrection,
    /// The setup ran out of time or failed at the last step.
    Failed,
    /// A wave is building but not confirmed yet.
    Early,
    Range,
    News,
}

#[derive(Debug, Clone)]
pub struct Scene {
    /// Index of the last bar known at the decision.
    pub bar: usize,
    pub kind: SceneKind,
    pub reveal: DrillReveal,
}

/// Bars after the decision that belong to a scene.
pub fn horizon_bars(config: &SignalConfig, base: Tf) -> usize {
    (HORIZON_STRUCTURE_BARS * config.structure_tf.ms() / base.ms()).max(1) as usize
}

/// Runs the engine over the whole dataset once. Each answer uses only bars up to its own moment; the bars after it
/// only fill in what the reveal says happened next.
pub fn find(dataset: &Dataset, instrument: &Instrument, config: &SignalConfig, news: &NewsIndex) -> Vec<Scene> {
    let base = dataset.meta.base_tf;
    let ahead = horizon_bars(config, base);
    let mut engine = SignalEngine::new(instrument, base, config.clone());
    let mut scenes = Vec::new();
    let mut in_news = false;
    for (i, bar) in dataset.bars.iter().enumerate() {
        let moves = engine.on_bar(bar);
        if i + ahead >= dataset.bars.len() {
            break;
        }
        let clock = bar.t + base.ms();
        let was_in_news = in_news;
        in_news = news.context(clock, config.news_blackout_min).blackout;
        // Only decide on finished confirmation bars, the shortest ones the method looks at.
        if clock.rem_euclid(config.confirm_tf.ms()) != 0
            || engine.bars(config.structure_tf).len() < WARM_UP_BARS
            || session_at(bar.t) == SessionName::Closed
        {
            continue;
        }
        let Some(atr) = engine.atr(config.structure_tf).filter(|a| a.is_finite() && *a > 0.0) else { continue };
        let wave = engine.wave();
        let state = wave.state;
        let confirmed = moves.iter().any(|m| m.to == WaveState::WaveConfirmed) && state == WaveState::WaveConfirmed;
        let rejected = wave.rejected.first().filter(|r| r.at == clock);
        let ready = matches!(state, WaveState::WaveConfirmed | WaveState::PaperProposal);
        let (kind, answer, why) = if in_news && (!was_in_news || confirmed) {
            let name = news
                .near(clock, config.news_blackout_min, config.news_blackout_min, Impact::High)
                .map_or("A high-impact release".to_string(), |e| e.title.clone());
            let also = if ready { " The wave itself was confirmed, but the news rule comes first." } else { "" };
            (SceneKind::News, DrillAnswer::Wait, format!("{name} was within {} minutes, and no entry is allowed there.{also}", config.news_blackout_min))
        } else if in_news {
            continue;
        } else if confirmed && let Some(d) = wave.direction {
            let answer = match d {
                Direction::Long => DrillAnswer::Long,
                Direction::Short => DrillAnswer::Short,
            };
            let reason = moves.iter().find(|m| m.to == WaveState::WaveConfirmed).map_or("", |m| m.reason.as_str());
            (SceneKind::Genuine, answer, format!("The wave was confirmed at this close. {reason}"))
        } else if ready {
            // Late entries are a judgement the definitions do not settle, so they make a poor question.
            continue;
        } else if let Some(r) = rejected {
            let kind = match r.kind {
                RejectKind::WickOnlyBreak => SceneKind::WickBreak,
                RejectKind::IncompleteCorrection => SceneKind::IncompleteCorrection,
                RejectKind::DeepCorrection => SceneKind::DeepCorrection,
                RejectKind::Expired | RejectKind::Opposed | RejectKind::FailedConfirmation => SceneKind::Failed,
                // These say something about the data or the settings, not about the chart.
                RejectKind::StaleData | RejectKind::RuleNotApproved => continue,
            };
            (kind, DrillAnswer::Wait, format!("The setup was rejected at this close. {}", r.reason))
        } else if moves.iter().any(|m| {
            m.to == state
                && matches!(
                    state,
                    WaveState::IndicationCandidate
                        | WaveState::IndicationConfirmed
                        | WaveState::CorrectionPending
                        | WaveState::CorrectionObserved
                        | WaveState::ContinuationPending
                )
        }) {
            (SceneKind::Early, DrillAnswer::Wait, format!("The wave was not confirmed yet. {}", wave.next))
        } else if state == WaveState::RangeOrNoise
            && clock - wave.since >= RANGE_BARS * config.structure_tf.ms()
            && clock.rem_euclid(config.structure_tf.ms()) == 0
        {
            (SceneKind::Range, DrillAnswer::Wait, "There was no wave here, only movement inside a range.".to_string())
        } else {
            continue;
        };
        let after = &dataset.bars[i + 1..=i + ahead];
        let reached_target = (answer != DrillAnswer::Wait)
            .then(|| engine.plan(MIN_REWARD_R))
            .flatten()
            .and_then(|p| target_first(after, instrument, p.direction, p.stop, p.target));
        let draft = if !config.unapproved(wave.direction).is_empty() {
            " This follows the built-in definitions, which you have not approved yet."
        } else {
            ""
        };
        scenes.push(Scene {
            bar: i,
            kind,
            reveal: DrillReveal {
                right_answer: answer,
                why: format!("{}{draft} What price did next does not change the answer.", why.trim_end()),
                wave_state: state,
                // Two decimals: more would claim precision, and would not survive being stored as text unchanged.
                outcome_atr: ((after[after.len() - 1].c - bar.c) as f64 * instrument.tick_size / atr * 100.0).round() / 100.0,
                reached_target,
                instrument_id: instrument.id.clone(),
                at: clock,
                points: 0.0,
            },
        });
    }
    scenes
}

/// Whether the target or the stop was touched first. A bar that touches both counts as the stop. Empty when
/// neither was reached.
fn target_first(after: &[Bar], instrument: &Instrument, direction: Direction, stop: f64, target: f64) -> Option<bool> {
    let (stop, target) = (instrument.to_ticks(stop), instrument.to_ticks(target));
    for b in after {
        let (hit_stop, hit_target) = match direction {
            Direction::Long => (b.l <= stop, b.h >= target),
            Direction::Short => (b.h >= stop, b.l <= target),
        };
        if hit_stop {
            return Some(false);
        }
        if hit_target {
            return Some(true);
        }
    }
    None
}
