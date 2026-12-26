//! What is ready, what is missing and what stands in the way of a new trade.
use crate::market::Pictures;
use crate::{App, Ctx};
use std::collections::HashMap;
use traddy_domain::*;

/// Answers derived from stored data. Each is kept together with the revisions it was made from.
#[derive(Default)]
pub(crate) struct Derived {
    counts: HashMap<&'static str, (u64, u32)>,
    readiness: Option<([u64; 6], Vec<ReadinessItem>)>,
    policies: Option<(u64, Vec<FirmPolicy>)>,
    pub pictures: Pictures,
    /// Price data for `system.bench`, made once.
    pub bench: Option<(Instrument, Vec<Bar>)>,
}

/// Number of documents in a collection, counted again only after it changed.
pub(crate) fn count(app: &mut App, collection: &'static str) -> ApiResult<u32> {
    let now = app.revisions.of(collection);
    if let Some((then, n)) = app.derived.counts.get(collection)
        && *then == now
    {
        return Ok(*n);
    }
    let n = app.store.count(collection)?;
    app.derived.counts.insert(collection, (now, n));
    Ok(n)
}

/// Names of the limits that are not set, in the words the interface uses.
pub(crate) fn missing_limits(l: &RiskLimits) -> Vec<&'static str> {
    [
        ("Loss on one trade", l.max_trade_loss_micros.is_none()),
        ("Loss in one day", l.max_daily_loss_micros.is_none()),
        ("Fall from the highest point", l.max_drawdown_micros.is_none()),
        ("Size of one position", l.max_position_qty.is_none()),
        ("Leverage", l.max_leverage.is_none()),
        ("Positions open at once", l.max_open_positions.is_none()),
        ("Trades in one day", l.max_trades_per_day.is_none()),
        ("Spread", l.max_spread_ticks.is_none()),
        ("Slippage", l.max_slippage_ticks.is_none()),
        ("Age of the last price", l.max_quote_age_ms.is_none()),
        ("Quiet time around news", l.news_blackout_min.is_none()),
        ("Allowed markets", l.allowed_instruments.is_empty()),
    ]
    .into_iter()
    .filter_map(|(name, missing)| missing.then_some(name))
    .collect()
}

/// Limits that are set but protect little, in words. They are allowed: the trader decides.
pub(crate) fn weak_limits(l: &RiskLimits, balance_micros: i64) -> Vec<String> {
    let mut out = Vec::new();
    let share = |v: i64| v as f64 / balance_micros.max(1) as f64 * 100.0;
    let mut money = |v: Option<i64>, most: f64, name: &str| {
        if let Some(v) = v
            && share(v) > most
        {
            out.push(format!("The limit \"{name}\" is {:.1}% of the starting balance. Above {most}% a few bad trades can end an account.", share(v)));
        }
    };
    money(l.max_trade_loss_micros, 2.0, "Loss on one trade");
    money(l.max_daily_loss_micros, 6.0, "Loss in one day");
    money(l.max_drawdown_micros, 20.0, "Fall from the highest point");
    if let (Some(trade), Some(day)) = (l.max_trade_loss_micros, l.max_daily_loss_micros)
        && trade > day
    {
        out.push("One trade may lose more than a whole day is allowed to, so the daily limit cannot hold.".into());
    }
    if let (Some(day), Some(fall)) = (l.max_daily_loss_micros, l.max_drawdown_micros)
        && day > fall
    {
        out.push("One day may lose more than equity is allowed to fall in total.".into());
    }
    if let Some(x) = l.max_leverage.filter(|x| *x > 30.0) {
        out.push(format!("Leverage of up to {x} times is allowed. At that size a move of {:.1}% against the position takes the whole account.", 100.0 / x));
    }
    if l.max_quote_age_ms.is_some_and(|a| a > 10 * MINUTE) {
        out.push("Prices more than ten minutes old still count as fresh.".into());
    }
    if l.news_blackout_min == Some(0) {
        out.push("The quiet time around news is switched off, so entries stay possible during releases.".into());
    }
    out
}

/// Reasons why nothing that opens risk may pass right now, from outside any market.
pub(crate) fn blockers(app: &mut App) -> ApiResult<Vec<String>> {
    let mut out = Vec::new();
    if app.kill_switch()?.engaged {
        out.push("The kill switch is engaged.".into());
    }
    let missing = missing_limits(&app.settings()?.limits);
    if !missing.is_empty() {
        out.push(format!("Risk limits are not set: {}.", missing.join(", ")));
    }
    Ok(out)
}

