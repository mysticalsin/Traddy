use crate::params::*;
use crate::{App, Ctx, market};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use traddy_domain::*;
use traddy_research::{Job, RunContext};
use traddy_signals::SignalConfig;

/// What the registry needs to know about an experiment without reading its report, which can be megabytes.
/// Stored under the experiment's id in `experiment_index`.
#[derive(Serialize, Deserialize)]
pub(crate) struct Entry {
    pub summary: ExperimentSummary,
    pub strategy_id: String,
    pub strategy_version: u32,
    /// The strategy this one descends from, through every copy.
    family: String,
    /// Settings tried. 0 until any work was done.
    trials: u32,
    data: (Ms, Ms),
    holdout: (Ms, Ms),
    holdout_opened: bool,
}

/// What a run used besides its configuration, kept so that it can be repeated after rules, instruments or the
/// calendar have changed. Stored in `experiment_inputs`; the schedule itself is in `schedules` under its hash.
#[derive(Serialize, Deserialize)]
struct Inputs {
    instrument: Instrument,
    signals: SignalConfig,
    calendar_hash: String,
}

#[derive(Serialize, Deserialize)]
struct Schedule {
    events: Vec<NewsRef>,
    covers: Option<(Ms, Ms)>,
}

/// The releases around the data. The rest of the calendar cannot matter to a run, so it is not part of its record.
fn schedule(run: &RunContext) -> Schedule {
    let (from, to) = (run.dataset.meta.from - 2 * DAY, run.dataset.meta.to + 2 * DAY);
    let all = run.news.events();
    Schedule {
        events: run.news.between(from, to, Impact::None).cloned().collect(),
        covers: all.first().zip(all.last()).map(|(a, b)| (a.at.max(from), b.at.min(to))),
    }
}

pub(crate) fn entries(app: &App) -> ApiResult<Vec<Entry>> {
    app.all("experiment_index")
}

fn code_version() -> String {
    format!("traddy {}", env!("CARGO_PKG_VERSION"))
}

