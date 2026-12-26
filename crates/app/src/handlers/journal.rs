use super::news::clip;
use crate::params::*;
use crate::{App, Ctx};
use std::collections::HashSet;
use traddy_domain::*;
use traddy_journal::DrillState;
use traddy_market::Dataset;

const MAX_ATTACHMENT: usize = 5 * 1024 * 1024;
const MAX_ATTACHMENTS: usize = 10;
/// How long before the entry a replay of a trade starts.
const REPLAY_LEAD: Ms = 2 * HOUR;

/// Trades of a blind session that is still running. The journal and memory would name its market, so they wait
/// until the session is finished.
pub(crate) fn veiled(app: &App) -> ApiResult<HashSet<String>> {
    let blind: HashSet<String> = app.session_metas()?.into_iter().filter(|s| s.config.blind && s.status != SessionStatus::Finished).map(|s| s.id).collect();
    if blind.is_empty() {
        return Ok(blind);
    }
    let all: Vec<Trade> = app.all("trades")?;
    Ok(all.into_iter().filter(|t| t.session_id.as_ref().is_some_and(|s| blind.contains(s))).map(|t| t.id).collect())
}

fn trades(app: &App) -> ApiResult<Vec<Trade>> {
    let (mut all, veiled): (Vec<Trade>, _) = (app.all("trades")?, veiled(app)?);
    all.retain(|t| !veiled.contains(&t.id));
    Ok(all)
}

/// `journal.list`: Trades that match a filter.
pub fn list(app: &mut App, _ctx: &Ctx, p: TradeFilter) -> ApiResult<TradeList> {
    Ok(traddy_journal::list(&trades(app)?, &p))
}

/// The balance the equity curve starts from: the account's, the session's, or the usual one.
fn starting_balance(app: &mut App, p: &TradeFilter) -> ApiResult<i64> {
    if let Some(id) = p.session_id.as_deref().filter(|s| !s.is_empty())
        && let Some(s) = app.load::<SessionMeta>("sessions", id)?
    {
        return Ok(s.config.starting_balance_micros);
    }
    if let Some(id) = p.account_id.as_deref().filter(|s| !s.is_empty())
        && let Some(a) = app.load::<FundedAccount>("accounts", id)?
    {
        return Ok(a.starting_balance_micros);
    }
    Ok(app.settings()?.default_config.starting_balance_micros)
}

/// `journal.report`: Statistics for the same filter.
pub fn report(app: &mut App, _ctx: &Ctx, p: TradeFilter) -> ApiResult<JournalReport> {
    let balance = starting_balance(app, &p)?;
    let (books, notes): (Vec<Playbook>, Vec<DayNote>) = (app.all("playbooks")?, app.all("day_notes")?);
    Ok(traddy_journal::report(&trades(app)?, &p, &books, &notes, balance))
}

fn trade(app: &App, id: &str) -> ApiResult<Trade> {
    let t: Trade = app.need("trades", "trade", id)?;
    if veiled(app)?.contains(id) {
        return Err(ApiError::refused("This trade belongs to a blind session that is still running, so its market stays hidden.").hint("Finish the session first."));
    }
    Ok(t)
}

/// `journal.get`: One trade.
pub fn get(app: &mut App, _ctx: &Ctx, p: IdParams) -> ApiResult<Trade> {
    trade(app, &p.id)
}

/// Trimmed, without repeats or empty entries.
fn labels(list: Vec<String>, what: &str) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for t in list {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() > 60 {
            return Err(ApiError::invalid(format!("The {what} \"{}\" is too long.", clip(&t, 40))).hint("Use at most 60 characters."));
        }
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    if out.len() > 30 {
        return Err(ApiError::invalid(format!("A trade can carry at most 30 {what}s.")));
    }
    Ok(out)
}

/// An empty text clears the field.
fn or_clear(text: String) -> Option<String> {
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

fn check_plan(p: &TradePlan) -> ApiResult<()> {
    if [p.entry, p.stop, p.target, p.qty].iter().flatten().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(ApiError::invalid("The plan has a price or size that is not usable.").hint("Leave a field empty when it was not planned."));
    }
    if p.reason.len() > 5_000 {
        return Err(ApiError::invalid("The reason in the plan is too long.").hint("Keep it under 5,000 characters."));
    }
    Ok(())
}

