use crate::params::*;
use crate::{App, Ctx};
use std::collections::HashMap;
use std::sync::Arc;
use traddy_domain::*;
use traddy_signals::{SignalConfig, SignalEngine};

/// The instant the calendar may know about. While a replay is shown, results after its clock stay hidden, so the
/// calendar cannot tell what the replay is supposed to hide. An agent looks at no screen and may ask about any
/// instant, so for it every unfinished replay counts.
fn as_of(app: &App, ctx: &Ctx) -> ApiResult<Ms> {
    let sessions: Vec<SessionMeta> = match app.active_session_id()? {
        _ if ctx.actor == Actor::Tool => app.all("sessions")?,
        Some(id) => app.load("sessions", &id)?.into_iter().collect(),
        None => Vec::new(),
    };
    let replays = sessions.iter().filter(|s| s.kind == SessionKind::Replay && s.status != SessionStatus::Finished);
    // In a blind replay the last release with a result would give the hidden date away, so no results are shown.
    Ok(replays.map(|s| if s.config.blind { 0 } else { s.clock }).fold(ctx.now, Ms::min))
}

/// `news.calendar`: Releases with first-published values.
pub fn calendar(app: &mut App, ctx: &Ctx, p: NewsFilter) -> ApiResult<NewsCalendar> {
    let limit = as_of(app, ctx)?;
    let known = p.as_of.map_or(limit, |t| t.min(limit));
    Ok(traddy_news::query(&app.news()?, &p, Some(known)))
}

/// Writes only what differs from the stored calendar and forgets the copy in memory.
fn store_ledger(app: &mut App, before: &[NewsEvent], after: &[NewsEvent]) -> ApiResult<()> {
    let old: HashMap<&str, &NewsEvent> = before.iter().map(|e| (e.id.as_str(), e)).collect();
    for e in after {
        if old.get(e.id.as_str()).is_none_or(|o| *o != e) {
            app.save("news", &e.id, e)?;
        }
    }
    let kept: std::collections::HashSet<&str> = after.iter().map(|e| e.id.as_str()).collect();
    for e in before.iter().filter(|e| !kept.contains(e.id.as_str())) {
        app.remove("news", &e.id)?;
    }
    app.cache.news = None;
    Ok(())
}

/// `news.import`: Imports a calendar file.
pub fn import(app: &mut App, ctx: &Ctx, mut p: NewsImportParams) -> ApiResult<ImportSummary> {
    p.source = p.source.trim().to_string();
    if p.source.is_empty() || p.source.chars().count() > 80 {
        return Err(ApiError::invalid("The calendar needs the name of its source, at most 80 characters long.")
            .hint("Write where the file came from, so its releases can be recognised and removed later."));
    }
    p.source_url = p.source_url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
    if p.source_url.as_ref().is_some_and(|u| !(u.starts_with("https://") || u.starts_with("http://")) || u.len() > 2_000) {
        return Err(ApiError::invalid("The address of the calendar is not a web address.").hint("Start it with https://, or leave it empty."));
    }
    let (events, read) = traddy_news::import(&p, ctx.now)?;
    let before = app.news()?;
    let mut ledger = before.as_ref().clone();
    let merged = traddy_news::merge(&mut ledger, events, ctx.now);
    traddy_news::score_surprises(&mut ledger);
    store_ledger(app, &before, &ledger)?;
    let sum = ImportSummary {
        imported: merged.imported,
        duplicates: read.duplicates + merged.duplicates,
        skipped: read.skipped + merged.skipped,
        errors: read.errors.into_iter().chain(merged.errors).collect(),
        notes: read.notes.into_iter().chain(merged.notes).collect(),
    };
    app.audit(
        ctx,
        "data",
        &p.source,
        format!("Imported a news calendar from \"{}\": {} new releases, {} already known, {} rows left out.", p.source, sum.imported, sum.duplicates, sum.skipped),
        None,
    )?;
    Ok(sum)
}

/// `news.remove_source`: Removes everything one source supplied.
pub fn remove_source(app: &mut App, ctx: &Ctx, p: SourceNameParams) -> ApiResult<Empty> {
    let before = app.news()?;
    let mut after: Vec<NewsEvent> = before.iter().filter(|e| e.source != p.source).cloned().collect();
    let gone = before.len() - after.len();
    if gone == 0 {
        return Err(ApiError::new("not_found", format!("No release in the calendar comes from \"{}\".", p.source)));
    }
    // The usual size of a surprise was measured with the releases that just left.
    traddy_news::score_surprises(&mut after);
    store_ledger(app, &before, &after)?;
    app.audit(ctx, "data", &p.source, format!("Removed {gone} calendar releases that came from \"{}\".", p.source), None)?;
    Ok(Empty {})
}