fn overlap(a: (Ms, Ms), b: (Ms, Ms)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// Follows `parent` links to the first strategy of a line.
fn family(app: &App, spec: &StrategySpec) -> ApiResult<String> {
    let (mut id, mut parent) = (spec.id.clone(), spec.parent.clone());
    let mut seen = BTreeSet::new();
    while let Some(up) = parent.take() {
        if !seen.insert(up.clone()) {
            break;
        }
        let Some(older) = app.load::<StrategySpec>("strategy_versions", &up)? else { break };
        (id, parent) = (older.id, older.parent);
    }
    Ok(id)
}

/// Everything a run needs, as things stand now.
pub(crate) fn run_context(app: &mut App, dataset_id: &str) -> ApiResult<RunContext> {
    let dataset = app.dataset(dataset_id)?;
    let instrument = app.instrument(&dataset.meta.instrument_id)?;
    let news = market::news_index(app, &instrument)?.as_ref().clone();
    Ok(RunContext { dataset, instrument, signals: app.signal_config()?, news })
}

/// Everything a run needs, as things stood when the experiment was registered.
fn original_context(app: &mut App, e: &Experiment) -> ApiResult<RunContext> {
    let dataset = app.dataset(&e.config.dataset_id)?;
    let inputs: Inputs = app.need("experiment_inputs", "record of inputs for the experiment", &e.id)?;
    let schedule: Schedule = app.need("schedules", "stored calendar", &inputs.calendar_hash)?;
    if hash_json(&schedule) != inputs.calendar_hash {
        return Err(ApiError::refused("The calendar this experiment used was changed after it was stored.").hint("Run a new experiment."));
    }
    Ok(RunContext { dataset, instrument: inputs.instrument, signals: inputs.signals, news: NewsIndex::new(schedule.events, schedule.covers) })
}

/// Trades of live paper sessions with this strategy, opened after the experiment fixed it.
fn forward_trades(app: &App, e: &Experiment) -> ApiResult<u32> {
    let id = &e.config.strategy.id;
    let version = format!("{id}@{}", e.config.strategy.version);
    let sessions: BTreeSet<String> = app
        .session_metas()?
        .into_iter()
        .filter(|s| s.kind == SessionKind::Live && s.config.strategy_id.as_ref().is_some_and(|s| s == id || *s == version))
        .map(|s| s.id)
        .collect();
    if sessions.is_empty() {
        return Ok(0);
    }
    // A plain id runs the latest version. When that has moved on, its trades say nothing about this one.
    let current: Option<StrategySpec> = app.load("strategies", id)?;
    if current.is_none_or(|c| c.hash != e.strategy_hash) {
        return Ok(0);
    }
    let trades: Vec<Trade> = app.all("trades")?;
    Ok(trades.iter().filter(|t| t.source == TradeSource::Paper && t.entry_at >= e.created_at && t.session_id.as_ref().is_some_and(|s| sessions.contains(s))).count() as u32)
}

fn refresh_gate(app: &App, e: &mut Experiment) -> ApiResult<()> {
    if e.status == JobStatus::Done {
        e.gate = traddy_research::gate(e, forward_trades(app, e)?);
    }
    Ok(())
}

/// Settings an experiment tries: one, or every combination of its sweep.
fn tried(c: &ExperimentConfig) -> u32 {
    c.sweep.iter().fold(1, |n, a| n.saturating_mul(a.values.len() as u32))
}

fn summary(e: &Experiment, instrument_id: String) -> ExperimentSummary {
    let report = e.report.as_ref();
    // The number people remember is the one from data the choice was not made on.
    let stats = report.and_then(|r| r.walk_forward_total.as_ref().or_else(|| r.segments.iter().find(|s| s.name == "validation").map(|s| &s.stats)));
    ExperimentSummary {
        id: e.id.clone(),
        name: e.config.name.clone(),
        strategy_name: e.config.strategy.name.clone(),
        strategy_hash: e.strategy_hash.clone(),
        dataset_id: e.config.dataset_id.clone(),
        instrument_id,
        provenance: e.provenance,
        created_at: e.created_at,
        status: e.status,
        n: stats.map_or(0, |s| s.n),
        expectancy_r: stats.and_then(|s| s.expectancy_r.clone()),
        net_micros: stats.map_or(0, |s| s.net_micros),
        holdout_sealed: e.holdout.sealed,
        gate: e.gate.status,
        trials: Some(tried(&e.config).saturating_add(e.prior_trials.unwrap_or(0))),
    }
}

/// Saves an experiment and its line in the registry.
fn keep(app: &mut App, e: &Experiment) -> ApiResult<()> {
    let mut entry: Entry = app.need("experiment_index", "experiment", &e.id)?;
    entry.summary = summary(e, entry.summary.instrument_id);
    entry.holdout_opened = !e.holdout.sealed;
    if e.progress.done > 0 {
        entry.trials = tried(&e.config);
    }
    app.save("experiments", &e.id, e)?;
    app.save("experiment_index", &e.id, &entry)
}

fn find(app: &App, id: &str) -> ApiResult<Experiment> {
    app.need("experiments", "experiment", id)
}

/// `research.list`: Every experiment ever started, including failures.
pub fn list(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<ExperimentSummary>> {
    let mut all: Vec<ExperimentSummary> = entries(app)?.into_iter().map(|e| e.summary).collect();
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    Ok(all)
}

/// Earlier looks at holdouts that share days with this one, by any experiment on the same instrument.
fn openings(all: &[Entry], instrument_id: &str, holdout: (Ms, Ms), except: &str) -> u32 {
    all.iter().filter(|e| e.holdout_opened && e.summary.id != except && e.summary.instrument_id == instrument_id && overlap(e.holdout, holdout)).count() as u32
}

/// `research.create`: Registers an experiment and seals its holdout.
pub fn create(app: &mut App, ctx: &Ctx, mut config: ExperimentConfig) -> ApiResult<Experiment> {
    let text = |s: &str, max: usize| s.chars().count() <= max;
    config.name = config.name.trim().into();
    if config.name.is_empty() || !text(&config.name, 120) || config.name.chars().any(char::is_control) {
        return Err(ApiError::invalid("An experiment needs a name of at most 120 characters.").hint("Say what is being tested."));
    }
    if config.hypothesis.trim().is_empty() || !text(&config.hypothesis, 4_000) {
        return Err(ApiError::invalid("Write down what you expect before running, in at most 4,000 characters.")
            .hint("One sentence is enough. It cannot be added afterwards, and the promotion checks need it."));
    }
    let mut run = run_context(app, &config.dataset_id)?;
    let schedule = schedule(&run);
    run.news = NewsIndex::new(schedule.events.clone(), schedule.covers);
    // Checked before the strategy is stored, so that the message is about the experiment and not about saving.
    traddy_research::plan(&run, config.clone(), "check", &code_version(), 0, 0, ctx.now)?;
    config.strategy = super::strategy::freeze(app, ctx, config.strategy)?;

    let meta = run.dataset.meta.clone();
    let family = family(app, &config.strategy)?;
    let earlier = entries(app)?;
    let prior: u32 = earlier
        .iter()
        .filter(|e| e.summary.instrument_id == meta.instrument_id && overlap(e.data, (meta.from, meta.to)))
        .filter(|e| e.family == family || e.summary.strategy_hash == config.strategy.hash)
        .map(|e| e.trials)
        .fold(0, u32::saturating_add);

    let id = app.new_id("exp")?;
    let mut e = traddy_research::plan(&run, config, &id, &code_version(), prior, 0, ctx.now)?;
    e.holdout.times_opened = openings(&earlier, &meta.instrument_id, (e.holdout.from, e.holdout.to), &id);

    let calendar_hash = hash_json(&schedule);
    app.save("schedules", &calendar_hash, &schedule)?;
    app.save("experiment_inputs", &id, &Inputs { instrument: run.instrument, signals: run.signals, calendar_hash: calendar_hash.clone() })?;
    let entry = Entry {
        summary: summary(&e, meta.instrument_id.clone()),
        strategy_id: e.config.strategy.id.clone(),
        strategy_version: e.config.strategy.version,
        family,
        trials: 0,
        data: (meta.from, meta.to),
        holdout: (e.holdout.from, e.holdout.to),
        holdout_opened: false,
    };
    app.save("experiment_index", &id, &entry)?;
    keep(app, &e)?;
    app.audit(
        ctx,
        "experiment",
        &id,
        format!(
            "Experiment {id} was registered: strategy {}@{} on {} ({}). Its holdout is sealed. Earlier trials counted against it: {prior}.",
            e.config.strategy.id, e.config.strategy.version, e.config.dataset_id, meta.instrument_id
        ),
        Some(format!("{{\"config\":\"{}\",\"strategy\":\"{}\",\"dataset\":\"{}\",\"calendar\":\"{calendar_hash}\"}}", e.config_hash, e.strategy_hash, e.dataset_hash)),
    )?;
    Ok(e)
}

/// `research.get`: One experiment with its report.
pub fn get(app: &mut App, _ctx: &Ctx, p: IdParams) -> ApiResult<Experiment> {
    let mut e = find(app, &p.id)?;
    refresh_gate(app, &mut e)?;
    Ok(e)
}

fn over(s: JobStatus) -> bool {
    matches!(s, JobStatus::Done | JobStatus::Failed | JobStatus::Canceled)
}

/// `research.advance`: Does the next pieces of work. A job lost by a restart begins again from the start.
pub fn advance(app: &mut App, ctx: &Ctx, p: AdvanceParams) -> ApiResult<Experiment> {
    if !(1..=1_000).contains(&p.units) {
        return Err(ApiError::invalid("Ask for 1 to 1,000 pieces of work at a time."));
    }
    let mut e = find(app, &p.id)?;
    if over(e.status) {
        app.jobs.remove(&p.id);
        refresh_gate(app, &mut e)?;
        return Ok(e);
    }
    // Out of the map while it works: if this request fails, the job is dropped and simply starts again.
    let job = match app.jobs.remove(&p.id) {
        Some(j) => Ok(j),
        None => original_context(app, &e).and_then(|c| Job::new(c, e.clone())),
    };
    match job {
        Ok(mut job) => {
            let finished = job.advance(p.units, ctx.now);
            e = job.experiment.clone();
            if !finished {
                app.jobs.insert(p.id.clone(), job);
            }
        }
        // It stays in the registry as failed: an experiment that cannot run is still a trial that was started.
        Err(why) => {
            e.status = JobStatus::Failed;
            e.finished_at = Some(ctx.now);
            e.error = Some(why.to_string());
        }
    }
    match e.status {
        JobStatus::Done => {
            refresh_gate(app, &mut e)?;
            let trades = e.report.as_ref().map_or(0, |r| r.segments.iter().map(|s| s.stats.n).sum::<u32>());
            app.audit(ctx, "experiment", &e.id, format!("Experiment {} finished with {trades} trades in training and validation.", e.id), e.result_hash.clone())?;
        }
        JobStatus::Failed => {
            let why = e.error.clone().unwrap_or_else(|| "No reason was recorded.".into());
            app.audit(ctx, "experiment", &e.id, format!("Experiment {} failed. {why}", e.id), None)?;
        }
        _ => {}
    }
    keep(app, &e)?;
    Ok(e)
}

/// `research.cancel`: Stops an experiment. It stays in the registry.
pub fn cancel(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Experiment> {
    let mut e = find(app, &p.id)?;
    if over(e.status) {
        return Err(ApiError::refused("This experiment is already over, so there is nothing to stop."));
    }
    app.jobs.remove(&p.id);
    e.status = JobStatus::Canceled;
    e.finished_at = Some(ctx.now);
    e.progress.label = "Stopped".into();
    keep(app, &e)?;
    app.audit(ctx, "experiment", &e.id, format!("Experiment {} was stopped after {} of {} steps. It stays in the registry.", e.id, e.progress.done, e.progress.total), None)?;
    Ok(e)
}

fn reason(text: &str, what: &str) -> ApiResult<String> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > 1_000 {
        return Err(ApiError::invalid(format!("{what} needs a reason of at most 1,000 characters.")).hint("Write down why you are doing it now. It goes into the log."));
    }
    Ok(t.into())
}

/// `research.open_holdout`: Opens the sealed holdout, once.
pub fn open_holdout(app: &mut App, ctx: &Ctx, p: ReasonParams) -> ApiResult<Experiment> {
    let why = reason(&p.reason, "Opening the holdout")?;
    let mut e = find(app, &p.id)?;
    let instrument_id = app.need::<Entry>("experiment_index", "experiment", &p.id)?.summary.instrument_id;
    // Others may have looked since this one was registered.
    if e.holdout.sealed {
        e.holdout.times_opened = openings(&entries(app)?, &instrument_id, (e.holdout.from, e.holdout.to), &e.id);
    }
    let run = original_context(app, &e)?;
    traddy_research::open_holdout(&run, &mut e, ctx.now)?;
    refresh_gate(app, &mut e)?;
    keep(app, &e)?;
    let looks = if e.holdout.times_opened > 1 { format!(" It overlaps holdouts opened {} time(s) before, so it is no longer clean.", e.holdout.times_opened - 1) } else { String::new() };
    app.audit(ctx, "experiment", &e.id, format!("The holdout of experiment {} was opened.{looks} Reason given: {why}", e.id), e.result_hash.clone())?;
    Ok(e)
}

/// A finished experiment about to be run a second time, with everything that takes.
pub struct SecondRun {
    run: RunContext,
    experiment: Experiment,
}

impl SecondRun {
    /// The long part. It needs nothing from the application, so other requests can be answered meanwhile.
    pub fn run(&mut self, now: Ms) -> ApiResult<()> {
        traddy_research::reproduce(&self.run, &mut self.experiment, now)
    }
}

impl App {
    /// `research.reproduce` in three steps, for a host that must keep answering: this, `SecondRun::run`, then
    /// `reproduce_finish`.
    pub fn reproduce_start(&mut self, p: &IdParams) -> ApiResult<SecondRun> {
        let experiment = find(self, &p.id)?;
        Ok(SecondRun { run: original_context(self, &experiment)?, experiment })
    }

    pub fn reproduce_finish(&mut self, ctx: &Ctx, second: SecondRun) -> ApiResult<Experiment> {
        self.transaction(ctx, |app| record_second_run(app, ctx, second.experiment))
    }
}

/// `research.reproduce`: Runs it all again and compares hashes.
pub fn reproduce(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Experiment> {
    let mut second = app.reproduce_start(&p)?;
    second.run(ctx.now)?;
    record_second_run(app, ctx, second.experiment)
}

fn record_second_run(app: &mut App, ctx: &Ctx, second: Experiment) -> ApiResult<Experiment> {
    let mut e = find(app, &second.id)?;
    if (&e.result_hash, e.holdout.sealed) != (&second.result_hash, second.holdout.sealed) {
        return Err(ApiError::refused("This experiment changed while it was being run again, so there is nothing to compare.").hint("Run it again once more."));
    }
    e.reproduction = second.reproduction;
    refresh_gate(app, &mut e)?;
    keep(app, &e)?;
    let equal = e.reproduction.as_ref().is_some_and(|r| r.equal);
    let said = if equal { "gave an identical result" } else { "gave a DIFFERENT result" };
    app.audit(ctx, "experiment", &e.id, format!("Running experiment {} again {said}.", e.id), e.reproduction.as_ref().map(|r| r.second_hash.clone()))?;
    Ok(e)
}

/// `research.promote`: Approves a strategy whose checks all pass.
pub fn promote(app: &mut App, ctx: &Ctx, p: ReasonParams) -> ApiResult<Experiment> {
    let why = reason(&p.reason, "A promotion")?;
    let mut e = find(app, &p.id)?;
    refresh_gate(app, &mut e)?;
    // The checks decide, not the stored status.
    let open: Vec<&str> = e.gate.checks.iter().filter(|c| c.pass != Some(true)).map(|c| c.label.as_str()).collect();
    if e.status != JobStatus::Done || e.gate.checks.is_empty() || !open.is_empty() {
        let list = if open.is_empty() { "the experiment has not finished".into() } else { open.join("; ") };
        return Err(ApiError::refused(format!("This strategy cannot be promoted yet. Not passed: {list}.")).hint("Every check has to pass. A check that was not measured counts as not passed."));
    }
    if e.gate.status == GateStatus::Promoted {
        return Err(ApiError::refused("This experiment has already promoted its strategy."));
    }
    let s = super::strategy::crown(app, &e.config.strategy.id, &e.strategy_hash, ctx.now)?;
    e.gate.status = GateStatus::Promoted;
    e.gate.approved_by = Some("person".into());
    e.gate.approved_at = Some(ctx.now);
    e.gate.note = Some(why.clone());
    keep(app, &e)?;
    app.audit(ctx, "strategy", &format!("{}@{}", s.id, s.version), format!("Strategy {}@{} was promoted to champion on the evidence of experiment {}. Reason given: {why}", s.id, s.version, e.id), e.result_hash.clone())?;
    Ok(e)
}

/// `research.manifest`: Everything needed to repeat an experiment.
pub fn manifest(app: &mut App, _ctx: &Ctx, p: IdParams) -> ApiResult<TextFile> {
    let mut e = find(app, &p.id)?;
    refresh_gate(app, &mut e)?;
    let inputs: Inputs = app.need("experiment_inputs", "record of inputs for the experiment", &p.id)?;
    let report = e.report.as_ref();
    let segments = |list: &[SegmentResult]| list.iter().map(|s| serde_json::json!({ "part": s.name, "from": iso_minute(s.from), "to": iso_minute(s.to), "trades": s.stats.n, "net_micros": s.stats.net_micros, "expectancy_r": s.stats.expectancy_r })).collect::<Vec<_>>();
    let doc = serde_json::json!({
        "experiment": e.id,
        "name": e.config.name,
        "hypothesis": e.config.hypothesis,
        "status": e.status,
        "code_version": e.code_version,
        "registered_utc": iso_minute(e.created_at),
        "finished_utc": e.finished_at.map(iso_minute),
        "error": e.error,
        "hashes": {
            "config": e.config_hash,
            "strategy": e.strategy_hash,
            "dataset": e.dataset_hash,
            "calendar": inputs.calendar_hash,
            "result": e.result_hash,
        },
        "data": { "dataset_id": e.config.dataset_id, "provenance": e.provenance, "quality": e.data_verdict, "bars_processed": e.bars_processed },
        "prior_trials": e.prior_trials,
        "holdout": { "from": iso_minute(e.holdout.from), "to": iso_minute(e.holdout.to), "sealed": e.holdout.sealed, "times_opened": e.holdout.times_opened, "result": e.holdout.result },
        "parts": report.map(|r| segments(&r.segments)),
        "walk_forward": report.map(|r| segments(&r.walk_forward)),
        "reproduction": e.reproduction,
        "promotion_checks": e.gate,
        "warnings": report.map(|r| &r.warnings),
        "config": e.config,
        "instrument": inputs.instrument,
        "engine_numbers": inputs.signals,
        "how_to_repeat": "Import data with the same dataset hash, load the same calendar and rule numbers, then run this configuration. The result hash must match.",
    });
    let content = serde_json::to_string_pretty(&doc).map_err(|e| ApiError::internal(format!("The manifest could not be written: {e}.")))?;
    Ok(TextFile { name: format!("{}-manifest.json", p.id), mime: "application/json".into(), content })
}