/// `journal.update`: Tags, notes, rating, plan and review.
pub fn update(app: &mut App, ctx: &Ctx, p: TradeUpdateParams) -> ApiResult<Trade> {
    let mut t = trade(app, &p.id)?;
    let before = t.clone();
    let x = p.patch;
    let nothing = TradePatch { tags: None, mistakes: None, note: None, rating: None, setup: None, playbook_id: None, account_id: None, plan: None, reviewed: None };
    if x == nothing {
        return Err(ApiError::refused("There is nothing here that can be changed.")
            .hint("Tags, mistakes, notes, rating, setup, playbook, account, plan and review can. Prices, sizes, times and results are records and never change."));
    }
    let mut changed = Vec::new();
    if let Some(v) = x.tags {
        t.tags = labels(v, "tag")?;
        changed.push("tags");
    }
    if let Some(v) = x.mistakes {
        t.mistakes = labels(v, "mistake")?;
        changed.push("mistakes");
    }
    if let Some(v) = x.note {
        if v.len() > 50_000 {
            return Err(ApiError::invalid("The note is too long.").hint("Keep it under 50,000 characters."));
        }
        t.note = v;
        changed.push("note");
    }
    if let Some(v) = x.rating {
        if v > 5 {
            return Err(ApiError::invalid("A rating goes from 1 to 5.").hint("Send 0 to remove the rating."));
        }
        t.rating = (v > 0).then_some(v);
        changed.push("rating");
    }
    if let Some(v) = x.setup {
        t.setup = or_clear(clip(&v, 80));
        changed.push("setup");
    }
    if let Some(v) = x.playbook_id {
        t.playbook_id = or_clear(v);
        if let Some(id) = &t.playbook_id {
            app.need::<Playbook>("playbooks", "playbook", id)?;
        }
        changed.push("playbook");
    }
    if let Some(v) = x.account_id {
        t.account_id = or_clear(v);
        if let Some(id) = &t.account_id {
            app.need::<FundedAccount>("accounts", "account", id)?;
        }
        changed.push("account");
    }
    if let Some(v) = x.plan {
        check_plan(&v)?;
        t.plan = Some(v);
        changed.push("plan");
    }
    if let Some(v) = x.reviewed {
        t.reviewed_at = v.then(|| t.reviewed_at.unwrap_or(ctx.now));
        changed.push("review");
    }
    if t == before {
        return Ok(t);
    }
    app.save("trades", &t.id, &t)?;
    app.audit(ctx, "data", &t.id, format!("Changed the {} of a trade in the journal.", changed.join(", ")), None)?;
    Ok(t)
}

/// `journal.delete`: Deletes trades.
pub fn delete(app: &mut App, ctx: &Ctx, p: IdsParams) -> ApiResult<Empty> {
    if p.ids.is_empty() {
        return Err(ApiError::invalid("No trade was chosen."));
    }
    let ids: HashSet<String> = p.ids.into_iter().collect();
    for id in &ids {
        // The desk takes back trades of its own sessions through here, blind ones too.
        let t: Trade = app.need("trades", "trade", id)?;
        for a in &t.screenshots {
            app.store.delete_blob(&blob(&a.id))?;
        }
        app.remove("trades", id)?;
    }
    // What was learned from a trade that is not on record any more cannot be checked, so it goes too.
    let lessons: Vec<String> = app.memory()?.items().iter().filter(|m| m.source_ref.as_ref().is_some_and(|r| ids.contains(r))).map(|m| m.id.clone()).collect();
    for id in &lessons {
        app.remove("memory", id)?;
        app.memory()?.remove(id);
    }
    let mut subject: Vec<&str> = ids.iter().map(String::as_str).collect();
    subject.sort_unstable();
    let data = serde_json::to_string(&subject).ok();
    app.audit(ctx, "data", "journal", format!("Deleted {} from the journal, and {} remembered from them.", count(ids.len(), "trade"), count(lessons.len(), "case")), data)?;
    Ok(Empty {})
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// `journal.import`: Imports a broker statement.
pub fn import(app: &mut App, ctx: &Ctx, mut p: StatementImportParams) -> ApiResult<ImportSummary> {
    p.account_id = p.account_id.and_then(or_clear);
    if let Some(id) = &p.account_id {
        app.need::<FundedAccount>("accounts", "account", id)?;
    }
    let (found, summary) = traddy_journal::import_statement(&p, &app.instruments()?, &trades(app)?, ctx.now)?;
    for t in &found {
        app.save("trades", &t.id, t)?;
    }
    // The file name stays out of the log: brokers like to put the account number in it.
    app.audit(
        ctx,
        "data",
        "journal",
        format!("Imported a broker statement: {}, {} already known, {} rows not read.", count(found.len(), "new trade"), summary.duplicates, summary.errors.len()),
        None,
    )?;
    Ok(summary)
}

// ---- screenshots -----------------------------------------------------------------------------------------------

fn blob(id: &str) -> String {
    format!("attachment/{id}")
}

/// What the file really is, from its first bytes. The claimed type is not believed: a page or a script with an
/// image's name must never come back out as something a browser would run.
fn image_type(b: &[u8]) -> Option<(&'static str, &'static str)> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(("image/png", "png"))
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("image/jpeg", "jpg"))
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// The last part of the path, without characters that mean something to a file system or a page.
fn file_name(name: &str, ext: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = last.rsplit_once('.').map_or(last, |x| x.0);
    let clean: String = stem.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '(' | ')' | '.') { c } else { ' ' }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.trim_matches(['.', ' ']).chars().take(60).collect();
    format!("{}.{ext}", if clean.is_empty() { "screenshot" } else { clean.trim_end() })
}

