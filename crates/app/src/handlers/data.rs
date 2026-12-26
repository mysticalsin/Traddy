use crate::params::*;
use crate::{App, Ctx, market, status};
use traddy_domain::*;
use traddy_market::Dataset;

/// `instruments.list`: Every known instrument.
pub fn instruments(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<Instrument>> {
    app.instruments()
}

/// `instruments.resolve`: Finds an instrument, and says when a name is ambiguous.
pub fn resolve_instrument(app: &mut App, _ctx: &Ctx, p: QueryParams) -> ApiResult<InstrumentMatch> {
    Ok(traddy_market::registry::resolve(&app.instruments()?, &p.query))
}

fn bad<T>(message: impl Into<String>, hint: &str) -> ApiResult<T> {
    Err(ApiError::invalid(message).hint(hint))
}

fn check_instrument(i: &Instrument) -> ApiResult<()> {
    let text = |s: &str, max: usize| !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control);
    if !text(&i.id, 24) || !i.id.chars().all(|c| c.is_ascii_alphanumeric() || "._-!".contains(c)) {
        return bad("An instrument needs an id of up to 24 letters and digits.", "Use the symbol, for example EURUSD.");
    }
    if !text(&i.symbol, 32) || !text(&i.name, 120) || !text(&i.underlying, 40) || !text(&i.qty_label, 20) {
        return bad("Symbol, name, underlying market and the word for a size must all be filled in.", "Keep each to one short line.");
    }
    if i.quote_ccy.len() != 3 || !i.quote_ccy.chars().all(|c| c.is_ascii_uppercase()) {
        return bad(format!("\"{}\" is not a currency code.", i.quote_ccy), "Use three capital letters, for example USD.");
    }
    if !(i.tick_size.is_finite() && (1e-9..=1e6).contains(&i.tick_size)) {
        return bad("The tick size must be above zero.", "It is the smallest price step, for example 0.01 for gold.");
    }
    let steps = i.tick_size * 10f64.powi(i.price_decimals.min(12) as i32);
    if i.price_decimals > 9 || steps < 0.999 || (steps - steps.round()).abs() > 1e-6 * steps.max(1.0) {
        return bad(format!("A tick of {} cannot be written with {} decimals.", i.tick_size, i.price_decimals), "Raise the number of decimals until the tick size fits.");
    }
    let sizes = [i.qty_step, i.min_qty, i.max_qty];
    if sizes.iter().any(|q| !(q.is_finite() && *q > 0.0 && *q <= 1e9)) || i.min_qty > i.max_qty || i.min_qty < i.qty_step * 0.999_999 {
        return bad("The sizes do not fit together.", "Step, smallest and largest size must be above zero, and the smallest at least one step and at most the largest.");
    }
    if !(1..=1_000_000_000_000_000).contains(&i.tick_value_micros) {
        return bad("The value of one tick must be above zero.", "It is what one tick is worth for one size step, for example 0.01 USD for 0.01 lots of gold.");
    }
    if !(0..=1_000_000_000_000).contains(&i.commission_micros) {
        return bad("The commission cannot be negative.", "Enter 0 when there is none.");
    }
    if !(0..=1_000_000).contains(&i.typical_spread_ticks) {
        return bad("The usual spread must be 0 or more ticks.", "Count it in ticks: 0.25 on gold is 25.");
    }
    let h = &i.hours;
    let minutes = [Some(h.week_open_min), Some(h.week_close_min), h.break_start_min, h.break_end_min];
    if minutes.into_iter().flatten().any(|m| m > 1440) || h.break_start_min.is_some() != h.break_end_min.is_some() || (h.break_start_min.is_some() && h.break_start_min == h.break_end_min) {
        return bad("The trading hours do not fit into a day.", "Times are minutes after midnight, from 0 to 1440, and a break needs a start and an end.");
    }
    if i.aliases.len() > 50 || i.aliases.iter().any(|a| !text(a, 60)) || i.note.as_ref().is_some_and(|n| n.len() > 2_000) {
        return bad("Other names must be short single lines, at most 50 of them.", "Shorten the list or the note.");
    }
    Ok(())
}

/// What differs, for the log, without repeating texts.
fn instrument_changes(a: &Instrument, b: &Instrument) -> Vec<String> {
    let rows = |i: &Instrument| {
        [
            ("tick size", i.tick_size.to_string()),
            ("decimals", i.price_decimals.to_string()),
            ("size step", i.qty_step.to_string()),
            ("smallest size", i.min_qty.to_string()),
            ("largest size", i.max_qty.to_string()),
            ("tick value", format!("{} {}", i.tick_value_micros as f64 / 1e6, i.quote_ccy)),
            ("commission", (i.commission_micros as f64 / 1e6).to_string()),
            ("usual spread", format!("{} ticks", i.typical_spread_ticks)),
            ("conversion by price", i.convert_by_price.to_string()),
            ("hours", format!("{:?} {}-{} break {:?}-{:?}", i.hours.zone, i.hours.week_open_min, i.hours.week_close_min, i.hours.break_start_min, i.hours.break_end_min)),
        ]
    };
    rows(a).into_iter().zip(rows(b)).filter(|(x, y)| x.1 != y.1).map(|(x, y)| format!("{} from {} to {}", x.0, x.1, y.1)).collect()
}

