//! The forward ledger: alerts from charts elsewhere, written down with what they would have cost. Nothing here can
//! reach a paper session, let alone a broker.
use crate::{App, Ctx};
use serde_json::Value;
use traddy_domain::*;

const LARGEST: usize = 16 * 1024;
const SHOWN: usize = 200;

/// Where the secret lies in `state`. It stays out of backups.
pub(crate) const SECRET: &str = "forward_secret";

fn secret(app: &App) -> ApiResult<Option<String>> {
    app.load("state", SECRET)
}

/// The host draws the new one. Worked out from the time and the log, anyone shown the log could work it out again.
fn renew(app: &mut App) -> ApiResult<Option<String>> {
    let new = app.services.random_key();
    if let Some(new) = &new {
        app.save("state", SECRET, new)?;
    }
    Ok(new)
}

pub(crate) fn rotate(app: &mut App) -> ApiResult<()> {
    renew(app)?.map(drop).ok_or_else(|| {
        ApiError::unavailable("Alerts can only arrive at the Traddy server on your own computer.").hint("Start the server and open Traddy there.")
    })
}

/// Compares digests of the same length without stopping at the first difference, so timing tells nothing.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (sha256(a.as_bytes()), sha256(b.as_bytes()));
    a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub(crate) fn ingest(app: &mut App, ctx: &Ctx, given: &str, body: &str) -> ApiResult<ForwardAlert> {
    let known = secret(app)?.is_some_and(|s| same(&s, given));
    if !known {
        return Err(ApiError::refused("The alert was refused, because its secret is not the current one.").hint("Copy the address again from the forward page."));
    }
    let id = app.new_id("alert")?;
    let mut a = ForwardAlert {
        id: id.clone(),
        event_id: String::new(),
        strategy_id: String::new(),
        strategy_hash: String::new(),
        instrument_id: String::new(),
        direction: Direction::Long,
        bar_time: 0,
        arrived_at: ctx.now,
        latency_ms: 0,
        price: 0.0,
        stop: None,
        target: None,
        status: "malformed".into(),
        reason: String::new(),
        hypothetical_fill: None,
    };
    match fill_in(&mut a, body) {
        Err(why) => a.reason = why,
        Ok(()) => judge(app, ctx, &mut a)?,
    }
    app.save("forward", &id, &a)?;
    Ok(a)
}

/// Reads the message. An error is a sentence about the first thing that is wrong.
fn fill_in(a: &mut ForwardAlert, body: &str) -> Result<(), String> {
    if body.len() > LARGEST {
        return Err("The message is longer than an alert can be.".into());
    }
    let v: Value = serde_json::from_str(body).map_err(|_| "The message is not valid JSON.".to_string())?;
    let text = |k: &str| match v.get(k).and_then(Value::as_str).map(str::trim) {
        Some(s) if !s.is_empty() && s.chars().count() <= 200 && !s.chars().any(char::is_control) => Ok(s.to_string()),
        _ => Err(format!("The field \"{k}\" is missing or not usable.")),
    };
    // Alert tools often send numbers as text.
    let number = |k: &str| v.get(k).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok())).filter(|x| x.is_finite());
    let price = |k: &str| number(k).filter(|p| *p > 0.0 && *p < 1e12);
    a.event_id = text("event_id")?;
    a.strategy_id = text("strategy_id")?;
    a.strategy_hash = text("strategy_hash")?;
    a.instrument_id = text("instrument")?;
    a.direction = match text("direction")?.to_lowercase().as_str() {
        "long" | "buy" => Direction::Long,
        "short" | "sell" => Direction::Short,
        _ => return Err("The direction must be long or short.".into()),
    };
    let time = v.get("bar_time").and_then(|x| x.as_i64().or_else(|| instant(x.as_str()?)));
    a.bar_time = time.filter(|t| (1_000_000_000_000..10_000_000_000_000).contains(t)).ok_or("The bar time is not an instant in milliseconds.")?;
    a.price = price("price").ok_or("The price is missing or not above zero.")?;
    // Zero stands for "none" in the exported scripts.
    (a.stop, a.target) = (price("stop"), price("target"));
    let sign = a.direction.sign() as f64;
    if a.stop.is_some_and(|s| (a.price - s) * sign <= 0.0) || a.target.is_some_and(|t| (t - a.price) * sign <= 0.0) {
        return Err("The stop or the target is on the wrong side of the price.".into());
    }
    Ok(())
}