/// `journal.attach`: Adds a screenshot, up to 5 MB.
pub fn attach(app: &mut App, ctx: &Ctx, p: AttachParams) -> ApiResult<Trade> {
    let mut t = trade(app, &p.trade_id)?;
    if t.screenshots.len() >= MAX_ATTACHMENTS {
        return Err(ApiError::refused(format!("This trade already has {MAX_ATTACHMENTS} screenshots.")).hint("Remove one first."));
    }
    let large = || ApiError::invalid("The screenshot is larger than 5 MB.").hint("Save it as JPEG or crop it.");
    // Checked before decoding, so a huge file costs nothing. Line breaks may add a little.
    if p.base64.len() > MAX_ATTACHMENT / 3 * 4 + MAX_ATTACHMENT / 8 {
        return Err(large());
    }
    let bytes = crate::base64::decode(&p.base64).ok_or_else(|| ApiError::invalid("The screenshot arrived damaged.").hint("Choose the file again."))?;
    if bytes.len() > MAX_ATTACHMENT {
        return Err(large());
    }
    let Some((mime, ext)) = image_type(&bytes) else {
        return Err(ApiError::invalid("This file is not a PNG, JPEG, WebP or GIF picture.").hint("Take a screenshot and attach that."));
    };
    let id = app.new_id("shot")?;
    app.store.put_blob(&blob(&id), &bytes)?;
    t.screenshots.push(Attachment { id, name: file_name(&p.name, ext), mime: mime.into(), bytes: bytes.len() as u32 });
    app.save("trades", &t.id, &t)?;
    app.audit(ctx, "data", &t.id, "Attached a screenshot to a trade.", None)?;
    Ok(t)
}

fn picture(t: &Trade, id: &str) -> ApiResult<Attachment> {
    t.screenshots.iter().find(|a| a.id == id).cloned().ok_or_else(|| ApiError::not_found("screenshot on this trade", id))
}

/// `journal.attachment`: Reads a screenshot.
pub fn attachment(app: &mut App, _ctx: &Ctx, p: AttachmentParams) -> ApiResult<AttachmentData> {
    let a = picture(&trade(app, &p.trade_id)?, &p.attachment_id)?;
    let bytes = app.store.get_blob(&blob(&a.id))?.ok_or_else(|| {
        ApiError::unavailable("The picture is on record, but its file is missing.").hint("Remove it and attach it again. Backups may leave pictures out.")
    })?;
    Ok(AttachmentData { id: a.id, name: a.name, mime: a.mime, base64: crate::base64::encode(&bytes) })
}

/// `journal.detach`: Removes a screenshot.
pub fn detach(app: &mut App, ctx: &Ctx, p: AttachmentParams) -> ApiResult<Trade> {
    let mut t = trade(app, &p.trade_id)?;
    let a = picture(&t, &p.attachment_id)?;
    app.store.delete_blob(&blob(&a.id))?;
    t.screenshots.retain(|x| x.id != a.id);
    app.save("trades", &t.id, &t)?;
    app.audit(ctx, "data", &t.id, "Removed a screenshot from a trade.", None)?;
    Ok(t)
}

// ---- playbooks and notes ---------------------------------------------------------------------------------------

