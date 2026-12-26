//! The live file: another program appends bars to it, Traddy reads what was added.
//!
//! The dataset lives here in memory and is saved about once a minute, because saving writes all of its bars. What
//! was read since the last save is kept in `state/feed`, so a restart loses nothing.
use crate::{App, Ctx};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use traddy_domain::*;
use traddy_market::{Dataset, calendar, import};

/// Rows kept to recognise how the file is written.
const SAMPLE: usize = 400;
const SAVE_EVERY: Ms = MINUTE;
/// A row may be corrected right after it was written. Only then is its bar used.
const GRACE: Ms = 2 * SECOND;
/// A price this far from the last one belongs to another instrument.
const JUMP: f64 = 0.2;
/// Bytes before the offset that are looked at again each time. Many programs do not append but write their last
/// bars anew, and then the length of the file says nothing.
const TAIL: usize = 512;

#[derive(Default)]
pub(crate) struct Feed {
    /// Changed by the running request.
    pub touched: bool,
    loaded: bool,
    state: Option<State>,
    data: Option<Arc<Dataset>>,
    /// Why the last look at the file failed.
    trouble: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    enabled: bool,
    path: String,
    instrument_id: String,
    zone: Option<Zone>,
    dataset_id: Option<String>,
    /// The dataset of a feed that was turned off, to carry on with.
    previous: Option<String>,
    offset: u64,
    /// The last bytes read before `offset`.
    #[serde(default)]
    tail: String,
    /// First line, when it names the columns.
    header: Option<String>,
    /// Newest first.
    sample: Vec<String>,
    /// End of the file without a line break: the other program may still be writing it.
    partial: String,
    tf: Option<Tf>,
    /// Read but not complete yet, by open time.
    waiting: BTreeMap<Ms, Bar>,
    /// Used since the dataset was last saved.
    unsaved: Vec<Bar>,
    saved_at: Ms,
    bars_read: u32,
    restarts: u32,
    invalid: u32,
    wrong: u32,
    /// Bars that were changed or added after they had been used. The first version stays.
    late: BTreeSet<Ms>,
    /// The file also holds bars from before the first one that was used.
    #[serde(default)]
    older: bool,
}

/// Reads the stored state once.
fn load(app: &mut App) -> ApiResult<()> {
    if app.desks.feed.loaded {
        return Ok(());
    }
    let state: Option<State> = app.load("state", "feed")?;
    let mut data = None;
    if let Some(s) = &state
        && let Some(id) = &s.dataset_id
        && let Some(bytes) = app.store.get_blob(&format!("bars/{id}"))?
    {
        let mut d = Dataset::decode(&bytes)?;
        if !s.unsaved.is_empty() {
            d.append(&s.unsaved, &app.instrument(&s.instrument_id)?);
        }
        data = Some(Arc::new(d));
    }
    app.desks.feed = Feed { touched: false, loaded: true, state, data, trouble: None };
    Ok(())
}

/// The live dataset, when `id` names it.
pub(crate) fn held(app: &mut App, id: &str) -> ApiResult<Option<Arc<Dataset>>> {
    load(app)?;
    Ok(app.desks.feed.data.clone().filter(|d| d.meta.id == id))
}

/// Someone saved another version of the live dataset, for example with a new name.
pub(crate) fn replaced(app: &mut App, d: &Arc<Dataset>) {
    let f = &mut app.desks.feed;
    if f.data.as_ref().is_some_and(|x| x.meta.id == d.meta.id) {
        f.data = Some(d.clone());
        f.touched = true;
    }
}

/// The dataset being written, while the feed is on.
pub(crate) fn dataset_id(app: &mut App) -> ApiResult<Option<String>> {
    load(app)?;
    Ok(app.desks.feed.state.as_ref().filter(|s| s.enabled).and_then(|s| s.dataset_id.clone()))
}

fn put(app: &mut App, s: State) -> ApiResult<()> {
    app.desks.feed.touched = true;
    app.save("state", "feed", &s)?;
    app.desks.feed.state = Some(s);
    Ok(())
}

