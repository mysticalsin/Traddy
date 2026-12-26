//! Blind practice: a chart cut off at a decision moment, one question, and an answer that comes from the
//! definitions instead of from what price did next.
use crate::disguise::{hide_market, shift, shift_times};
use crate::scenes::{Scene, SceneKind, find, horizon_bars};
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::{SignalConfig, SignalEngine};

/// Fewer items cannot hold a fair mix of trades and waits.
const MIN_ITEMS: u32 = 4;
const MAX_ITEMS: u32 = 50;
/// Waiting must be right often enough to be learned, and not so often that it is a safe guess.
const WAIT_SHARE: (f64, f64) = (0.40, 0.65);
/// Waiting through a good trade costs nothing but the chance, so it earns part of the point.
const POINTS_WAITED: f64 = 0.4;
const CHART_BARS: usize = 400;
/// History replayed for levels and swings. Prior-week levels need two weeks.
const OVERLAY_HISTORY: Ms = 45 * DAY;

/// A drill with its hidden answers. Only `view` may leave the core before an item is answered.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DrillState {
    pub view: Drill,
    /// Bar index and reveal for each item.
    pub hidden: Vec<(u32, DrillReveal)>,
    pub dataset_id: String,
    pub seed: u64,
}

/// Title and the situations a practice is about. The right trades come on top, in every kind.
fn topic(kind: &str) -> Option<(&'static str, &'static [SceneKind])> {
    use SceneKind::*;
    Some(match kind {
        "mixed" => ("Mixed decisions", &[WickBreak, IncompleteCorrection, DeepCorrection, Range, Early, Failed, News]),
        "confirmation" => ("Waiting for confirmation", &[Early, IncompleteCorrection, Failed]),
        "wick_breaks" => ("Real breaks and wicks", &[WickBreak]),
        "corrections" => ("Judging the correction", &[IncompleteCorrection, DeepCorrection]),
        "patience" => ("Standing aside", &[Range, WickBreak, Failed]),
        "news_windows" => ("Around the news", &[News]),
        _ => return None,
    })
}

/// Starts a drill without a news calendar. See [`start_drill_with_news`].
pub fn start_drill(params: &DrillStartParams, dataset: &Dataset, instrument: &Instrument, signals: &SignalConfig, id: &str, now: Ms) -> ApiResult<DrillState> {
    start_drill_with_news(params, dataset, instrument, signals, &NewsIndex::default(), id, now)
}

/// Cuts blind items from a dataset. With a calendar, moments close to high-impact news are questions too, and the
/// answer there is to wait. Same seed, dataset and definitions: same drill.
#[allow(clippy::too_many_arguments)]
pub fn start_drill_with_news(
    params: &DrillStartParams,
    dataset: &Dataset,
    instrument: &Instrument,
    signals: &SignalConfig,
    news: &NewsIndex,
    id: &str,
    now: Ms,
) -> ApiResult<DrillState> {
    // A coach finding's own name works as well as its practice's name.
    let kind = crate::drill_for(&params.kind).unwrap_or(&params.kind);
    let Some((title, wanted)) = topic(kind) else {
        return Err(ApiError::invalid("There is no practice of that kind.")
            .hint("Choose mixed, confirmation, wick_breaks, corrections, patience or news_windows."));
    };
    if !(MIN_ITEMS..=MAX_ITEMS).contains(&params.count) {
        return Err(ApiError::invalid(format!("A drill has {MIN_ITEMS} to {MAX_ITEMS} decisions.")).hint("Ten is a good start."));
    }
    check_match(dataset, instrument)?;
    if dataset.meta.base_tf.minutes() > signals.confirm_tf.minutes() {
        return Err(ApiError::invalid(format!("This data has {} bars, which are too long to see a confirmation.", dataset.meta.base_tf.label()))
            .hint(format!("Use a dataset with bars of {} or shorter.", signals.confirm_tf.label())));
    }
    if kind == "news_windows" && news.events().is_empty() {
        return Err(ApiError::unavailable("There is no news calendar for this data, so news practice cannot be built.")
            .hint("Import a calendar that covers these dates, or choose another practice."));
    }
    let seed = params.seed.unwrap_or_else(|| u64::from_str_radix(&hash_json(&(id, now, &dataset.meta.content_hash))[..16], 16).unwrap_or(1));
    let mut rng = Rng::new(seed);
    let scenes = find(dataset, instrument, signals, news);
    let chosen = choose(scenes, wanted, params.count as usize, horizon_bars(signals, dataset.meta.base_tf), &mut rng).ok_or_else(|| {
        ApiError::unavailable("This dataset does not hold enough clear decision moments for this practice.")
            .hint("Use a longer dataset, or the mixed practice.")
    })?;
    let items: Vec<DrillItem> = (0..chosen.len())
        .map(|i| DrillItem { id: format!("item-{}", i + 1), index: i as u32, answer: None, answered_ms: None, reveal: None })
        .collect();
    Ok(DrillState {
        view: Drill {
            id: id.into(),
            kind: kind.into(),
            title: title.into(),
            created_at: now,
            provenance: dataset.meta.provenance,
            max_points: items.len() as f64,
            items,
            answered: 0,
            points: 0.0,
            finished_at: None,
        },
        hidden: chosen.into_iter().map(|s| (s.bar as u32, s.reveal)).collect(),
        dataset_id: dataset.meta.id.clone(),
        seed,
    })
}