/// `instruments.save`: Corrects or confirms an instrument's contract numbers.
pub fn save_instrument(app: &mut App, ctx: &Ctx, p: InstrumentSaveParams) -> ApiResult<Instrument> {
    let mut new = p.instrument;
    check_instrument(&new)?;
    let old: Option<Instrument> = app.load("instruments", &new.id)?;
    let changes = old.as_ref().map(|o| instrument_changes(o, &new)).unwrap_or_default();
    // Changed numbers are unchecked numbers. Only the trader's own confirmation counts, never what was sent.
    new.verified_at = if p.confirmed { Some(ctx.now) } else { old.as_ref().filter(|_| changes.is_empty()).and_then(|o| o.verified_at) };
    let retick = old.as_ref().filter(|o| o.tick_size != new.tick_size).map(|o| o.tick_size);
    if let Some(before) = retick {
        change_tick(app, &new, before)?;
    }
    app.save("instruments", &new.id, &new)?;
    let what = match (&old, changes.is_empty()) {
        (None, _) => format!("{} was added.", new.id),
        (Some(_), true) => format!("{} was saved with the same contract numbers.", new.id),
        (Some(_), false) => format!("{} changed: {}.", new.id, changes.join(", ")),
    };
    let confirmed = if p.confirmed { " The trader confirmed the numbers against their own broker." } else { "" };
    app.audit(ctx, "data", &new.id, format!("{what}{confirmed}"), None)?;
    Ok(new)
}

/// Stored bars count in ticks, so a new tick size must rewrite them. That is exact only for a finer grid, and only
/// honest when no result depends on the data yet.
fn change_tick(app: &mut App, new: &Instrument, before: f64) -> ApiResult<()> {
    let sets: Vec<DatasetMeta> = app.all("datasets")?;
    let sets: Vec<DatasetMeta> = sets.into_iter().filter(|d| d.instrument_id == new.id).collect();
    if sets.is_empty() {
        return Ok(());
    }
    // Naming the session that stands in the way would say what a blind one runs on.
    if app.session_metas()?.iter().any(SessionMeta::veiled) {
        return Err(ApiError::refused("No tick size can change while a blind session runs.").hint("Finish the blind session first."));
    }
    let ratio = before / new.tick_size;
    let k = ratio.round();
    if k < 1.0 || (ratio - k).abs() > 1e-6 * k {
        return bad(
            format!("Prices of {} are stored in steps of {before}, which steps of {} cannot hold exactly.", new.id, new.tick_size),
            "Delete its datasets, change the tick size, then import them again. Nothing was changed.",
        );
    }
    for meta in sets {
        let users = users_of(app, &meta.id)?;
        if !users.is_empty() {
            return Err(ApiError::refused(format!("The tick size cannot change while results depend on it. \"{}\" is used by {}.", meta.name, users.join(", ")))
                .hint("Add the instrument under another id instead. Nothing was changed."));
        }
        let mut d = app.dataset(&meta.id)?.as_ref().clone();
        let k = k as i64;
        for b in &mut d.bars {
            (b.o, b.h, b.l, b.c) = (b.o * k, b.h * k, b.l * k, b.c * k);
            b.s = b.s.saturating_mul(k as i32);
        }
        // Appending the last bar again refreshes the hash and the quality report.
        if let Some(last) = d.bars.pop() {
            d.append(&[last], new);
        }
        app.put_dataset(d)?;
    }
    Ok(())
}

/// `data.list`: Stored price data.
pub fn list(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<DatasetMeta>> {
    let mut all: Vec<DatasetMeta> = app.all("datasets")?;
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| a.id.cmp(&b.id)));
    Ok(all)
}

/// `data.preview`: Looks at a price file without importing it.
pub fn preview(app: &mut App, _ctx: &Ctx, p: PreviewParams) -> ApiResult<ImportPreview> {
    traddy_market::import::preview(&p.content, &p.file_name, &app.instruments()?)
}

fn dataset_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        return bad("A dataset needs a name of at most 120 characters.", "Say which market and period it covers.");
    }
    Ok(name.into())
}

fn stored(app: &mut App, dataset: Dataset) -> ApiResult<ImportedDataset> {
    let d = app.put_dataset(dataset)?;
    Ok(ImportedDataset { meta: d.meta.clone(), quality: d.quality.clone() })
}

