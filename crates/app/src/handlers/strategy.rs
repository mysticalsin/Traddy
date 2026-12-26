use crate::params::*;
use crate::{App, Ctx, market};
use traddy_domain::*;
use traddy_signals::SignalEngine;
use traddy_strategy::StrategyRunner;

fn key(s: &StrategySpec) -> String {
    format!("{}@{}", s.id, s.version)
}

fn bad<T>(message: impl Into<String>, hint: &str) -> ApiResult<T> {
    Err(ApiError::invalid(message).hint(hint))
}

/// `strategy.list`: Saved strategies, latest version of each.
pub fn list(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<StrategySpec>> {
    let mut all: Vec<StrategySpec> = app.all("strategies")?;
    all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.name.cmp(&b.name)));
    Ok(all)
}

/// `strategy.templates`: Working examples to start from.
pub fn templates(_app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<Vec<StrategySpec>> {
    Ok(traddy_strategy::templates(ctx.now).into_iter().map(|s| traddy_strategy::seal(s, ctx.now)).collect())
}

fn check_texts(s: &StrategySpec) -> ApiResult<()> {
    if s.name.trim().is_empty() || s.name.chars().count() > 120 || s.name.chars().any(char::is_control) {
        return bad("A strategy needs a name of at most 120 characters.", "Name it after what it waits for.");
    }
    if s.description.len() > 10_000 || s.notes.len() > 50_000 {
        return bad("The description or the notes are too long.", "Keep the description under 10,000 characters and the notes under 50,000.");
    }
    Ok(())
}

fn first_error(issues: &[SpecIssue]) -> Option<String> {
    let errors: Vec<&SpecIssue> = issues.iter().filter(|i| i.level == IssueLevel::Error).collect();
    let first = errors.first()?;
    let more = if errors.len() > 1 { format!(" There {} more.", if errors.len() == 2 { "is 1".into() } else { format!("are {}", errors.len() - 1) }) } else { String::new() };
    Some(format!("{} ({}).{more}", first.message.trim_end_matches('.'), first.at))
}

/// True when changing this version would change what somebody already relies on.
fn is_fixed(app: &App, s: &StrategySpec) -> ApiResult<bool> {
    Ok(s.status != StrategyStatus::Draft
        || super::research::entries(app)?.iter().any(|e| e.strategy_id == s.id && (e.strategy_version == s.version || e.summary.strategy_hash == s.hash)))
}

/// Stores a strategy under the version rules: the same behaviour keeps its version, changed behaviour rewrites a
/// draft nobody relies on, and otherwise becomes a new version that names the one it came from.
pub(crate) fn store(app: &mut App, ctx: &Ctx, incoming: StrategySpec) -> ApiResult<StrategySpec> {
    check_texts(&incoming)?;
    let mut s = traddy_strategy::seal(incoming, ctx.now);
    s.name = s.name.trim().into();
    let valid = |id: &str| (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !valid(&s.id) {
        s.id = app.new_id("strategy")?;
    }
    let what = match app.load::<StrategySpec>("strategies", &s.id)? {
        None => {
            (s.version, s.status, s.created_at) = (1, StrategyStatus::Draft, ctx.now);
            s.parent = s.parent.filter(|p| app.store.get("strategy_versions", p).is_ok_and(|x| x.is_some()));
            "was saved for the first time"
        }
        Some(old) if old.hash == s.hash => {
            (s.version, s.status, s.created_at, s.parent) = (old.version, old.status, old.created_at, old.parent.clone());
            if (StrategySpec { updated_at: old.updated_at, ..s.clone() }) == old {
                return Ok(old);
            }
            "was saved with the same behaviour; only names and notes changed"
        }
        Some(old) if is_fixed(app, &old)? => {
            let from = format!("{}@{}", s.id, s.version);
            let known = app.store.get("strategy_versions", &from)?.is_some();
            s.parent = Some(if known { from } else { key(&old) });
            (s.version, s.status, s.created_at) = (old.version + 1, StrategyStatus::Draft, ctx.now);
            "was saved as a new version, because the last one is frozen or has evidence behind it"
        }
        Some(old) => {
            (s.version, s.status, s.created_at, s.parent) = (old.version, StrategyStatus::Draft, old.created_at, old.parent);
            "was changed"
        }
    };
    put(app, &s)?;
    app.audit(ctx, "strategy", &key(&s), format!("Strategy {} {what}.", key(&s)), Some(s.hash.clone()))?;
    Ok(s)
}

/// Writes one version, and the latest one too when this is it.
fn put(app: &mut App, s: &StrategySpec) -> ApiResult<()> {
    app.save("strategy_versions", &key(s), s)?;
    let latest: Option<StrategySpec> = app.load("strategies", &s.id)?;
    if latest.is_none_or(|l| l.version <= s.version) {
        app.save("strategies", &s.id, s)?;
    }
    Ok(())
}

/// Finds or makes the stored version with this behaviour and freezes it, so evidence always points at something
/// that can no longer change.
pub(crate) fn freeze(app: &mut App, ctx: &Ctx, incoming: StrategySpec) -> ApiResult<StrategySpec> {
    let sealed = traddy_strategy::seal(incoming, ctx.now);
    let mut s = match stored_versions(app, &sealed.id)?.into_iter().find(|v| v.hash == sealed.hash) {
        Some(v) => v,
        None => store(app, ctx, sealed)?,
    };
    if s.status == StrategyStatus::Draft {
        s.status = StrategyStatus::Frozen;
        s.updated_at = ctx.now;
        put(app, &s)?;
        app.audit(ctx, "strategy", &key(&s), format!("Strategy {} was frozen for an experiment.", key(&s)), None)?;
    }
    Ok(s)
}

/// The status a promotion gives. Another version of the same strategy steps down.
pub(crate) fn crown(app: &mut App, id: &str, hash: &str, now: Ms) -> ApiResult<StrategySpec> {
    let all = stored_versions(app, id)?;
    let mut new = all
        .iter()
        .find(|v| v.hash == hash)
        .cloned()
        .ok_or_else(|| ApiError::refused("The strategy version this experiment tested is no longer stored.").hint("Restore a backup that still has it, or run a new experiment."))?;
    for mut old in all.into_iter().filter(|v| v.hash != hash && v.status == StrategyStatus::Champion) {
        old.status = StrategyStatus::Challenger;
        old.updated_at = now;
        put(app, &old)?;
    }
    new.status = StrategyStatus::Champion;
    new.updated_at = now;
    put(app, &new)?;
    Ok(new)
}

/// `strategy.save`: Saves a new version. Frozen versions are never changed.
pub fn save(app: &mut App, ctx: &Ctx, p: SpecParams) -> ApiResult<SavedStrategy> {
    let issues = traddy_strategy::validate(&p.spec);
    if let Some(e) = first_error(&issues) {
        return bad(format!("The strategy was not saved, because it could not run. {e}"), "Fix what the editor marks as an error, then save again.");
    }
    let spec = store(app, ctx, p.spec)?;
    Ok(SavedStrategy { spec, issues })
}

/// `strategy.delete`: Deletes a strategy no experiment has used.
pub fn delete(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    let spec: StrategySpec = app.need("strategies", "strategy", &p.id)?;
    let used: Vec<String> = super::research::entries(app)?.into_iter().filter(|e| e.strategy_id == p.id).map(|e| format!("\"{}\"", e.summary.name)).collect();
    if !used.is_empty() {
        return Err(ApiError::refused(format!("\"{}\" cannot be deleted because experiments used it: {}.", spec.name, used.join(", ")))
            .hint("Retire it instead. Evidence must keep the strategy it is about."));
    }
    let sessions = app.session_metas()?;
    let busy = sessions.iter().find(|s| s.config.strategy_id.as_deref().is_some_and(|id| id == p.id || id.strip_prefix(&p.id).is_some_and(|r| r.starts_with('@'))));
    if let Some(s) = busy {
        return Err(ApiError::refused(format!("\"{}\" cannot be deleted because the session \"{}\" runs it.", spec.name, s.name)).hint("Delete that session first, or retire the strategy."));
    }
    for v in stored_versions(app, &p.id)? {
        app.remove("strategy_versions", &key(&v))?;
    }
    app.remove("strategies", &p.id)?;
    let mut settings = app.settings()?;
    if settings.default_config.strategy_id.as_deref() == Some(p.id.as_str()) {
        settings.default_config.strategy_id = None;
        app.save("settings", "main", &settings)?;
        app.cache.settings = Some(settings);
    }
    app.audit(ctx, "strategy", &p.id, format!("Strategy {} was deleted with all its versions.", p.id), Some(spec.hash))?;
    Ok(Empty {})
}

fn stored_versions(app: &App, id: &str) -> ApiResult<Vec<StrategySpec>> {
    let mut all: Vec<StrategySpec> = app.all("strategy_versions")?;
    all.retain(|s| s.id == id);
    all.sort_by_key(|s| std::cmp::Reverse(s.version));
    Ok(all)
}

/// `strategy.versions`: Every saved version, newest first.
pub fn versions(app: &mut App, _ctx: &Ctx, p: IdParams) -> ApiResult<Vec<StrategySpec>> {
    let all = stored_versions(app, &p.id)?;
    if all.is_empty() { Err(ApiError::not_found("strategy", &p.id)) } else { Ok(all) }
}

/// `strategy.set_status`: Freezes, retires or labels a strategy.
pub fn set_status(app: &mut App, ctx: &Ctx, p: StrategyStatusParams) -> ApiResult<StrategySpec> {
    // `id@version` addresses one version, a plain id the latest.
    let mut s: StrategySpec = match p.id.contains('@') {
        true => app.need("strategy_versions", "strategy version", &p.id)?,
        false => app.need("strategies", "strategy", &p.id)?,
    };
    if s.status == p.status {
        return Ok(s);
    }
    match p.status {
        StrategyStatus::Champion => {
            return Err(ApiError::refused("A strategy becomes champion only when an experiment about it is promoted.")
                .hint("Open its experiment in Backtest. Promotion is possible once every check passes."));
        }
        StrategyStatus::Draft => {
            return Err(ApiError::refused("A frozen version cannot become a draft again, because results may already depend on it.")
                .hint("Change the strategy and save it. That makes a new version you can edit."));
        }
        _ => {}
    }
    if let Some(e) = first_error(&traddy_strategy::validate(&s)) {
        return bad(format!("This strategy has errors, so its status stays as it is. {e}"), "Fix it in the editor first.");
    }
    let word = |x: StrategyStatus| match x {
        StrategyStatus::Draft => "draft",
        StrategyStatus::Frozen => "frozen",
        StrategyStatus::Champion => "champion",
        StrategyStatus::Challenger => "challenger",
        StrategyStatus::Retired => "retired",
    };
    let note = p.note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).map_or(String::new(), |n| format!(" Note: {}", n.chars().take(500).collect::<String>()));
    let summary = format!("Strategy {} changed from {} to {}.{note}", key(&s), word(s.status), word(p.status));
    s.status = p.status;
    s.updated_at = ctx.now;
    put(app, &s)?;
    app.audit(ctx, "strategy", &key(&s), summary, None)?;
    Ok(s)
}

/// `strategy.validate`: Problems and open questions in a strategy.
pub fn validate(_app: &mut App, _ctx: &Ctx, p: SpecParams) -> ApiResult<Vec<SpecIssue>> {
    Ok(traddy_strategy::validate(&p.spec))
}

/// `strategy.describe`: Each rule in plain words.
pub fn describe(_app: &mut App, _ctx: &Ctx, p: SpecParams) -> ApiResult<Vec<RuleLabel>> {
    fn walk(r: &Rule, out: &mut Vec<RuleLabel>) {
        out.push(RuleLabel { rule_id: r.id.clone(), label: traddy_strategy::describe(&r.when) });
        match &r.when {
            Condition::All { rules } | Condition::Any { rules } => rules.iter().for_each(|r| walk(r, out)),
            Condition::Not { rule } => walk(rule, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&p.spec.entry_when, &mut out);
    Ok(out)
}

/// `strategy.numbers`: Every number that can be swept.
pub fn numbers(_app: &mut App, _ctx: &Ctx, p: SpecParams) -> ApiResult<Vec<SweepAxis>> {
    Ok(traddy_strategy::numbers(&p.spec))
}

/// `strategy.diff`: What changed between two versions.
pub fn diff(_app: &mut App, _ctx: &Ctx, p: SpecDiffParams) -> ApiResult<Vec<SpecChange>> {
    Ok(traddy_strategy::diff(&p.before, &p.after))
}

/// `strategy.from_text`: Turns a sentence into a strategy to review.
pub fn from_text(_app: &mut App, ctx: &Ctx, p: TextParams) -> ApiResult<TextStrategy> {
    if p.text.trim().is_empty() {
        return bad("There is no text to read.", "Describe when to enter, where the stop goes and where to take profit.");
    }
    if p.text.len() > 20_000 {
        return bad("The text is longer than 20,000 characters.", "Describe one strategy at a time.");
    }
    let mut t = traddy_strategy::from_text(&p.text, ctx.now);
    t.spec = traddy_strategy::seal(t.spec, ctx.now);
    Ok(t)
}

/// `strategy.pine`: Pine v6 scripts for TradingView.
pub fn pine(app: &mut App, ctx: &Ctx, p: SpecPineParams) -> ApiResult<PineExport> {
    let instrument = app.instrument(&p.instrument_id)?;
    if let Some(e) = first_error(&traddy_strategy::validate(&p.spec)) {
        return bad(format!("The strategy has errors, so there is nothing to export yet. {e}"), "Fix it in the editor first.");
    }
    // The alert carries the hash, so it must describe the rules that were exported.
    Ok(traddy_strategy::to_pine(&traddy_strategy::seal(p.spec, ctx.now), &instrument))
}

/// Feeds the strategy every bar up to `until`, exactly as a backtest does, and hands over each signal.
fn play(app: &mut App, spec: StrategySpec, dataset_id: &str, until: Ms, mut on_signal: impl FnMut(StrategySignal)) -> ApiResult<(StrategyRunner, SignalEngine, std::sync::Arc<NewsIndex>)> {
    let d = app.dataset(dataset_id)?;
    let instrument = app.instrument(&d.meta.instrument_id)?;
    let news = market::news_index(app, &instrument)?;
    let mut runner = StrategyRunner::new(spec, &instrument, d.meta.base_tf)?;
    let mut engine = SignalEngine::new(&instrument, d.meta.base_tf, app.signal_config()?);
    for b in d.bars.iter().take(d.known_until(until)) {
        engine.on_bar(b);
        if let Some(s) = runner.on_bar(b, &engine, &news) {
            on_signal(s);
        }
    }
    Ok((runner, engine, news))
}

/// `strategy.trace`: Why each rule did or did not hold, long and short.
pub fn trace(app: &mut App, _ctx: &Ctx, p: SpecTraceParams) -> ApiResult<Vec<TraceReport>> {
    let until = p.at.unwrap_or(Ms::MAX);
    let d = app.dataset(&p.dataset_id)?;
    if d.known_until(until) == 0 {
        return bad("There is no closed bar at or before that moment.", "Choose a later time.");
    }
    let (runner, engine, news) = play(app, p.spec, &p.dataset_id, until, |_| {})?;
    Ok([Direction::Long, Direction::Short].into_iter().map(|side| runner.trace(side, &engine, &news)).collect())
}

const MAX_SIGNALS: usize = 5_000;

/// `strategy.signals`: Every signal on a dataset, oldest first. When there are more than 5,000, the newest 5,000.
pub fn signals(app: &mut App, _ctx: &Ctx, p: SpecRunParams) -> ApiResult<Vec<StrategySignal>> {
    let mut out = std::collections::VecDeque::new();
    play(app, p.spec, &p.dataset_id, Ms::MAX, |s| {
        if out.len() == MAX_SIGNALS {
            out.pop_front();
        }
        out.push_back(s);
    })?;
    Ok(out.into())
}

/// `strategy.quick`: A fast single run while editing.
pub fn quick(app: &mut App, _ctx: &Ctx, p: SpecRunParams) -> ApiResult<QuickResult> {
    let settings = app.settings()?.default_config;
    let run = super::research::run_context(app, &p.dataset_id)?;
    let costs = p.costs.unwrap_or(settings.broker);
    traddy_research::quick(&run, &p.spec, &costs, settings.starting_balance_micros)
}
