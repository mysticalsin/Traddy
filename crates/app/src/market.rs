//! Pictures of stored markets at one instant, for the command center, the market page and its charts.
//!
//! An engine is warmed up on the bars of about 15 trading days and kept, so asking again for the same instant costs
//! nothing and asking for a slightly later one costs only the bars in between. Where the warm-up starts depends
//! on the instant alone, never on what was asked before, so the same question always gets the same answer.
use crate::{App, Ctx, status};
use std::collections::HashMap;
use std::sync::Arc;
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::{SignalConfig, SignalEngine, StateContext};

/// Three calendar weeks hold about 15 trading days.
const WARM_UP: Ms = 21 * DAY;
const KEEP: usize = 16;
const SPARK: usize = 48;

struct Warm {
    dataset_id: String,
    instrument: Instrument,
    config: SignalConfig,
    start: usize,
    /// Bars fed, counted from the start of the dataset.
    fed: usize,
    /// The last bar fed. A dataset only ever grows at its end, so this tells that the ones before are the same too.
    tail: Option<Bar>,
    engine: SignalEngine,
}

#[derive(Default)]
pub(crate) struct Pictures {
    /// Most recently used last.
    warm: Vec<Warm>,
    news: HashMap<String, (u64, Instrument, Arc<NewsIndex>)>,
}

/// The release schedule for an instrument, built again only when the calendar or the instrument changes.
pub(crate) fn news_index(app: &mut App, instrument: &Instrument) -> ApiResult<Arc<NewsIndex>> {
    let rev = app.revisions.of("news");
    if let Some((then, i, index)) = app.derived.pictures.news.get(&instrument.id)
        && *then == rev
        && i == instrument
    {
        return Ok(index.clone());
    }
    let index = Arc::new(app.news_index(instrument)?);
    app.derived.pictures.news.insert(instrument.id.clone(), (rev, instrument.clone(), index.clone()));
    Ok(index)
}

/// Nothing of a dataset is shown after this instant: the earliest clock of the unfinished replays that use it. Other
/// recorded prices of the same market hold the same future, so they stop there too.
pub(crate) fn curtain(sessions: &[SessionMeta], d: &DatasetMeta) -> Option<Ms> {
    let same = |s: &SessionMeta| s.instrument_id == d.instrument_id && s.provenance != Provenance::Synthetic && d.provenance != Provenance::Synthetic;
    sessions
        .iter()
        .filter(|s| s.kind == SessionKind::Replay && s.status != SessionStatus::Finished)
        .filter(|s| s.dataset_id == d.id || s.config.companions.contains(&d.id) || same(s))
        .map(|s| s.clock)
        .min()
}

/// While a blind session runs, no stored market is shown at all. Cutting off or leaving out only the hidden one would
/// point at it, and at the date. The interface knows this sentence and shows it as a state, not as a failure.
pub(crate) fn nothing_blind(sessions: &[SessionMeta]) -> ApiResult<()> {
    if sessions.iter().any(SessionMeta::veiled) {
        return Err(ApiError::refused("Stored markets stay covered while a blind session runs, because the hidden one would stand out.").hint("Finish the blind session first."));
    }
    Ok(())
}

/// Close of the last bar.
pub(crate) fn end_of(d: &Dataset) -> Ms {
    d.bars.last().map_or(0, |b| b.t + d.meta.base_tf.ms())
}

/// Index of the engine that has seen exactly the bars known at `clock`.
fn warm(app: &mut App, d: &Dataset, instrument: &Instrument, clock: Ms) -> ApiResult<usize> {
    let config = app.signal_config()?;
    let known = d.known_until(clock);
    let Some(last) = known.checked_sub(1).and_then(|i| d.bars.get(i)) else {
        return Err(ApiError::invalid("There is no price data before that moment.").hint("Choose a later time."));
    };
    let from = trading_day_start(last.t - WARM_UP);
    let start = d.bars.partition_point(|b| b.t < from);
    let all = &mut app.derived.pictures.warm;
    let found = all
        .iter()
        .enumerate()
        .filter(|(_, w)| w.start == start && w.fed <= known && w.dataset_id == d.meta.id && w.config == config && w.instrument == *instrument)
        .filter(|(_, w)| w.tail.is_none() || w.tail.as_ref() == w.fed.checked_sub(1).and_then(|i| d.bars.get(i)))
        .max_by_key(|(_, w)| w.fed)
        .map(|(i, _)| i);
    let mut w = match found {
        Some(i) => all.remove(i),
        None => Warm {
            dataset_id: d.meta.id.clone(),
            instrument: instrument.clone(),
            engine: SignalEngine::new(instrument, d.meta.base_tf, config.clone()),
            config,
            start,
            fed: start,
            tail: None,
        },
    };
    for b in d.bars.get(w.fed..known).unwrap_or_default() {
        w.engine.on_bar(b);
    }
    w.fed = known;
    w.tail = Some(*last);
    if all.len() >= KEEP {
        all.remove(0);
    }
    all.push(w);
    Ok(all.len() - 1)
}