/// Reads what was added to the file. Trouble with the file is remembered for the status, not raised, because it is
/// looked at every second.
pub(crate) fn poll(app: &mut App, ctx: &Ctx) -> ApiResult<()> {
    load(app)?;
    let Some(s) = app.desks.feed.state.clone().filter(|s| s.enabled) else { return Ok(()) };
    match read(app, ctx, s) {
        Ok(()) => {
            app.desks.feed.trouble = None;
            Ok(())
        }
        Err(e) if e.code == "internal" => Err(e),
        Err(e) => {
            // `read` changes nothing before it has succeeded.
            app.desks.feed.trouble = Some(e.to_string());
            Ok(())
        }
    }
}

fn read(app: &mut App, ctx: &Ctx, mut s: State) -> ApiResult<()> {
    let instrument = app.instrument(&s.instrument_id)?;
    let mut changed = false;
    // A long history arrives in pieces.
    for _ in 0..64 {
        let start = s.offset.saturating_sub(s.tail.len() as u64);
        let (mut text, mut end) = app.services.read_feed(&s.path, start)?;
        let from_the_top = end != start + text.len() as u64;
        if from_the_top || !text.starts_with(&s.tail) {
            // The other program wrote its file anew. What was used before stays.
            s.restarts += u32::from(from_the_top || end < s.offset);
            if !from_the_top {
                (text, end) = app.services.read_feed(&s.path, 0)?;
            }
            s.header = None;
            s.sample.clear();
            s.partial.clear();
            s.tail.clear();
            // These two are about the rows of the file as it is now.
            (s.invalid, s.wrong) = (0, 0);
        } else {
            text.drain(..s.tail.len());
            if text.is_empty() {
                break;
            }
        }
        changed = true;
        s.offset = end;
        s.tail.push_str(&text);
        let mut cut = s.tail.len().saturating_sub(TAIL);
        while !s.tail.is_char_boundary(cut) {
            cut += 1;
        }
        s.tail.drain(..cut);
        let all = std::mem::take(&mut s.partial) + &text;
        let (whole, rest) = all.rsplit_once('\n').map_or(("", all.as_str()), |(a, b)| (a, b));
        s.partial = rest.into();
        let last = app.desks.feed.data.as_ref().and_then(|d| d.bars.last().copied());
        take_lines(&mut s, whole, &instrument, last)?;
    }
    let usable = s.complete(ctx.now);
    if !usable.is_empty() {
        changed = true;
        add(app, ctx, &mut s, &usable, &instrument)?;
    }
    if !s.unsaved.is_empty() && ctx.now - s.saved_at >= SAVE_EVERY {
        changed = true;
        flush(app, ctx, &mut s)?;
    }
    if changed { put(app, s) } else { Ok(()) }
}

/// Adds complete bars to the dataset, which begins with the first of them.
fn add(app: &mut App, ctx: &Ctx, s: &mut State, bars: &[Bar], instrument: &Instrument) -> ApiResult<()> {
    let mut data = match app.desks.feed.data.take() {
        Some(d) => d,
        None => Arc::new(begin(app, ctx, s, instrument)?),
    };
    app.desks.feed.touched = true;
    let last = data.bars.last().map_or(Ms::MIN, |b| b.t);
    let first_used = data.bars.first().map_or(Ms::MIN, |b| b.t);
    let mut new = Vec::new();
    for b in bars {
        if b.t > last {
            new.push(*b);
        } else if b.t < first_used {
            s.older = true;
        } else if data.bars.binary_search_by_key(&b.t, |x| x.t).ok().and_then(|i| data.bars.get(i)) != Some(b) && s.late.len() < 1_000 {
            s.late.insert(b.t);
        }
    }
    let first = data.bars.is_empty();
    s.bars_read += Arc::make_mut(&mut data).append(&new, instrument);
    s.unsaved.extend(new);
    app.desks.feed.data = Some(data);
    if first { flush(app, ctx, s) } else { Ok(()) }
}