/// `data.import`: Imports a price file.
pub fn import(app: &mut App, ctx: &Ctx, mut p: ImportBarsParams) -> ApiResult<ImportedDataset> {
    p.name = dataset_name(if p.name.trim().is_empty() { &p.file_name } else { &p.name })?;
    let instrument = app.instrument(&p.instrument_id)?;
    let id = app.new_id("data")?;
    let dataset = Dataset::import(&p, &instrument, &id, ctx.now)?;
    let all: Vec<DatasetMeta> = app.all("datasets")?;
    if let Some(twin) = all.iter().find(|d| d.instrument_id == dataset.meta.instrument_id && d.content_hash == dataset.meta.content_hash) {
        return Err(ApiError::refused(format!("This file holds the same bars as \"{}\", so it was not imported again.", twin.name)).hint("Use the dataset you already have."));
    }
    let out = stored(app, dataset)?;
    let m = &out.meta;
    app.audit(
        ctx,
        "data",
        &m.id,
        format!("Imported {} bars of {} from {} to {} UTC. Quality: {}.", m.bars, m.instrument_id, iso_minute(m.from), iso_minute(m.to), verdict_word(m.verdict)),
        m.source_sha256.clone(),
    )?;
    Ok(out)
}

fn verdict_word(v: QualityVerdict) -> &'static str {
    match v {
        QualityVerdict::Usable => "usable",
        QualityVerdict::Degraded => "usable with gaps",
        QualityVerdict::Rejected => "not good enough for conclusions",
    }
}

/// `data.generate`: Generates a labelled synthetic market.
pub fn generate(app: &mut App, ctx: &Ctx, mut p: GenerateParams) -> ApiResult<ImportedDataset> {
    p.name = p.name.map(|n| dataset_name(&n)).transpose()?;
    let instrument = app.instrument(&p.instrument_id)?;
    let id = app.new_id("data")?;
    let out = stored(app, Dataset::generate(&p, &instrument, &id, ctx.now)?)?;
    app.audit(ctx, "data", &out.meta.id, format!("Generated {} synthetic bars of {} from seed {}.", out.meta.bars, p.instrument_id, p.seed), None)?;
    Ok(out)
}

/// `data.edit`: Renames a dataset or notes its licence.
pub fn edit(app: &mut App, ctx: &Ctx, p: DatasetEditParams) -> ApiResult<DatasetMeta> {
    let mut d = app.dataset(&p.id)?.as_ref().clone();
    let mut what = Vec::new();
    if let Some(name) = p.name.map(|n| dataset_name(&n)).transpose()?.filter(|n| *n != d.meta.name) {
        d.meta.name = name;
        what.push("name");
    }
    if let Some(note) = p.license_note.map(|n| n.trim().to_string()).filter(|n| *n != d.meta.license_note) {
        if note.chars().count() > 1_000 {
            return bad("The licence note is longer than 1,000 characters.", "Keep the main terms and a link.");
        }
        d.meta.license_note = note;
        what.push("licence note");
    }
    if what.is_empty() {
        return Ok(d.meta);
    }
    let meta = app.put_dataset(d)?.meta.clone();
    app.audit(ctx, "data", &meta.id, format!("The {} of a dataset changed.", what.join(" and the ")), None)?;
    Ok(meta)
}

/// True when some field about a dataset anywhere in the document names this one.
fn names_dataset(v: &serde_json::Value, id: &str, about: bool) -> bool {
    match v {
        serde_json::Value::String(s) => about && s == id,
        serde_json::Value::Array(a) => a.iter().any(|x| names_dataset(x, id, about)),
        serde_json::Value::Object(o) => o.iter().any(|(k, x)| names_dataset(x, id, k.contains("dataset"))),
        _ => false,
    }
}

/// What would break without this dataset, in words.
pub(crate) fn users_of(app: &mut App, id: &str) -> ApiResult<Vec<String>> {
    let mut out = Vec::new();
    for s in app.session_metas()? {
        if s.dataset_id == id || s.config.companions.iter().any(|c| c == id) {
            out.push(format!("the session \"{}\"", s.name));
        }
    }
    for e in super::research::entries(app)? {
        if e.summary.dataset_id == id {
            out.push(format!("the experiment \"{}\"", e.summary.name));
        }
    }
    for d in app.all::<serde_json::Value>("drills")? {
        if names_dataset(&d, id, false) {
            let title = d.get("title").or_else(|| d.get("drill").and_then(|x| x.get("title"))).and_then(|t| t.as_str()).unwrap_or("practice");
            out.push(format!("the drill \"{title}\""));
        }
    }
    if crate::feed::dataset_id(app)?.as_deref() == Some(id) {
        out.push("the live file".into());
    }
    Ok(out)
}