/// The moment a question is about: the one asked for, but never after a running replay's clock or the data's end.
fn moment(app: &App, d: &Dataset, at: Option<Ms>) -> ApiResult<Ms> {
    let sessions = app.session_metas()?;
    nothing_blind(&sessions)?;
    let end = end_of(d).min(curtain(&sessions, &d.meta).unwrap_or(Ms::MAX));
    Ok(at.map_or(end, |t| t.min(end)))
}

struct Facts {
    news: Arc<NewsIndex>,
    blockers: Vec<String>,
    max_quote_age_ms: Option<i64>,
}

fn picture(app: &mut App, ctx: &Ctx, d: &Dataset, instrument: &Instrument, clock: Ms, correlations: Vec<Correlation>) -> ApiResult<(usize, MarketState)> {
    let facts = Facts {
        news: news_index(app, instrument)?,
        blockers: status::blockers(app)?,
        max_quote_age_ms: app.settings()?.limits.max_quote_age_ms,
    };
    let i = app.measure("features", |app| warm(app, d, instrument, clock))?;
    let state = app.measure("evidence", |app| {
        let w = app.derived.pictures.warm.get(i)?;
        let live = d.meta.provenance == Provenance::LiveFile;
        // A live file that has gone quiet is judged against the present, not against its own last bar.
        let now = if live { clock.max(ctx.now) } else { clock };
        Some(w.engine.market_state(&StateContext {
            dataset_id: d.meta.id.clone(),
            provenance: d.meta.provenance,
            now: ctx.now,
            live,
            max_quote_age_ms: facts.max_quote_age_ms,
            news: facts.news.context(now, w.config.news_blackout_min),
            correlations,
            blockers: facts.blockers,
        }))
    });
    state.map(|s| (i, s)).ok_or_else(|| ApiError::internal("The market picture was lost."))
}

pub(crate) fn state(app: &mut App, ctx: &Ctx, dataset_id: &str, at: Option<Ms>) -> ApiResult<MarketState> {
    let d = app.dataset(dataset_id)?;
    let instrument = app.instrument(&d.meta.instrument_id)?;
    let clock = moment(app, &d, at)?;
    // A replay of another market holds back its future here as well.
    let sessions = app.session_metas()?;
    let correlations = correlations(app, &d, clock, |o| curtain(&sessions, o))?;
    Ok(picture(app, ctx, &d, &instrument, clock, correlations)?.1)
}

pub(crate) fn overlays(app: &mut App, dataset_id: &str, tf: Tf, from: Ms, at: Option<Ms>) -> ApiResult<Overlays> {
    let d = app.dataset(dataset_id)?;
    let instrument = app.instrument(&d.meta.instrument_id)?;
    let clock = moment(app, &d, at)?;
    let news = news_index(app, &instrument)?;
    let i = warm(app, &d, &instrument, clock)?;
    let w = app.derived.pictures.warm.get(i).ok_or_else(|| ApiError::internal("The market picture was lost."))?;
    Ok(w.engine.overlays(tf, from, &news))
}