fn shuffle<T>(v: &mut [T], rng: &mut Rng) {
    for i in (1..v.len()).rev() {
        v.swap(i, rng.below(i as u64 + 1) as usize);
    }
}

/// Picks up to `count` scenes with a fair share of waits. No two scenes come so close that what one reveals
/// afterwards answers the other.
fn choose(scenes: Vec<Scene>, wanted: &[SceneKind], count: usize, horizon: usize, rng: &mut Rng) -> Option<Vec<Scene>> {
    let mut piles: Vec<(SceneKind, Vec<Scene>)> = Vec::new();
    for s in scenes {
        match piles.iter_mut().find(|p| p.0 == s.kind) {
            Some(p) => p.1.push(s),
            None => piles.push((s.kind, vec![s])),
        }
    }
    piles.sort_by_key(|p| p.0);
    piles.iter_mut().for_each(|p| shuffle(&mut p.1, rng));
    let far = |taken: &[Scene], others: &[Scene], s: &Scene| taken.iter().chain(others).all(|t| t.bar.abs_diff(s.bar) > 2 * horizon);

    let low = |n: usize| (WAIT_SHARE.0 * n as f64).ceil() as usize;
    let high = |n: usize| (WAIT_SHARE.1 * n as f64).floor() as usize;
    let mut trades: Vec<Scene> = Vec::new();
    if let Some(p) = piles.iter_mut().find(|p| p.0 == SceneKind::Genuine) {
        while trades.len() < count - low(count) && let Some(s) = p.1.pop() {
            if far(&trades, &[], &s) {
                trades.push(s);
            }
        }
    }
    // Waits in turn from each wanted situation, then from the others when those run out.
    let mut waits: Vec<Scene> = Vec::new();
    let mut on_topic = false;
    for round in [true, false] {
        let mut took = true;
        while took && waits.len() < high(count) {
            took = false;
            for (k, pile) in piles.iter_mut().filter(|p| p.0 != SceneKind::Genuine && wanted.contains(&p.0) == round) {
                // Drops scenes that sit too close to one already chosen until one fits.
                while waits.len() < high(count) && let Some(s) = pile.pop() {
                    if far(&waits, &trades, &s) {
                        on_topic |= wanted.contains(k);
                        waits.push(s);
                        took = true;
                        break;
                    }
                }
            }
        }
    }
    if !on_topic {
        return None;
    }
    let (n, options) = (MIN_ITEMS as usize..=count).rev().find_map(|n| {
        let ok: Vec<usize> = (low(n)..=high(n)).filter(|w| *w <= waits.len() && n - w <= trades.len()).collect();
        (!ok.is_empty()).then_some((n, ok))
    })?;
    let w = options[rng.below(options.len() as u64) as usize];
    waits.truncate(w);
    trades.truncate(n - w);
    waits.append(&mut trades);
    shuffle(&mut waits, rng);
    Some(waits)
}

fn check_match(dataset: &Dataset, instrument: &Instrument) -> ApiResult<()> {
    if dataset.meta.instrument_id != instrument.id {
        return Err(ApiError::invalid("The dataset and the instrument do not belong together."));
    }
    Ok(())
}

/// The chart of one item without a news calendar. See [`drill_bars_with_news`].
pub fn drill_bars(drill: &DrillState, item_id: &str, tf: Tf, dataset: &Dataset, instrument: &Instrument, signals: &SignalConfig) -> ApiResult<DrillBars> {
    drill_bars_with_news(drill, item_id, tf, dataset, instrument, signals, &NewsIndex::default())
}