fn begin(app: &mut App, ctx: &Ctx, s: &mut State, instrument: &Instrument) -> ApiResult<Dataset> {
    let id = app.new_id("data")?;
    let tf = s.tf.ok_or_else(|| ApiError::internal("The bar length of the live file is not known."))?;
    s.dataset_id = Some(id.clone());
    // Only the file's name: its folder can hold a person's name.
    let file = s.path.rsplit(['/', '\\']).next().unwrap_or("file").to_string();
    app.audit(ctx, "data", &id, format!("Began a dataset for {} from the live file.", instrument.id), None)?;
    let quality = QualityReport {
        dataset_id: id.clone(),
        bars: 0,
        expected_bars: 0,
        coverage_pct: 0.0,
        gaps: vec![],
        unexpected_missing: 0,
        duplicates_dropped: 0,
        out_of_order_fixed: 0,
        invalid_dropped: 0,
        spikes: vec![],
        has_volume: false,
        has_spread: false,
        verdict: QualityVerdict::Usable,
        notes: vec![],
    };
    let meta = DatasetMeta {
        id,
        name: format!("{} live file", instrument.symbol),
        instrument_id: instrument.id.clone(),
        base_tf: tf,
        provenance: Provenance::LiveFile,
        source: file,
        source_sha256: None,
        content_hash: String::new(),
        bars: 0,
        from: 0,
        to: 0,
        created_at: ctx.now,
        zone: s.zone.unwrap_or(Zone::Utc),
        license_note: String::new(),
        verdict: QualityVerdict::Usable,
        seed: None,
        labelled: false,
    };
    Ok(Dataset { meta, quality, bars: vec![], truth: vec![] })
}

fn flush(app: &mut App, ctx: &Ctx, s: &mut State) -> ApiResult<()> {
    if let Some(d) = app.desks.feed.data.clone() {
        app.store.put_blob(&format!("bars/{}", d.meta.id), &d.encode())?;
        app.save("datasets", &d.meta.id, &d.meta)?;
    }
    s.unsaved.clear();
    s.saved_at = ctx.now;
    Ok(())
}

/// Turns finished lines into waiting bars. The newest version of a repeated bar wins.
fn take_lines(s: &mut State, text: &str, instrument: &Instrument, last: Option<Bar>) -> ApiResult<()> {
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if s.header.is_none() && s.sample.is_empty() && lines.first().is_some_and(|l| !l.trim_start_matches(['\u{feff}', '"', ' ']).starts_with(|c: char| c.is_ascii_digit())) {
        s.header = Some(lines.remove(0).into());
    }
    if let Some((delim, column)) = s.header.as_deref().and_then(symbol_column) {
        let before = lines.len();
        lines.retain(|l| l.split(delim).nth(column).is_none_or(|c| is_named(instrument, c.trim_matches(['"', ' ']))));
        s.wrong += (before - lines.len()) as u32;
    }
    if lines.is_empty() {
        return Ok(());
    }
    let zone = s.zone.unwrap_or(Zone::Utc);
    let content = |new: &[&str], s: &State| {
        let mut out = s.header.clone().map_or(String::new(), |h| h + "\n");
        // Of two rows with the same time the parser keeps the first, so the newest go first.
        for l in new.iter().rev().copied().chain(s.sample.iter().map(String::as_str)) {
            out.push_str(l);
            out.push('\n');
        }
        out
    };
    let parsed = match import::parse(&content(&lines, s), instrument, zone, None) {
        Ok(p) => p,
        // One row says nothing about the length of a bar, so it waits for the next one.
        Err(_) if s.tf.is_none() && s.sample.len() + lines.len() < 3 => {
            s.sample.splice(0..0, lines.iter().rev().map(|l| l.to_string()));
            return Ok(());
        }
        // A few damaged rows must not stop the feed: try them one at a time.
        Err(e) if !s.sample.is_empty() && lines.len() <= 200 => {
            let before = lines.len();
            lines.retain(|l| import::parse(&content(&[l], s), instrument, zone, None).is_ok_and(|p| p.invalid == 0));
            s.invalid += (before - lines.len()) as u32;
            if lines.is_empty() {
                return Ok(());
            }
            import::parse(&content(&lines, s), instrument, zone, None).map_err(|_| e)?
        }
        Err(e) => return Err(e),
    };
    // The rows kept as a sample were passed on when they were new.
    let old = import::parse(&content(&[], s), instrument, zone, None).map(|p| p.bars).unwrap_or_default();
    let room = SAMPLE.saturating_sub(s.sample.len());
    s.sample.splice(0..0, lines.iter().take(room).rev().map(|l| l.to_string()));
    s.invalid += parsed.invalid;
    s.tf = s.tf.or(Some(parsed.base_tf));
    let mut near = last.or(s.waiting.values().next_back().copied()).map(|b| b.c);
    if near.is_none()
        && let (Some((low, high)), Some(b)) = (import::plausible_range(instrument), parsed.bars.first())
        && !(low..=high).contains(&instrument.to_price(b.c))
    {
        return Err(ApiError::invalid(format!("The prices in the file, around {}, do not look like {}.", instrument.to_price(b.c), instrument.symbol))
            .hint("Choose the instrument the file belongs to."));
    }
    for b in parsed.bars {
        if old.binary_search_by_key(&b.t, |o| o.t).ok().and_then(|i| old.get(i)) == Some(&b) {
            continue;
        }
        // Rows read again were judged when they were new.
        if last.is_none_or(|l| b.t > l.t) {
            if near.is_some_and(|n| (b.c - n).abs() as f64 > n as f64 * JUMP) {
                s.wrong += 1;
                continue;
            }
            near = Some(b.c);
        }
        s.waiting.insert(b.t, b);
    }
    Ok(())
}

