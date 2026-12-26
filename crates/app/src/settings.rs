//! Changing preferences. Every number is checked, and every change to a limit is written to the audit log with
//! its old and new value.
use crate::{App, Ctx};
use traddy_domain::*;

fn bad<T>(message: impl Into<String>, hint: impl Into<String>) -> ApiResult<T> {
    Err(ApiError::invalid(message).hint(hint))
}

/// Allowed range of one limit. The ends are wide: they stop typing errors, not decisions.
fn within(name: &str, v: Option<f64>, min: f64, max: f64, unit: &str) -> ApiResult<()> {
    match v {
        Some(x) if !(x.is_finite() && x >= min && x <= max) => {
            bad(format!("\"{name}\" cannot be {x}{unit}."), format!("Enter a number from {min} to {max}{unit}. Nothing was changed."))
        }
        _ => Ok(()),
    }
}

const MICRO: f64 = 1e6;

fn check_limits(app: &App, l: &RiskLimits) -> ApiResult<()> {
    let money = |v: Option<i64>| v.map(|x| x as f64 / MICRO);
    within("Loss on one trade", money(l.max_trade_loss_micros), 0.01, 1e9, " USD")?;
    within("Loss in one day", money(l.max_daily_loss_micros), 0.01, 1e9, " USD")?;
    within("Fall from the highest point", money(l.max_drawdown_micros), 0.01, 1e9, " USD")?;
    within("Size of one position", l.max_position_qty, 0.01, 1e6, "")?;
    within("Leverage", l.max_leverage, 0.1, 1e3, " times")?;
    within("Positions open at once", l.max_open_positions.map(f64::from), 1.0, 1e3, "")?;
    within("Trades in one day", l.max_trades_per_day.map(f64::from), 1.0, 1e4, "")?;
    within("Spread", l.max_spread_ticks.map(|x| x as f64), 1.0, 1e6, " ticks")?;
    within("Slippage", l.max_slippage_ticks.map(|x| x as f64), 0.0, 1e6, " ticks")?;
    within("Age of the last price", l.max_quote_age_ms.map(|x| x as f64 / 1e3), 1.0, 86_400.0, " seconds")?;
    within("Quiet time around news", l.news_blackout_min.map(f64::from), 0.0, 1_440.0, " minutes")?;
    for id in &l.allowed_instruments {
        if app.store.get("instruments", id)?.is_none() {
            return bad(format!("\"{id}\" is not a known instrument, so it cannot be an allowed market."), "Pick markets from the list. Nothing was changed.");
        }
    }
    Ok(())
}

pub(crate) fn check_config(app: &App, c: &SessionConfig) -> ApiResult<()> {
    let b = &c.broker;
    within("Starting balance", Some(c.starting_balance_micros as f64 / MICRO), 1.0, 1e9, " USD")?;
    within("Risk per trade", Some(c.risk_pct), 0.001, 100.0, "%")?;
    within("Fixed spread", b.spread_ticks.map(|x| x as f64), 0.0, 1e6, " ticks")?;
    within("Slippage on fills", Some(b.slippage_ticks as f64), 0.0, 1e6, " ticks")?;
    within("Fill delay", Some(f64::from(b.latency_bars)), 0.0, 1e3, " bars")?;
    within("Share of a bar's volume", b.volume_share, 0.000_001, 1.0, "")?;
    within("Commission factor", Some(b.commission_factor), 0.0, 100.0, "")?;
    for (collection, what, ids) in [
        ("strategies", "strategy", c.strategy_id.as_slice()),
        ("datasets", "dataset", c.companions.as_slice()),
        ("accounts", "account", c.account_id.as_slice()),
    ] {
        for id in ids {
            if app.store.get(collection, id)?.is_none() {
                return Err(ApiError::not_found(what, id).hint("Choose one that exists. Nothing was changed."));
            }
        }
    }
    Ok(())
}

fn show<T: ToString>(v: &Option<T>) -> String {
    v.as_ref().map_or("not set".into(), T::to_string)
}

/// `Loss on one trade changed from 500 USD to 250 USD`, one line per limit that differs.
fn limit_changes(a: &RiskLimits, b: &RiskLimits) -> Vec<String> {
    let usd = |v: Option<i64>| show(&v.map(|x| format!("{} USD", x as f64 / MICRO)));
    let with = |v: Option<String>, unit: &str| show(&v.map(|x| format!("{x} {unit}")));
    let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
    let text = |v: Option<i64>| v.map(|x| x.to_string());
    let rows = |l: &RiskLimits| {
        [
            ("Loss on one trade", usd(l.max_trade_loss_micros)),
            ("Loss in one day", usd(l.max_daily_loss_micros)),
            ("Fall from the highest point", usd(l.max_drawdown_micros)),
            ("Size of one position", show(&l.max_position_qty)),
            ("Leverage", with(l.max_leverage.map(|x| x.to_string()), "times")),
            ("Positions open at once", show(&l.max_open_positions)),
            ("Trades in one day", show(&l.max_trades_per_day)),
            ("Spread", with(text(l.max_spread_ticks), "ticks")),
            ("Slippage", with(text(l.max_slippage_ticks), "ticks")),
            ("Age of the last price", with(l.max_quote_age_ms.map(|x| (x as f64 / 1e3).to_string()), "seconds")),
            ("Quiet time around news", with(l.news_blackout_min.map(|x| x.to_string()), "minutes")),
            ("Allowed markets", list(&l.allowed_instruments)),
        ]
    };
    rows(a).into_iter().zip(rows(b)).filter(|(x, y)| x.1 != y.1).map(|(x, y)| format!("{} changed from {} to {}", x.0, x.1, y.1)).collect()
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default().trim_matches('"').to_string()
}