/// `news.names`: Distinct releases and how often they occur.
pub fn names(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<EventName>> {
    Ok(traddy_news::names(&app.news()?))
}

/// When the wave engine confirmed waves on a dataset. Reading months of bars takes a moment, so the answer is kept
/// for as long as neither the bars nor the definitions change.
fn wave_times(app: &mut App, dataset: &traddy_market::Dataset, instrument: &Instrument, config: SignalConfig) -> Arc<Vec<Ms>> {
    let key = format!("{}|{}", dataset.meta.content_hash, hash_json(&(&config, instrument)));
    if let Some(v) = app.cache.wave_times.get(&key) {
        return v.clone();
    }
    let mut engine = SignalEngine::new(instrument, dataset.meta.base_tf, config);
    let times: Vec<Ms> = dataset
        .bars
        .iter()
        .flat_map(|b| engine.on_bar(b))
        .filter(|t| t.to == WaveState::WaveConfirmed)
        .map(|t| t.at)
        .collect();
    let times = Arc::new(times);
    if app.cache.wave_times.len() >= 32 {
        app.cache.wave_times.clear();
    }
    app.cache.wave_times.insert(key, times.clone());
    times
}

/// `news.study`: What happened after a release, with uncertainty.
pub fn study(app: &mut App, _ctx: &Ctx, mut p: ImpactParams) -> ApiResult<ImpactStudy> {
    if p.event.trim().is_empty() {
        return Err(ApiError::invalid("Choose a release to study.").hint("The list of releases is in the calendar."));
    }
    let dataset = app.dataset(&p.dataset_id)?;
    let instrument = app.instrument(&dataset.meta.instrument_id)?;
    // A running replay hides what came after its clock, here as everywhere.
    let sessions = app.session_metas()?;
    crate::market::nothing_blind(&sessions)?;
    if let Some(clock) = crate::market::curtain(&sessions, &dataset.meta) {
        p.as_of = Some(p.as_of.map_or(clock, |t| t.min(clock)));
    }
    let config = app.signal_config()?;
    let waves = wave_times(app, &dataset, &instrument, config);
    let beliefs: Vec<NewsHypothesis> = app.all("beliefs")?;
    traddy_news::study(&p, &dataset, &instrument, &app.news()?, &beliefs, &waves)
}

/// `news.beliefs`: Stated beliefs about releases.
pub fn beliefs(app: &mut App, _ctx: &Ctx, p: BeliefFilter) -> ApiResult<Vec<NewsHypothesis>> {
    let wanted = p.instrument_id.filter(|i| !i.is_empty());
    let mut all: Vec<NewsHypothesis> = app.all("beliefs")?;
    all.retain(|b| wanted.as_ref().is_none_or(|i| b.instrument_id == *i));
    all.sort_by(|a, b| (&a.namespace, &a.instrument_id, &a.event, &a.id).cmp(&(&b.namespace, &b.instrument_id, &b.event, &b.id)));
    Ok(all)
}

/// Stores the beliefs a text states. Returns how many were new, how many were known, and the lines that could not
/// be read.
pub(crate) fn add_beliefs(app: &mut App, text: &str, namespace: &str) -> ApiResult<(u32, u32, Vec<String>)> {
    let (found, unread) = traddy_news::parse_beliefs(text, namespace);
    let (mut new, mut known) = (0, 0);
    for b in found {
        if app.store.get("beliefs", &b.id)?.is_some() {
            known += 1;
        } else {
            app.save("beliefs", &b.id, &b)?;
            new += 1;
        }
    }
    Ok((new, known, unread))
}

/// `news.import_beliefs`: Reads notes about how releases move markets.
pub fn import_beliefs(app: &mut App, ctx: &Ctx, p: BeliefsParams) -> ApiResult<ImportSummary> {
    let namespace = p.namespace.trim().to_string();
    if namespace.is_empty() || namespace.chars().count() > 80 {
        return Err(ApiError::invalid("The notes need the name of their author, at most 80 characters long.")
            .hint("Beliefs of different authors are kept apart."));
    }
    if p.text.trim().is_empty() {
        return Err(ApiError::invalid("The notes are empty.").hint("Name the market on one line and write a belief below it, such as \"XAU/USD:\" and then \"- CPI m/m: good news bearish, bad news bullish\"."));
    }
    let (imported, duplicates, unread) = add_beliefs(app, &p.text, &namespace)?;
    let mut notes = Vec::new();
    if imported + duplicates == 0 {
        notes.push("No belief could be read. Put the instrument on a heading line and name one release per line.".to_string());
    }
    notes.push("Beliefs are shown next to what the data says. They never become a signal.".to_string());
    // The parser joins wrapped lines, so a line number would point at the wrong place. The text itself is shown.
    let errors: Vec<RowError> = unread.iter().map(|t| RowError { line: line_of(&p.text, t), message: format!("Not understood: \"{}\".", clip(t, 160)) }).collect();
    app.audit(ctx, "data", &namespace, format!("Imported {imported} stated beliefs about news releases. {} lines were not understood.", errors.len()), None)?;
    Ok(ImportSummary { imported, duplicates, skipped: errors.len() as u32, errors, notes })
}

fn line_of(text: &str, part: &str) -> u32 {
    let start: String = part.chars().take(24).collect();
    text.lines().position(|l| l.contains(&start)).map_or(0, |i| i as u32 + 1)
}

pub(crate) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.into() } else { format!("{}...", text.chars().take(max).collect::<String>()) }
}

/// `news.remove_beliefs`: Removes one author's beliefs.
pub fn remove_beliefs(app: &mut App, ctx: &Ctx, p: NamespaceParams) -> ApiResult<Empty> {
    let gone: Vec<NewsHypothesis> = app.all::<NewsHypothesis>("beliefs")?.into_iter().filter(|b| b.namespace == p.namespace).collect();
    if gone.is_empty() {
        return Err(ApiError::new("not_found", format!("There are no beliefs from \"{}\".", p.namespace)));
    }
    for b in &gone {
        app.remove("beliefs", &b.id)?;
    }
    app.audit(ctx, "data", &p.namespace, format!("Removed {} stated beliefs about news releases.", gone.len()), None)?;
    Ok(Empty {})
}