/// `journal.playbooks`: Playbooks.
///
/// How often each was used and what it earned is counted from the trades in `journal.report`, never stored here.
pub fn playbooks(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<Playbook>> {
    let mut all: Vec<Playbook> = app.all("playbooks")?;
    all.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    Ok(all)
}

/// `journal.save_playbook`: Creates or changes a playbook.
pub fn save_playbook(app: &mut App, ctx: &Ctx, mut p: Playbook) -> ApiResult<Playbook> {
    p.name = p.name.trim().to_string();
    if p.name.is_empty() || p.name.chars().count() > 80 {
        return Err(ApiError::invalid("The playbook needs a name of at most 80 characters."));
    }
    p.setup = clip(p.setup.trim(), 80);
    p.rules = p.rules.iter().map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
    if p.rules.len() > 50 || p.rules.iter().any(|r| r.chars().count() > 500) || p.notes.len() > 20_000 {
        return Err(ApiError::invalid("The playbook is too long.").hint("Use at most 50 rules of 500 characters. A checklist only helps when it can be read before a trade."));
    }
    let all: Vec<Playbook> = app.all("playbooks")?;
    if all.iter().any(|b| b.id != p.id && b.name.to_lowercase() == p.name.to_lowercase()) {
        return Err(ApiError::invalid(format!("Another playbook is already called \"{}\".", p.name)).hint("Choose a different name."));
    }
    let new = p.id.is_empty();
    if new {
        p.id = app.new_id("playbook")?;
    } else if !all.iter().any(|b| b.id == p.id) {
        return Err(ApiError::not_found("playbook", &p.id));
    }
    p.updated_at = ctx.now;
    app.save("playbooks", &p.id, &p)?;
    app.audit(ctx, "data", &p.id, format!("{} the playbook \"{}\".", if new { "Created" } else { "Changed" }, p.name), None)?;
    Ok(p)
}

/// `journal.delete_playbook`: Deletes a playbook.
pub fn delete_playbook(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    let book: Playbook = app.need("playbooks", "playbook", &p.id)?;
    // Trades keep the reference, so their results stay together as "Deleted playbook" in the report.
    app.remove("playbooks", &p.id)?;
    app.audit(ctx, "data", &p.id, format!("Deleted the playbook \"{}\". Its trades stay.", book.name), None)?;
    Ok(Empty {})
}

fn is_date(text: &str) -> bool {
    let p: Vec<&str> = text.split('-').collect();
    let [y, m, d] = p.as_slice() else { return false };
    if (y.len(), m.len(), d.len()) != (4, 2, 2) || !text.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i32>(), m.parse::<u32>(), d.parse::<u32>()) else { return false };
    (1970..=2200).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) && iso_date(civil_from_days(days_from_civil(Date { y, m, d }))) == text
}

/// `journal.day_note`: Writes the note for a day.
pub fn day_note(app: &mut App, ctx: &Ctx, p: DayNoteParams) -> ApiResult<DayNote> {
    if !is_date(&p.date) {
        return Err(ApiError::invalid(format!("\"{}\" is not a date.", clip(&p.date, 40))).hint("Write it like 2026-03-09."));
    }
    if p.text.len() > 50_000 {
        return Err(ApiError::invalid("The note is too long.").hint("Keep it under 50,000 characters."));
    }
    let note = DayNote { date: p.date, text: p.text.trim().to_string(), updated_at: ctx.now };
    if note.text.is_empty() {
        app.remove("day_notes", &note.date)?;
        app.audit(ctx, "data", &note.date, "Removed the note for a day.", None)?;
    } else {
        app.save("day_notes", &note.date, &note)?;
        app.audit(ctx, "data", &note.date, "Wrote the note for a day.", None)?;
    }
    Ok(note)
}

/// The stored prices to replay a trade on: its own dataset, or another one for the instrument that covers it. A
/// trade from a real statement is never replayed on invented prices.
fn covering(app: &App, t: &Trade) -> ApiResult<DatasetMeta> {
    let covers = |d: &DatasetMeta| d.instrument_id == t.instrument_id && d.from < t.entry_at && d.to >= t.entry_at;
    if let Some(d) = t.dataset_id.as_deref().map(|id| app.load::<DatasetMeta>("datasets", id)).transpose()?.flatten().filter(covers) {
        return Ok(d);
    }
    let synthetic = t.provenance == Provenance::Synthetic;
    let mut all: Vec<DatasetMeta> = app.all("datasets")?;
    // Another synthetic market is a different invention, so only real data can stand in for a lost dataset.
    all.retain(|d| covers(d) && !synthetic && d.provenance != Provenance::Synthetic && d.verdict != QualityVerdict::Rejected);
    all.sort_by_key(|d| (d.base_tf.minutes(), d.from));
    all.into_iter().next().ok_or_else(|| {
        ApiError::unavailable(format!("No stored prices for {} cover {}.", t.instrument_id, iso_minute(t.entry_at)))
            .hint("Import bars for that day, then open the replay again.")
    })
}