/// Milliseconds as text, or a time like 2026-03-09T13:30:00Z.
fn instant(s: &str) -> Option<Ms> {
    let s = s.trim();
    if let Ok(ms) = s.parse::<i64>() {
        return Some(ms);
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<u32>().ok();
    let (y, m, d, hh, mm, ss) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let fine = s.ends_with('Z') && s.get(10..11) == Some("T") && (1..=12).contains(&m) && (1..=31).contains(&d) && hh < 24 && mm < 60 && ss < 60;
    fine.then(|| utc(y as i32, m, d, hh, mm) + ss as Ms * SECOND)
}

fn judge(app: &mut App, ctx: &Ctx, a: &mut ForwardAlert) -> ApiResult<()> {
    let mut say = |status: &str, reason: String| {
        a.status = status.into();
        a.reason = reason;
    };
    let versions: Vec<StrategySpec> = app.all("strategy_versions")?;
    let Some(spec) = versions.iter().find(|s| s.hash == a.strategy_hash && s.id == a.strategy_id) else {
        say("rejected", "No saved strategy has this id and hash. Export the script again after changing a strategy.".into());
        return Ok(());
    };
    let Some(i) = app.instruments()?.into_iter().find(|i| i.id.eq_ignore_ascii_case(&a.instrument_id)) else {
        say("rejected", "This instrument is not known here.".into());
        return Ok(());
    };
    // Age counts from the close of the bar, the first moment the signal could exist.
    let latency = ctx.now - (a.bar_time + spec.base_tf.ms());
    let key = hash_json(&(&a.strategy_id, &a.event_id));
    let first: Option<String> = app.load("forward_keys", &key)?;
    let oldest = (2 * spec.base_tf.ms()).max(10 * MINUTE);
    if let Some(first) = &first {
        say("duplicate", format!("The same event already arrived as {first}."));
    } else if latency < -spec.base_tf.ms() - MINUTE {
        say("malformed", "The bar time lies in the future.".into());
    } else if latency > oldest {
        say("stale", format!("The alert arrived {} minutes after its bar closed, too late to act on.", latency / MINUTE));
    } else {
        say("accepted", "Written to the ledger. Nothing was ordered.".into());
        let half = i.typical_spread_ticks as f64 * i.tick_size / 2.0 * a.direction.sign() as f64;
        let k = 10f64.powi(i.price_decimals as i32 + 1);
        a.hypothetical_fill = Some(((a.price + half) * k).round() / k);
    }
    a.instrument_id = i.id;
    a.latency_ms = latency;
    if first.is_none() && a.status != "malformed" {
        app.save("forward_keys", &key, &a.id)?;
    }
    Ok(())
}

pub(crate) fn report(app: &mut App) -> ApiResult<ForwardReport> {
    let secret = match secret(app)? {
        None => renew(app)?,
        s => s,
    };
    let endpoint = secret.and_then(|s| app.services.alert_endpoint(&s));
    let mut alerts: Vec<ForwardAlert> = app.all("forward")?;
    let count = |s: &str| alerts.iter().filter(|a| a.status == s).count() as u32;
    let (accepted, duplicate, stale, malformed, rejected) = (count("accepted"), count("duplicate"), count("stale"), count("malformed"), count("rejected"));
    let mut late: Vec<i64> = alerts.iter().filter(|a| a.status == "accepted" || a.status == "stale").map(|a| a.latency_ms).collect();
    late.sort_unstable();
    let at = |p: f64| late.get(((late.len() as f64 * p).ceil() as usize).saturating_sub(1)).map(|x| *x as f64);
    let (latency_p50_ms, latency_p95_ms, latency_p99_ms) = (at(0.50), at(0.95), at(0.99));
    alerts.sort_by(|a, b| b.arrived_at.cmp(&a.arrived_at).then_with(|| b.id.cmp(&a.id)));
    alerts.truncate(SHOWN);
    Ok(ForwardReport { endpoint, template: template(), alerts, accepted, duplicate, stale, malformed, rejected, latency_p50_ms, latency_p95_ms, latency_p99_ms })
}

/// The message to paste into an alert. The placeholders in braces are filled in by TradingView.
fn template() -> String {
    r#"{
  "event_id": "{{ticker}}-{{time}}-long",
  "strategy_id": "ID OF YOUR STRATEGY",
  "strategy_hash": "HASH OF YOUR STRATEGY",
  "instrument": "ID OF THE INSTRUMENT",
  "direction": "long",
  "bar_time": "{{time}}",
  "price": {{close}},
  "stop": 0,
  "target": 0
}"#
    .into()
}
