use crate::params::*;
use crate::{App, Ctx, audit as log, backup as copy, seed, status as state};
use traddy_broker::PaperBroker;
use traddy_domain::*;
use traddy_signals::{SignalConfig, SignalEngine};

/// `system.status`: What is ready, what is missing, and whether the kill switch is engaged.
pub fn status(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<SystemStatus> {
    state::status(app, ctx)
}

/// `system.kill`: Engages the kill switch at once, or releases it with a reason.
pub fn kill(app: &mut App, ctx: &Ctx, p: KillParams) -> ApiResult<KillSwitch> {
    let before = app.kill_switch()?;
    let reason = p.reason.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    if reason.as_ref().is_some_and(|r| r.chars().count() > 500) {
        return Err(ApiError::invalid("The reason is longer than 500 characters.").hint("Shorten it to a sentence or two."));
    }
    let said = reason.as_ref().map_or(String::new(), |r| format!(" Reason given: {r}"));
    let after = if p.engage {
        let summary = if before.engaged { "The kill switch was engaged again." } else { "The kill switch was engaged. Nothing can be opened until it is released." };
        app.audit(ctx, "kill", "kill-switch", format!("{summary}{said}"), None)?;
        KillSwitch {
            engaged: true,
            since: if before.engaged { before.since } else { Some(ctx.now) },
            reason: reason.or(before.reason.filter(|_| before.engaged)),
            by: Some("person".into()),
        }
    } else {
        if reason.is_none() {
            return Err(ApiError::invalid("Releasing the kill switch needs a reason.").hint("Write down what changed since it was engaged."));
        }
        if !before.engaged {
            return Ok(before);
        }
        app.audit(ctx, "kill", "kill-switch", format!("The kill switch was released.{said}"), None)?;
        KillSwitch { engaged: false, since: Some(ctx.now), reason, by: Some("person".into()) }
    };
    app.save("state", "kill", &after)?;
    Ok(after)
}

/// `system.load_sample`: Generates five labelled synthetic markets and a synthetic calendar.
pub fn load_sample(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<SampleLoaded> {
    seed::load_sample(app, ctx)
}

/// `system.audit`: The audit log, newest first.
pub fn audit(app: &mut App, _ctx: &Ctx, p: AuditParams) -> ApiResult<AuditPage> {
    let limit = p.limit.unwrap_or(100).clamp(1, 1_000) as usize;
    log::page(app, p.kind.as_deref(), p.text.as_deref(), p.before_seq, limit)
}

/// `system.verify_audit`: Recomputes the whole hash chain.
pub fn verify_audit(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<AuditCheck> {
    log::check(app)
}

/// `system.backup`: Everything in one JSON text, with its hash.
pub fn backup(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<Backup> {
    copy::create(app, ctx)
}

/// `system.restore`: Replaces everything with a backup after checking its hash.
pub fn restore(app: &mut App, ctx: &Ctx, p: RestoreParams) -> ApiResult<RestoreResult> {
    copy::restore(app, ctx, &p.json)
}

/// `system.erase`: Deletes everything. Needs the word ERASE.
pub fn erase(app: &mut App, ctx: &Ctx, p: EraseParams) -> ApiResult<Empty> {
    if p.confirm != "ERASE" {
        return Err(ApiError::invalid("Nothing was deleted, because the word ERASE was not typed.").hint("Type ERASE in capital letters to delete everything."));
    }
    app.store.erase()?;
    copy::forget_everything(app);
    log::load(app)?;
    seed::seed(app, ctx)?;
    app.audit(ctx, "system", "traddy", "Everything stored before this moment was erased on request.", None)?;
    Ok(Empty {})
}

/// `system.latency`: Measured time per engine stage in this run.
pub fn latency(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<StageLatency>> {
    Ok(app.latency.view())
}

const BENCH_BARS: usize = 10_000;

/// `system.bench`: Runs the engine over a fixed synthetic workload so the host can time it.
pub fn bench(app: &mut App, ctx: &Ctx, p: BenchParams) -> ApiResult<BenchResult> {
    if !(1..=200).contains(&p.units) {
        return Err(ApiError::invalid("The benchmark runs between 1 and 200 units.").hint("Start with 5."));
    }
    let (instrument, bars) = match app.derived.bench.take() {
        Some(b) => b,
        None => {
            let instrument = traddy_market::registry::built_in()
                .into_iter()
                .find(|i| i.id == "XAUUSD")
                .ok_or_else(|| ApiError::internal("The benchmark market is missing."))?;
            let params = GenerateParams { instrument_id: instrument.id.clone(), seed: 1, days: 8, start: None, name: None };
            let mut bars = traddy_market::synth::generate(&params, &instrument)?.bars;
            bars.truncate(BENCH_BARS);
            (instrument, bars)
        }
    };
    let start = app.services.micros();
    let mut fills = 0;
    for _ in 0..p.units {
        fills = bench_unit(&instrument, &bars);
    }
    let elapsed_ms = start.zip(app.services.micros()).map(|(a, b)| b.saturating_sub(a) as f64 / 1_000.0);
    let result = BenchResult {
        label: "Signals and simulated broker".into(),
        bars: bars.len() as u32 * p.units,
        units: p.units,
        note: format!(
            "Each unit runs {} generated one-minute bars through the signal engine and the paper broker, with {fills} simulated fills. Runs in the {}.",
            bars.len(),
            if ctx.host == Host::Browser { "browser" } else { "local server" }
        ),
        elapsed_ms,
    };
    app.derived.bench = Some((instrument, bars));
    Ok(result)
}

/// One pass: signals on every bar, and a small order with stop and target every hour.
fn bench_unit(instrument: &Instrument, bars: &[Bar]) -> usize {
    let mut engine = SignalEngine::new(instrument, Tf::M1, SignalConfig::draft());
    let mut broker = PaperBroker::new(instrument.clone(), BrokerConfig::default(), 100_000 * 1_000_000);
    for (i, bar) in bars.iter().enumerate() {
        engine.on_bar(bar);
        broker.on_bar(bar, Tf::M1);
        let Some(atr) = engine.atr(Tf::M15).filter(|_| i % 60 == 59) else { continue };
        let (side, sign) = if i % 120 == 59 { (Side::Buy, 1.0) } else { (Side::Sell, -1.0) };
        let away = |dir: f64| Some(instrument.to_price(bar.c + instrument.to_ticks(dir * sign * 2.0 * atr)));
        let order = OrderRequest {
            client_key: format!("bench-{i}"),
            side,
            kind: OrderType::Market,
            qty: instrument.min_qty,
            price: None,
            stop_loss: away(-1.0),
            take_profit: away(1.0),
            expires_bars: None,
            setup: None,
            note: None,
            proposal_id: None,
        };
        // A refused order is part of the workload, not a failure of the benchmark.
        let _ = broker.submit(&order, bar.t + MINUTE);
    }
    broker.fills().len()
}

/// `settings.get`: All preferences, including risk limits.
pub fn settings(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Settings> {
    app.settings()
}

/// `settings.set`: Changes the given preferences.
pub fn set_settings(app: &mut App, ctx: &Ctx, p: SettingsPatch) -> ApiResult<Settings> {
    crate::settings::set(app, ctx, p)
}