pub(crate) fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The path for a new trader, in order.
pub(crate) fn readiness(app: &mut App) -> ApiResult<Vec<ReadinessItem>> {
    let key = ["datasets", "instruments", "settings", "cards", "news", "sessions"].map(|c| app.revisions.of(c));
    if let Some((then, items)) = &app.derived.readiness
        && *then == key
    {
        return Ok(items.clone());
    }
    let item = |id: &str, label: &str, done: bool, required: bool, detail: String, route: &str, action: &str| ReadinessItem {
        id: id.into(),
        label: label.into(),
        done,
        required,
        detail,
        route: route.into(),
        action: action.into(),
    };
    let sets: Vec<DatasetMeta> = app.all("datasets")?;
    let used: std::collections::BTreeSet<&str> = sets.iter().map(|d| d.instrument_id.as_str()).collect();
    let instruments = app.instruments()?;
    let confirmed: Vec<&str> = instruments.iter().filter(|i| i.verified_at.is_some()).map(|i| i.symbol.as_str()).collect();
    let open: Vec<&str> = instruments.iter().filter(|i| used.contains(i.id.as_str()) && i.verified_at.is_none()).map(|i| i.symbol.as_str()).collect();
    let missing = missing_limits(&app.settings()?.limits);
    let config = app.signal_config()?;
    let unapproved = config.unapproved(None).len();
    let events = count(app, "news")?;
    let sessions = count(app, "sessions")?;
    let items = vec![
        item(
            "data",
            "Load price data",
            !sets.is_empty(),
            true,
            if sets.is_empty() { "There is no price data yet. Load the sample markets or import a file.".into() } else { format!("{} loaded.", plural(sets.len(), "dataset")) },
            "market",
            "Load data",
        ),
        item(
            "instrument",
            "Confirm an instrument's numbers",
            !confirmed.is_empty(),
            false,
            match (confirmed.is_empty(), open.is_empty()) {
                (true, _) => "Tick value, spread and hours are typical ones. Compare them with your own broker, otherwise money figures are estimates.".into(),
                (false, true) => format!("Confirmed: {}.", confirmed.join(", ")),
                (false, false) => format!("Confirmed: {}. Still to check: {}.", confirmed.join(", "), open.join(", ")),
            },
            "market",
            "Check numbers",
        ),
        item(
            "limits",
            "Set your risk limits",
            missing.is_empty(),
            true,
            if missing.is_empty() { "Every limit is set. Each order is checked against all of them.".into() } else { format!("Not set: {}. Until they are, every order is rejected.", missing.join(", ")) },
            "preferences",
            "Set limits",
        ),
        item(
            "rules",
            "Approve the six wave rules",
            unapproved == 0,
            true,
            if unapproved == 0 { "All six are approved, so the engine may propose paper trades.".into() } else { format!("{} of 6 still {} your approval before the engine may propose a trade.", unapproved, if unapproved == 1 { "needs" } else { "need" }) },
            "library",
            "Review rules",
        ),
        item(
            "calendar",
            "Load a news calendar",
            events > 0,
            false,
            if events == 0 { "Without a calendar Traddy cannot warn you before a release.".into() } else { format!("{} on file.", plural(events as usize, "release")) },
            "news",
            "Load calendar",
        ),
        item(
            "session",
            "Start a paper session",
            sessions > 0,
            true,
            if sessions == 0 { "Replay past data with the future hidden, using simulated money.".into() } else { format!("{} so far.", plural(sessions as usize, "session")) },
            "replay",
            "Start session",
        ),
    ];
    app.derived.readiness = Some((key, items.clone()));
    Ok(items)
}

/// Firm rules whose last check is out of date.
fn stale_policies(app: &mut App, now: Ms) -> ApiResult<Vec<String>> {
    let rev = app.revisions.of("policies");
    if app.derived.policies.as_ref().is_none_or(|(then, _)| *then != rev) {
        app.derived.policies = Some((rev, app.all("policies")?));
    }
    let all = app.derived.policies.as_ref().map(|(_, p)| p.as_slice()).unwrap_or_default();
    Ok(all
        .iter()
        .filter_map(|p| match traddy_risk::policy::policy_status(p, now) {
            (PolicyStatus::Stale, why) => Some(format!("The rules of {} {} are out of date. {why}", p.firm, p.program)),
            _ => None,
        })
        .collect())
}

fn active_session(app: &App) -> ApiResult<Option<SessionMeta>> {
    match app.active_session_id()? {
        // A blind session keeps its market and dates to itself here as well.
        Some(id) => app.load("sessions", &id)?.map(|m| crate::desk::public_meta(app, m)).transpose(),
        None => Ok(None),
    }
}

pub(crate) fn status(app: &mut App, ctx: &Ctx) -> ApiResult<SystemStatus> {
    let kill = app.kill_switch()?;
    let readiness = readiness(app)?;
    let (storage_ok, mut storage_note) = app.services.storage();
    if storage_note.is_empty() {
        storage_note = match ctx.host {
            Host::Server => "Everything is saved on this computer.",
            Host::Browser => "Everything is saved in this browser only. Clearing its data deletes it, so keep a backup.",
        }
        .into();
    }
    let active_session = active_session(app)?;
    let mut warnings = Vec::new();
    let pending_proposals = match &active_session {
        Some(m) if m.status != SessionStatus::Finished => match crate::desk::pending_proposals(app, ctx, &m.id) {
            Ok(n) => n,
            // The rest of the status must still arrive, or nobody could find out what is wrong.
            Err(e) => {
                warnings.push(format!("The active session cannot be opened. {}", e.message));
                0
            }
        },
        _ => 0,
    };
    if kill.engaged {
        warnings.push("The kill switch is engaged. Nothing can be opened until you release it.".into());
    }
    if !storage_ok {
        warnings.push(format!("Changes cannot be saved. {storage_note}"));
    }
    if let Some(b) = &app.chain.broken {
        warnings.push(format!("The audit log is damaged. {}", b.message));
    }
    let settings = app.settings()?;
    warnings.extend(weak_limits(&settings.limits, settings.default_config.starting_balance_micros));
    warnings.extend(stale_policies(app, ctx.now)?);
    Ok(SystemStatus {
        version: env!("CARGO_PKG_VERSION").into(),
        host: ctx.host,
        mode: "paper".into(),
        now: ctx.now,
        kill,
        ready: readiness.iter().all(|r| r.done || !r.required),
        readiness,
        active_session,
        datasets: count(app, "datasets")?,
        trades: count(app, "trades")?,
        pending_proposals,
        audit_events: app.chain.entries,
        audit_ok: app.chain.broken.is_none(),
        storage_ok,
        storage_note,
        warnings,
    })
}