/// Position of the column that names the instrument, and what separates the columns.
fn symbol_column(header: &str) -> Option<(char, usize)> {
    let delim = ['\t', ';', ','].into_iter().find(|d| header.contains(*d))?;
    let column = header.split(delim).position(|c| {
        let c: String = c.chars().filter(|x| x.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        matches!(c.as_str(), "symbol" | "ticker" | "instrument")
    })?;
    Some((delim, column))
}

fn is_named(i: &Instrument, name: &str) -> bool {
    [&i.id, &i.symbol].into_iter().chain(&i.aliases).any(|n| n.eq_ignore_ascii_case(name))
}

impl State {
    /// Takes out the bars that are over.
    fn complete(&mut self, now: Ms) -> Vec<Bar> {
        let Some(tf) = self.tf else { return Vec::new() };
        let newest = self.waiting.keys().next_back().copied();
        let over = |t: Ms| t + tf.ms() + if Some(t) == newest { GRACE } else { 0 } <= now;
        let out: Vec<Bar> = self.waiting.values().filter(|b| over(b.t)).copied().collect();
        self.waiting.retain(|t, _| !over(*t));
        // A clock in the wrong zone could fill this for ever.
        while self.waiting.len() > 5_000 {
            self.waiting.pop_last();
        }
        out
    }
}

pub(crate) fn status(app: &mut App, ctx: &Ctx) -> ApiResult<FeedStatusView> {
    load(app)?;
    let available = ctx.host == Host::Server;
    let feed = &app.desks.feed;
    let (state, trouble) = (feed.state.clone(), feed.trouble.clone());
    let data = feed.data.clone();
    let mut v = FeedStatusView {
        available,
        enabled: false,
        path: None,
        instrument_id: None,
        dataset_id: None,
        session_id: None,
        zone: Zone::Utc,
        last_bar: None,
        age_ms: None,
        bars_read: 0,
        status: FeedStatus::Unknown,
        message: if available { "No live file is being read." } else { "Live files need the Traddy server on your own computer." }.into(),
    };
    let Some(s) = state else { return Ok(v) };
    v.path = Some(s.path.clone());
    v.instrument_id = Some(s.instrument_id.clone());
    v.zone = s.zone.unwrap_or(Zone::Utc);
    v.bars_read = s.bars_read;
    if !s.enabled {
        v.message = "The live file is turned off.".into();
        return Ok(v);
    }
    v.enabled = true;
    v.dataset_id = s.dataset_id.clone();
    if let Some(id) = &s.dataset_id {
        let mut all = app.session_metas()?;
        all.retain(|m| m.kind == SessionKind::Live && m.status != SessionStatus::Finished && m.dataset_id == *id);
        v.session_id = all.into_iter().max_by_key(|m| m.created_at).map(|m| m.id);
    }
    let last = data.as_ref().and_then(|d| d.bars.last().map(|b| (b.t, b.t + d.meta.base_tf.ms())));
    v.last_bar = last.map(|l| l.0);
    v.age_ms = last.map(|l| ctx.now - l.1);
    let limit = app.settings()?.limits.max_quote_age_ms;
    v.status = match (v.age_ms, limit) {
        (Some(a), Some(l)) if a > l => FeedStatus::Stale,
        (Some(_), Some(_)) => FeedStatus::Fresh,
        _ => FeedStatus::Unknown,
    };
    let early = s.waiting.keys().next().is_some_and(|t| *t > ctx.now + 5 * MINUTE);
    let closed = !calendar::is_open(&app.instrument(&s.instrument_id)?.hours, ctx.now);
    let mut said = match (trouble, last, v.status) {
        (Some(t), ..) => {
            v.status = if last.is_some() { FeedStatus::Stale } else { FeedStatus::Unknown };
            t
        }
        _ if early => "The newest bars are dated in the future, so they are not used. Check the time zone of the file.".into(),
        (_, None, _) => "Waiting for the first complete bars.".into(),
        (_, Some(_), FeedStatus::Stale) if closed => "The market is closed. The last bar is older than your limit allows, so no new order is accepted.".into(),
        (_, Some(_), FeedStatus::Stale) => "The live file has stopped growing. The last bar is older than your limit allows, so no new order is accepted.".into(),
        (_, Some(_), FeedStatus::Fresh) => "The live file is up to date.".into(),
        _ => "Bars are arriving. Set a limit for the age of the last price before trading.".to_string(),
    };
    for (n, one, many) in [
        (s.wrong, "row was from another instrument and was left out", "rows were from another instrument and were left out"),
        (s.invalid, "row could not be read", "rows could not be read"),
        (s.late.len() as u32, "bar was changed after it had been used, and the first version stays", "bars were changed after they had been used, and the first versions stay"),
    ] {
        if n > 0 {
            said += &format!(" {n} {}.", if n == 1 { one } else { many });
        }
    }
    if s.older {
        said += " It also holds bars from before the first one used here. They are left out.";
    }
    match s.restarts {
        0 => {}
        1 => said += " The file was started again once.",
        n => said += &format!(" The file was started again {n} times."),
    }
    v.message = said;
    Ok(v)
}

pub(crate) fn configure(app: &mut App, ctx: &Ctx, p: FeedConfigureParams) -> ApiResult<FeedStatusView> {
    load(app)?;
    let old = app.desks.feed.state.clone();
    if !p.enabled {
        if let Some(mut s) = old.filter(|s| s.enabled) {
            flush(app, ctx, &mut s)?;
            s.enabled = false;
            s.previous = s.dataset_id.take();
            put(app, s)?;
            app.desks.feed.data = None;
            app.audit(ctx, "data", "feed", "Turned the live file off.", None)?;
        }
        return status(app, ctx);
    }
    let path = p.path.trim().to_string();
    if path.is_empty() || path.chars().count() > 1_000 || path.chars().any(char::is_control) {
        return Err(ApiError::invalid("The live file needs a path.").hint("Copy the full path of the file your platform writes to."));
    }
    let instrument = app.instrument(&p.instrument_id)?;
    let same = |s: &&State| s.path == path && s.instrument_id == p.instrument_id && s.zone == Some(p.zone);
    let next = match old.as_ref().filter(same) {
        Some(s) => {
            let known = s.dataset_id.clone().or(s.previous.clone());
            let there = match &known {
                Some(id) => app.store.get("datasets", id)?.is_some(),
                None => true,
            };
            // Without its dataset the file is read again from the start.
            if there { State { enabled: true, dataset_id: known, previous: None, ..s.clone() } } else { State::default() }
        }
        None => State::default(),
    };
    if let Some(mut s) = old.filter(|s| s.enabled && !same(&s)) {
        flush(app, ctx, &mut s)?;
    }
    let next = State { enabled: true, path, instrument_id: p.instrument_id, zone: Some(p.zone), ..next };
    put(app, next)?;
    // Loads the dataset to carry on with, or none for a new file.
    app.desks.feed.loaded = false;
    load(app)?;
    app.desks.feed.touched = true;
    let s = app.desks.feed.state.clone().unwrap_or_default();
    // The first look happens now, so a wrong path is refused here and not discovered later.
    read(app, ctx, s)?;
    app.audit(ctx, "data", "feed", format!("Turned a live file on for {}.", instrument.id), None)?;
    status(app, ctx)
}