/// The chart of one item. Before the answer it ends at the decision and hides the market and the date. After the
/// answer it shows real prices and the bars that followed, with `hidden_after` marking where they begin. Times
/// stay shifted in both, so the chart does not jump; the reveal carries the real time.
pub fn drill_bars_with_news(
    drill: &DrillState,
    item_id: &str,
    tf: Tf,
    dataset: &Dataset,
    instrument: &Instrument,
    signals: &SignalConfig,
    news: &NewsIndex,
) -> ApiResult<DrillBars> {
    let i = item_index(drill, item_id)?;
    check_match(dataset, instrument)?;
    let base = dataset.meta.base_tf;
    let (bar, reveal) = drill.hidden.get(i).ok_or_else(|| ApiError::internal("The drill is damaged: this decision has no answer stored."))?;
    let bar = *bar as usize;
    // Said without details, because the answer may still be open.
    if drill.dataset_id != dataset.meta.id || dataset.bars.get(bar).is_none_or(|b| b.t + base.ms() != reveal.at) {
        return Err(ApiError::invalid("The data behind this drill has changed.").hint("Start a new drill."));
    }
    if tf.minutes() < base.minutes() {
        return Err(ApiError::invalid(format!("This data has no bars as short as {}.", tf.label())).hint(format!("Choose {} or longer.", base.label())));
    }
    let answered = drill.view.items[i].answer.is_some();
    let decision = reveal.at;
    let end = if answered { (bar + horizon_bars(signals, base)).min(dataset.bars.len() - 1) } else { bar };
    let clock = dataset.bars[end].t + base.ms();
    let mut bars = traddy_market::columns(&dataset.bars[..=end], base, tf, clock, instrument, dataset.meta.provenance, None, None, CHART_BARS)?;

    let from = bars.t.first().copied().unwrap_or(decision);
    let first = dataset.bars.partition_point(|b| b.t < (decision - OVERLAY_HISTORY).min(from));
    let mut engine = SignalEngine::new(instrument, base, signals.clone());
    for b in &dataset.bars[first..=bar] {
        engine.on_bar(b);
    }
    let mut overlays = engine.overlays(tf, from, news);
    if !answered {
        hide_market(&mut bars, &mut overlays, instrument.to_price(dataset.bars[bar].c));
    }
    let by = shift(drill.seed, i as u32, decision);
    shift_times(&mut bars, &mut overlays, by);
    Ok(DrillBars { bars, overlays, hidden_after: answered.then_some(decision + by) })
}

fn item_index(drill: &DrillState, item_id: &str) -> ApiResult<usize> {
    drill.view.items.iter().position(|x| x.id == item_id).ok_or_else(|| ApiError::not_found("decision in this drill", item_id))
}

/// Records an answer once and uncovers the reveal of that item only.
pub fn answer_drill(drill: &mut DrillState, item_id: &str, answer: DrillAnswer, elapsed_ms: Ms, now: Ms) -> ApiResult<()> {
    let i = item_index(drill, item_id)?;
    if drill.view.items[i].answer.is_some() {
        return Err(ApiError::invalid("This decision is already answered.").hint("Go on to the next one. A new drill gives new decisions."));
    }
    let mut reveal = drill.hidden.get(i).ok_or_else(|| ApiError::internal("The drill is damaged: this decision has no answer stored."))?.1.clone();
    reveal.points = if answer == reveal.right_answer {
        1.0
    } else if answer == DrillAnswer::Wait {
        POINTS_WAITED
    } else {
        0.0
    };
    let item = &mut drill.view.items[i];
    item.answer = Some(answer);
    item.answered_ms = Some(elapsed_ms.max(0));
    item.reveal = Some(reveal);
    let points = || drill.view.items.iter().filter_map(|x| x.reveal.as_ref()).map(|r| r.points);
    drill.view.answered = points().count() as u32;
    drill.view.points = (points().sum::<f64>() * 10.0).round() / 10.0;
    if drill.view.answered as usize == drill.view.items.len() {
        drill.view.finished_at = Some(now);
    }
    Ok(())
}

/// One score per drill with at least one answer, oldest first. Only answered decisions count; `n` says how many.
pub fn drill_scores(drills: &[DrillState]) -> Vec<DrillScore> {
    let mut out: Vec<DrillScore> = drills
        .iter()
        .filter_map(|d| {
            let done: Vec<(DrillAnswer, &DrillReveal)> = d.view.items.iter().filter_map(|x| Some((x.answer?, x.reveal.as_ref()?))).collect();
            if done.is_empty() {
                return None;
            }
            let waits = done.iter().filter(|(_, r)| r.right_answer == DrillAnswer::Wait).count();
            let waited = done.iter().filter(|(a, r)| r.right_answer == DrillAnswer::Wait && *a == DrillAnswer::Wait).count();
            Some(DrillScore {
                drill_id: d.view.id.clone(),
                kind: d.view.kind.clone(),
                at: d.view.finished_at.unwrap_or(d.view.created_at),
                score_pct: done.iter().map(|(_, r)| r.points).sum::<f64>() / done.len() as f64 * 100.0,
                n: done.len() as u32,
                waited_right_pct: (waits > 0).then_some(waited as f64 / waits as f64 * 100.0),
            })
        })
        .collect();
    out.sort_by(|a, b| (a.at, &a.drill_id).cmp(&(b.at, &b.drill_id)));
    out
}

#[cfg(test)]
mod tests;