pub(crate) fn set(app: &mut App, ctx: &Ctx, p: SettingsPatch) -> ApiResult<Settings> {
    let old = app.settings()?;
    let mut new = old.clone();
    let mut changes: Vec<String> = Vec::new();
    if let Some(v) = p.theme.filter(|v| *v != old.theme) {
        changes.push(format!("Theme changed from {} to {}", json(&old.theme), json(&v)));
        new.theme = v;
    }
    if let Some(v) = p.display_zone.map(|z| z.trim().to_string()).filter(|v| *v != old.display_zone) {
        if v.len() > 64 || !v.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c)) {
            return bad(format!("\"{v}\" is not the name of a time zone."), "Use a name such as Europe/Paris, or leave it empty to follow the computer.");
        }
        let word = |z: &str| if z.is_empty() { "the computer's own".to_string() } else { z.to_string() };
        changes.push(format!("Display time zone changed from {} to {}", word(&old.display_zone), word(&v)));
        new.display_zone = v;
    }
    if let Some(v) = p.default_config.filter(|v| *v != old.default_config) {
        check_config(app, &v)?;
        let (a, b) = (&old.default_config, &v);
        let usd = |x: i64| format!("{} USD", x as f64 / MICRO);
        for (name, x, y) in [
            ("Starting balance", usd(a.starting_balance_micros), usd(b.starting_balance_micros)),
            ("Risk per trade", format!("{}%", a.risk_pct), format!("{}%", b.risk_pct)),
            ("Approving proposals without asking", a.auto_paper.to_string(), b.auto_paper.to_string()),
            ("Blind sessions", a.blind.to_string(), b.blind.to_string()),
            ("Default strategy", show(&a.strategy_id), show(&b.strategy_id)),
            ("Default funded account", show(&a.account_id), show(&b.account_id)),
            ("Companion markets", json(&a.companions), json(&b.companions)),
            ("Simulated costs", json(&a.broker), json(&b.broker)),
        ] {
            if x != y {
                changes.push(format!("{name} changed from {x} to {y}"));
            }
        }
        new.default_config = v;
    }
    if let Some(v) = p.chart_profile {
        let v = Some(v).filter(|v| !v.trim().is_empty());
        if v.as_ref().is_some_and(|v| v.len() > 200_000 || serde_json::from_str::<serde_json::Value>(v).is_err()) {
            return bad("The chart colours are not valid JSON, or longer than 200,000 characters.", "Export the chart settings again and import that file.");
        }
        if v != old.chart_profile {
            changes.push(if v.is_some() { "Chart colours were replaced".into() } else { "Chart colours went back to the built-in ones".into() });
            new.chart_profile = v;
        }
    }
    if let Some(v) = p.reviewer_name.map(|n| n.trim().to_string()).filter(|v| *v != old.reviewer_name) {
        if v.chars().count() > 80 || v.chars().any(char::is_control) {
            return bad("The reviewer name must be one line of at most 80 characters.", "A short name or initials are enough.");
        }
        // The name itself is personal and stays out of the log.
        changes.push("The reviewer name was changed".into());
        new.reviewer_name = v;
    }
    if let Some(v) = p.tour_done {
        new.tour_done = v;
    }
    let mut limits = Vec::new();
    if let Some(mut v) = p.limits {
        v.allowed_instruments.sort();
        v.allowed_instruments.dedup();
        v.updated_at = old.limits.updated_at;
        limits = limit_changes(&old.limits, &v);
        if !limits.is_empty() {
            check_limits(app, &v)?;
            v.updated_at = Some(ctx.now);
            new.limits = v;
        }
    }
    if new == old {
        return Ok(old);
    }
    app.save("settings", "main", &new)?;
    app.cache.settings = Some(new.clone());
    // The engine takes its news window from the limits.
    app.cache.signals = None;
    if !limits.is_empty() {
        app.audit(ctx, "risk", "limits", format!("{}.", limits.join(". ")), Some(json(&new.limits)))?;
    }
    if !changes.is_empty() {
        app.audit(ctx, "system", "settings", format!("{}.", changes.join(". ")), None)?;
    }
    Ok(new)
}