/// `journal.replay`: Opens a replay just before a trade's entry.
pub fn replay(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<SessionView> {
    let t = trade(app, &p.id)?;
    let data = covering(app, &t)?;
    let start = (t.entry_at - REPLAY_LEAD).max(data.from + data.base_tf.ms());
    let name = format!("Replay of {} on {}", t.instrument_id, iso_date(trading_date(t.entry_at)));
    let create = SessionCreate { name: Some(name), kind: SessionKind::Replay, dataset_id: data.id, start_at: Some(start), end_at: None, config: None };
    super::desk::create(app, ctx, create)
}

// ---- coach and drills ------------------------------------------------------------------------------------------

/// `coach.report`: Repeated habits and what they cost.
pub fn coach(app: &mut App, ctx: &Ctx, p: TradeFilter) -> ApiResult<CoachReport> {
    let set: Vec<Trade> = trades(app)?.into_iter().filter(|t| traddy_journal::matches(t, &p)).collect();
    Ok(traddy_journal::coach(&set, ctx.now))
}

/// `coach.drills`: Practice sets.
///
/// Only `view` leaves the core: the stored state holds the answers.
pub fn drills(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<Drill>> {
    let mut all: Vec<Drill> = app.all::<DrillState>("drills")?.into_iter().map(|d| d.view).collect();
    all.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
    Ok(all)
}

/// The data to practise on when none was chosen: real before synthetic, then the longest.
fn practice_data(app: &App) -> ApiResult<String> {
    let mut all: Vec<DatasetMeta> = app.all("datasets")?;
    all.retain(|d| d.base_tf <= Tf::M5 && d.verdict != QualityVerdict::Rejected);
    all.sort_by_key(|d| (d.provenance == Provenance::Synthetic, std::cmp::Reverse(d.to - d.from), d.id.clone()));
    all.into_iter().next().map(|d| d.id).ok_or_else(|| {
        ApiError::unavailable("There is no price data to practise on.").hint("Import bars of 5 minutes or shorter, or load the sample markets.")
    })
}

/// `coach.start`: Builds a blind practice set.
pub fn start_drill(app: &mut App, ctx: &Ctx, mut p: DrillStartParams) -> ApiResult<Drill> {
    let id = match p.dataset_id.take().filter(|d| !d.is_empty()) {
        Some(id) => id,
        None => practice_data(app)?,
    };
    let data = app.dataset(&id)?;
    let instrument = app.instrument(&data.meta.instrument_id)?;
    let (signals, news) = (app.signal_config()?, app.news_index(&instrument)?);
    let drill_id = app.new_id("drill")?;
    let d = traddy_journal::start_drill_with_news(&p, &data, &instrument, &signals, &news, &drill_id, ctx.now)?;
    app.save("drills", &drill_id, &d)?;
    // The log is open to read, so it must not say which market is being practised.
    app.audit(ctx, "system", &drill_id, format!("Started a blind practice set with {} decisions.", d.view.items.len()), None)?;
    Ok(d.view)
}

fn drill(app: &App, id: &str) -> ApiResult<DrillState> {
    app.need("drills", "practice set", id)
}

/// `coach.bars`: The chart for one question, up to its moment.
pub fn drill_bars(app: &mut App, _ctx: &Ctx, p: DrillBarsParams) -> ApiResult<DrillBars> {
    let d = drill(app, &p.drill_id)?;
    // The usual errors name the dataset or the instrument, and before the answer both are secret.
    let gone = |_| ApiError::unavailable("The data behind this practice set is gone.").hint("Start a new one.");
    let data: std::sync::Arc<Dataset> = app.dataset(&d.dataset_id).map_err(gone)?;
    let instrument = app.instrument(&data.meta.instrument_id).map_err(gone)?;
    let (signals, news) = (app.signal_config()?, app.news_index(&instrument)?);
    traddy_journal::drill_bars_with_news(&d, &p.item_id, p.tf, &data, &instrument, &signals, &news)
}

/// `coach.answer`: Records an answer and reveals the outcome.
pub fn answer_drill(app: &mut App, ctx: &Ctx, p: DrillAnswerParams) -> ApiResult<Drill> {
    let mut d = drill(app, &p.drill_id)?;
    let was_open = d.view.finished_at.is_none();
    traddy_journal::answer_drill(&mut d, &p.item_id, p.answer, p.elapsed_ms, ctx.now)?;
    app.save("drills", &p.drill_id, &d)?;
    if was_open && d.view.finished_at.is_some() {
        app.audit(ctx, "system", &p.drill_id, format!("Finished a blind practice set with {} of {} points.", d.view.points, d.view.max_points), None)?;
    }
    Ok(d.view)
}

/// `coach.scores`: Progress over time.
pub fn drill_scores(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<DrillScore>> {
    Ok(traddy_journal::drill_scores(&app.all::<DrillState>("drills")?))
}