/// `data.delete`: Deletes a dataset that nothing depends on.
pub fn delete(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    let meta: DatasetMeta = app.need("datasets", "dataset", &p.id)?;
    // The refusal below names what uses the data, and that would say what a blind session runs on.
    if app.session_metas()?.iter().any(SessionMeta::veiled) {
        return Err(ApiError::refused("No price data can be deleted while a blind session runs, because one dataset is in use.").hint("Finish the blind session first."));
    }
    let users = users_of(app, &p.id)?;
    if !users.is_empty() {
        let (shown, rest) = users.split_at(users.len().min(5));
        let more = if rest.is_empty() { String::new() } else { format!(" and {} more", rest.len()) };
        return Err(ApiError::refused(format!("\"{}\" cannot be deleted because it is used by {}{more}.", meta.name, shown.join(", ")))
            .hint("Delete those first. Experiments stay in the registry for good, and so does their data."));
    }
    app.remove("datasets", &p.id)?;
    app.store.delete_blob(&format!("bars/{}", p.id))?;
    app.cache.datasets.remove(&p.id);
    let mut settings = app.settings()?;
    if settings.default_config.companions.contains(&p.id) {
        settings.default_config.companions.retain(|c| *c != p.id);
        app.save("settings", "main", &settings)?;
        app.cache.settings = Some(settings);
    }
    app.audit(ctx, "data", &p.id, format!("Deleted {} of {}.", status::plural(meta.bars as usize, "bar"), meta.instrument_id), Some(meta.content_hash))?;
    Ok(Empty {})
}

/// `data.quality`: Gaps, spikes and coverage of a dataset.
pub fn quality(app: &mut App, _ctx: &Ctx, p: IdParams) -> ApiResult<QualityReport> {
    Ok(app.dataset(&p.id)?.quality.clone())
}

const DEFAULT_BARS: u32 = 1_500;
const MAX_BARS: u32 = 20_000;

/// `data.bars`: Bars for a chart. Without `after` the newest come first in line, with it the ones that follow it.
/// While a replay runs on the data, nothing after its clock is shown.
pub fn bars(app: &mut App, _ctx: &Ctx, p: DataBarsParams) -> ApiResult<BarsCol> {
    let d = app.dataset(&p.dataset_id)?;
    let instrument = app.instrument(&d.meta.instrument_id)?;
    let sessions = app.session_metas()?;
    market::nothing_blind(&sessions)?;
    let hidden_from = market::curtain(&sessions, &d.meta).unwrap_or(Ms::MAX);
    let clock = market::end_of(&d).min(hidden_from);
    let known = d.bars.get(..d.known_until(clock)).unwrap_or_default();
    let limit = p.limit.unwrap_or(DEFAULT_BARS).clamp(1, MAX_BARS) as usize;
    let before = match p.after {
        Some(after) if p.before.is_none() => page_end(known, p.tf, after, limit),
        _ => p.before,
    };
    traddy_market::columns(known, d.meta.base_tf, p.tf, clock, &instrument, d.meta.provenance, p.after, before, limit)
}

/// Reading on from `after` must not skip anything, so a page holds the first `limit` bars and ends where the next
/// one opens. Empty when the rest fits.
fn page_end(known: &[Bar], tf: Tf, after: Ms, limit: usize) -> Option<Ms> {
    let first = known.partition_point(|b| tf.open_of(b.t) < after);
    let (mut found, mut last) = (0, None);
    for b in known.get(first..)? {
        let t = tf.open_of(b.t);
        if last != Some(t) {
            if found == limit {
                return Some(t);
            }
            (found, last) = (found + 1, Some(t));
        }
    }
    None
}

/// `market.watch`: One line per market: price, wave state and decision.
pub fn watch(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<Vec<WatchRow>> {
    market::watch(app, ctx)
}

/// `market.state`: The full picture of one market at one instant.
pub fn market_state(app: &mut App, ctx: &Ctx, p: MarketAtParams) -> ApiResult<MarketState> {
    market::state(app, ctx, &p.dataset_id, p.at)
}

/// `market.overlays`: Levels, swings, waves, sessions and news for a chart.
pub fn overlays(app: &mut App, _ctx: &Ctx, p: MarketOverlayParams) -> ApiResult<Overlays> {
    market::overlays(app, &p.dataset_id, p.tf, p.from, p.at)
}

/// `feed.status`: State of the live file feed.
pub fn feed_status(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<FeedStatusView> {
    crate::feed::status(app, ctx)
}

/// `feed.configure`: Points the live feed at a file, or turns it off.
pub fn feed_configure(app: &mut App, ctx: &Ctx, p: FeedConfigureParams) -> ApiResult<FeedStatusView> {
    crate::feed::configure(app, ctx, p)
}