pub(crate) fn watch(app: &mut App, ctx: &Ctx) -> ApiResult<Vec<WatchRow>> {
    let sessions = app.session_metas()?;
    nothing_blind(&sessions)?;
    let sets: Vec<DatasetMeta> = app.all("datasets")?;
    let mut out = Vec::new();
    for meta in sets {
        if meta.bars == 0 {
            continue;
        }
        let d = app.dataset(&meta.id)?;
        let clock = end_of(&d).min(curtain(&sessions, &meta).unwrap_or(Ms::MAX));
        if d.known_until(clock) == 0 {
            continue;
        }
        let instrument = app.instrument(&meta.instrument_id)?;
        let (i, s) = picture(app, ctx, &d, &instrument, clock, Vec::new())?;
        let spark = app.derived.pictures.warm.get(i).map(|w| {
            let bars = w.engine.bars(Tf::M15.max(meta.base_tf));
            bars.iter().skip(bars.len().saturating_sub(SPARK)).map(|b| instrument.to_price(b.c)).collect()
        });
        out.push(WatchRow {
            dataset_id: meta.id,
            instrument_id: meta.instrument_id,
            name: meta.name,
            provenance: meta.provenance,
            at: s.event_time,
            price: s.price,
            price_decimals: instrument.price_decimals,
            change_day_pct: s.change_day_pct,
            state: s.wave.state,
            direction: s.wave.direction,
            decision: s.decision,
            score: s.evidence.score,
            session: s.session.name,
            regime: s.volatility.regime,
            spark: spark.unwrap_or_default(),
        });
    }
    Ok(out)
}

const SLOT: Ms = 15 * MINUTE;
const SPAN: Ms = 7 * DAY;

/// Last close in each finished quarter hour of the week before `clock`.
fn quarter_closes(d: &Dataset, clock: Ms) -> HashMap<Ms, f64> {
    let end = clock.div_euclid(SLOT) * SLOT;
    let from = d.bars.partition_point(|b| b.t < end - SPAN);
    let to = d.known_until(end);
    // Later bars overwrite earlier ones of the same quarter hour.
    d.bars.get(from..to).unwrap_or_default().iter().map(|b| (b.t.div_euclid(SLOT), b.c as f64)).collect()
}

fn returns(closes: &HashMap<Ms, f64>) -> HashMap<Ms, f64> {
    closes.iter().filter_map(|(k, c)| closes.get(&(k - 1)).filter(|p| **p > 0.0 && *c > 0.0).map(|p| (*k, math::ln(c / p)))).collect()
}

/// How closely other stored markets moved with this one in the last week, using nothing later than `clock`, nor than
/// what `held` says about the other one.
pub(crate) fn correlations(app: &mut App, d: &Dataset, clock: Ms, held: impl Fn(&DatasetMeta) -> Option<Ms>) -> ApiResult<Vec<Correlation>> {
    if d.meta.base_tf > Tf::M15 {
        return Ok(Vec::new());
    }
    let others: Vec<DatasetMeta> = app.all("datasets")?;
    let mine = returns(&quarter_closes(d, clock));
    let mut out: Vec<Correlation> = Vec::new();
    let near = others.into_iter().filter(|o| o.instrument_id != d.meta.instrument_id && o.base_tf <= Tf::M15 && o.from < clock && o.to > clock - SPAN);
    for o in near {
        // Invented and recorded markets have nothing to do with each other.
        if out.len() >= 8 || (o.provenance == Provenance::Synthetic) != (d.meta.provenance == Provenance::Synthetic) {
            continue;
        }
        if out.iter().any(|c| c.instrument_id == o.instrument_id) {
            continue;
        }
        let other = app.dataset(&o.id)?;
        let theirs = returns(&quarter_closes(&other, clock.min(held(&o).unwrap_or(Ms::MAX))));
        let mut pairs: Vec<(Ms, f64, f64)> = mine.iter().filter_map(|(k, a)| theirs.get(k).map(|b| (*k, *a, *b))).collect();
        // Sums of floating point numbers depend on the order, and a map has none.
        pairs.sort_by_key(|p| p.0);
        if let Some(value) = pearson(&pairs) {
            out.push(Correlation { instrument_id: o.instrument_id, value, samples: pairs.len() as u32, window: "15-minute moves over the last week".into() });
        }
    }
    out.sort_by(|a, b| b.value.abs().total_cmp(&a.value.abs()));
    Ok(out)
}

fn pearson(pairs: &[(Ms, f64, f64)]) -> Option<f64> {
    if pairs.len() < 50 {
        return None;
    }
    let n = pairs.len() as f64;
    let (ma, mb) = (pairs.iter().map(|p| p.1).sum::<f64>() / n, pairs.iter().map(|p| p.2).sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (_, a, b) in pairs {
        ab += (a - ma) * (b - mb);
        aa += (a - ma) * (a - ma);
        bb += (b - mb) * (b - mb);
    }
    let r = ab / (aa * bb).sqrt();
    r.is_finite().then_some(r)
}
