//! The gate every new entry passes. One check per rule, always all of them, so the trader sees every problem at
//! once. Only `Pass` on every check allows an order; a limit nobody set is `Missing` and refuses.
use crate::RiskInput;
use crate::exposure::{MAX_STEPS, account_with_pending, day_loss, drawdown, leverage, move_micros, notional, ticks, usable};
use CheckStatus::{Fail, Missing, Pass};
use traddy_domain::*;

struct Found {
    status: CheckStatus,
    value: Option<f64>,
    limit: Option<f64>,
    unit: &'static str,
    message: String,
}

fn say(status: CheckStatus, message: impl Into<String>) -> Found {
    Found { status, value: None, limit: None, unit: "", message: message.into() }
}

fn dollars(micros: i64) -> String {
    format!("{:.2}", micros as f64 / 1e6)
}

fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `value` against a limit in micros. `what` starts the sentence.
fn money_check(what: &str, value: Option<i64>, limit: Option<i64>, unknown: &str) -> Found {
    let mut f = match (value, limit) {
        (_, None) => say(Missing, format!("No limit is set for: {}. Set one before trading.", what.to_lowercase().trim_end_matches(','))),
        (None, _) => say(Fail, unknown),
        (Some(v), Some(l)) if v > l => say(Fail, format!("{what} would be {}, above the limit of {}.", dollars(v), dollars(l))),
        (Some(v), Some(l)) => say(Pass, format!("{what} would be {}, within the limit of {}.", dollars(v), dollars(l))),
    };
    (f.value, f.limit, f.unit) = (value.map(|v| v as f64), limit.map(|v| v as f64), "micros");
    f
}

/// Any other number against a limit.
fn number_check(what: &str, value: Option<f64>, limit: Option<f64>, unit: &'static str, word: &str) -> Found {
    let (value, limit) = (value.filter(|v| v.is_finite()), limit.filter(|l| l.is_finite()));
    // Compared exactly, shown with four decimals.
    let show = |x: f64| format!("{}{word}", (x * 1e4).round() / 1e4);
    let mut f = match (value, limit) {
        (_, None) => say(Missing, format!("No limit is set for: {}. Set one before trading.", what.to_lowercase())),
        (None, _) => say(Missing, format!("{what} is not known, so it cannot be checked.")),
        (Some(v), _) if v < 0.0 => say(Fail, format!("{what} is {}, which cannot be right.", show(v))),
        (Some(v), Some(l)) if v > l => say(Fail, format!("{what} is {}, above the limit of {}.", show(v), show(l))),
        (Some(v), Some(l)) => say(Pass, format!("{what} is {}, within the limit of {}.", show(v), show(l))),
    };
    (f.value, f.limit, f.unit) = (value, limit, unit);
    f
}

/// Runs every check, always, so the trader sees all problems at once. A missing limit fails.
pub fn evaluate(input: &RiskInput) -> RiskDecision {
    let (i, l, o) = (input.instrument, input.limits, input.order);
    let dir = o.side.direction();
    let ok = usable(i);
    // A limit or stop order enters at its own price, whatever the caller expects.
    let price = if o.kind == OrderType::Market { input.ref_price } else { o.price };
    let entry = price.filter(|_| ok).and_then(|p| ticks(i, p));
    let stop = o.stop_loss.filter(|_| ok).and_then(|p| ticks(i, p));
    let raw = o.qty / i.qty_step;
    let steps = (ok && raw.is_finite() && (0.5..=MAX_STEPS as f64).contains(&raw) && (raw - raw.round()).abs() < 1e-4).then(|| raw.round() as i64);
    let good_stop = entry.zip(stop).filter(|(e, s)| dir.sign() * (e - s) > 0);
    let trade = good_stop.zip(steps).map(|((e, s), n)| move_micros(i, e, s, n).saturating_add(input.est_cost_micros.max(0)));
    // Waiting entries may all fill, so they count as if they had.
    let account = if ok { with_waiting(input) } else { None };
    let bounded = input.positions.iter().all(|p| p.stop_loss.is_some());
    let staked = trade.zip(account.as_ref()).filter(|_| bounded);
    let waiting = input.open_entry_orders.iter().filter(|w| w.role == OrderRole::Entry && w.state.is_open() && w.position_id.is_none()).count() as u32;
    let unbounded = "The possible loss has no known bound, because this order, a position or a waiting order has no usable stop, size or price.";

    let leverage_now = entry.zip(steps).zip(account.as_ref()).and_then(|((e, n), a)| leverage(a, notional(i, e, n)));
    let lever = if l.max_leverage.is_some() && account.is_some() && input.account.equity_micros <= 0 {
        say(Fail, "The account has no equity left, so it cannot carry any position.")
    } else {
        number_check("Total position value against equity", leverage_now, l.max_leverage, "ratio", " times")
    };
    let open = (input.positions.len() as u32).saturating_add(waiting).saturating_add(1);
    let today = input.account.trades_today.saturating_add(waiting).saturating_add(1);

    let found: Vec<(&str, &str, Found)> = vec![
        ("kill", "Kill switch", kill(input.kill)),
        ("breaker", "Circuit breaker", breaker(input.breaker, input.now)),
        ("instrument", "Instrument", instrument(i, &l.allowed_instruments)),
        ("spec", "Instrument specification", spec(i, ok)),
        ("feed", "Price feed", feed(input.feed)),
        ("quote_age", "Age of the last price", number_check("The age of the last price", input.quote_age_ms.map(|x| x as f64), l.max_quote_age_ms.map(|x| x as f64), "ms", " ms")),
        ("stop", "Protective stop", stop_side(i, dir, o.stop_loss, entry, stop)),
        ("trade_loss", "Loss on this trade", money_check("The loss at the stop, costs included,", trade, l.max_trade_loss_micros, unbounded)),
        ("size", "Position size", size(i, o.qty, steps, l.max_position_qty)),
        ("daily_loss", "Loss today", money_check("Today's loss with every stop hit", staked.map(|(t, a)| day_loss(a, t)), l.max_daily_loss_micros, unbounded)),
        ("drawdown", "Drawdown", money_check("The drawdown with every stop hit", staked.map(|(t, a)| drawdown(a, t)), l.max_drawdown_micros, unbounded)),
        ("leverage", "Leverage", lever),
        ("positions", "Open positions", number_check("The number of open positions with this one", Some(open as f64), l.max_open_positions.map(f64::from), "count", "")),
        ("trades_day", "Trades today", number_check("The number of trades today with this one", Some(today as f64), l.max_trades_per_day.map(f64::from), "count", "")),
        ("spread", "Spread", number_check("The spread", input.spread_ticks.map(|x| x as f64), l.max_spread_ticks.map(|x| x as f64), "ticks", " ticks")),
        ("slippage", "Slippage", number_check("The expected slippage", Some(input.slippage_ticks as f64), l.max_slippage_ticks.map(|x| x as f64), "ticks", " ticks")),
        ("news", "News", news(input.minutes_to_news, l.news_blackout_min)),
        ("reconcile", "Reconciliation", if input.reconciliation_ok { say(Pass, "The fills, the positions and the cash agree.") } else { say(Fail, "The fills, the positions and the cash do not agree. No new order goes out until they do.") }),
        ("policy", "Funded account", policy(input, trade)),
    ];
    let checks: Vec<RiskCheck> = found
        .into_iter()
        .map(|(id, label, f)| RiskCheck { id: id.into(), label: label.into(), status: f.status, value: f.value, limit: f.limit, unit: f.unit.into(), message: f.message })
        .collect();
    RiskDecision {
        allowed: checks.iter().all(|c| c.status == Pass),
        at: input.now,
        reasons: checks.iter().filter(|c| c.status != Pass).map(|c| c.message.clone()).collect(),
        checks,
        risk_micros: trade,
        est_cost_micros: Some(input.est_cost_micros),
        limits_hash: hash_json(l),
    }
}

/// The account with every waiting entry filled, at the costs the order itself is judged by.
fn with_waiting(input: &RiskInput) -> Option<AccountState> {
    let cost = input.spread_ticks.unwrap_or(0).max(0) + 2 * input.slippage_ticks.max(0);
    account_with_pending(input.instrument, input.account, input.open_entry_orders, input.ref_price, cost)
}

fn kill(k: &KillSwitch) -> Found {
    if !k.engaged {
        return say(Pass, "The kill switch is off.");
    }
    say(Fail, format!("The kill switch is on: {}.", k.reason.as_deref().unwrap_or("no reason given").trim_end_matches('.')))
}

fn breaker(b: &CircuitBreaker, now: Ms) -> Found {
    if !b.tripped || b.until.is_some_and(|u| now >= u) {
        return say(Pass, "The circuit breaker has not tripped.");
    }
    let until = b.until.map_or("it is reset".into(), |u| format!("{} UTC", iso_minute(u)));
    say(Fail, format!("Trading is paused until {until}: {}.", b.reason.as_deref().unwrap_or("no reason given").trim_end_matches('.')))
}

fn instrument(i: &Instrument, allowed: &[String]) -> Found {
    if allowed.is_empty() {
        return say(Missing, "No instrument is allowed yet. Choose the ones you trade in the limits.");
    }
    if allowed.contains(&i.id) {
        return say(Pass, format!("{} is on the list of allowed instruments.", i.id));
    }
    let same = |a: &String| a.eq_ignore_ascii_case(&i.symbol) || a.eq_ignore_ascii_case(&i.underlying) || i.aliases.iter().any(|x| x.eq_ignore_ascii_case(a));
    match allowed.iter().find(|a| same(a)) {
        Some(a) => say(Fail, format!("The list allows \"{a}\", which can mean more than one instrument. Allow {} by its exact id.", i.id)),
        None => say(Fail, format!("{} is not on the list of {}.", i.id, count(allowed.len() as u32, "allowed instrument", "allowed instruments"))),
    }
}

fn spec(i: &Instrument, ok: bool) -> Found {
    if !ok {
        return say(Fail, format!("The specification of {} is incomplete, so no risk can be calculated.", i.id));
    }
    match i.verified_at {
        Some(t) => say(Pass, format!("The specification was confirmed on {}.", iso_date(trading_date(t)))),
        None => say(Pass, format!("Warning: nobody has confirmed that one tick of {} for {} {} is worth {} {} at your broker.", i.id, i.qty_step, i.qty_label, dollars(i.tick_value_micros), i.quote_ccy)),
    }
}

fn feed(f: FeedStatus) -> Found {
    match f {
        FeedStatus::Fresh => say(Pass, "The price feed is up to date."),
        FeedStatus::Stale => say(Fail, "The price feed is stale."),
        FeedStatus::Gap => say(Fail, "The price feed has a gap."),
        FeedStatus::Unknown => say(Missing, "The state of the price feed is not known."),
    }
}

fn stop_side(i: &Instrument, dir: Direction, given: Option<f64>, entry: Option<i64>, stop: Option<i64>) -> Found {
    let Some(raw) = given else { return say(Fail, "The order has no protective stop.") };
    let Some(s) = stop else { return say(Fail, format!("The stop {raw} is not a usable price.")) };
    let Some(e) = entry else { return say(Missing, "The entry price is not known, so the side of the stop cannot be checked.") };
    let distance = dir.sign() * (e - s);
    let mut f = if distance > 0 {
        say(Pass, format!("The stop is {distance} ticks away from the entry at {}.", i.to_price(e)))
    } else {
        let (word, side) = if dir == Direction::Long { ("buy", "below") } else { ("sell", "above") };
        say(Fail, format!("The stop {} must be {side} the entry {} for a {word}.", i.to_price(s), i.to_price(e)))
    };
    (f.value, f.unit) = (Some(distance as f64), "ticks");
    f
}

fn size(i: &Instrument, qty: f64, steps: Option<i64>, limit: Option<f64>) -> Found {
    let slack = i.qty_step * 1e-6; // binary noise only
    let mut f = if steps.is_none() {
        say(Fail, format!("The size {qty} is not a positive number of steps of {} {}.", i.qty_step, i.qty_label))
    } else if qty < i.min_qty - slack || qty > i.max_qty + slack {
        say(Fail, format!("The size {qty} is outside {} to {} {}, which is all this instrument allows.", i.min_qty, i.max_qty, i.qty_label))
    } else {
        match limit.filter(|x| x.is_finite()) {
            Some(m) if qty > m + slack => say(Fail, format!("The size {qty} {} is above the limit of {m}.", i.qty_label)),
            Some(m) => say(Pass, format!("The size {qty} {} is within the limit of {m}.", i.qty_label)),
            None => say(Missing, "No limit is set for the position size. Set one before trading."),
        }
    };
    if limit.is_none() {
        f.status = Missing;
    }
    (f.value, f.limit, f.unit) = (Some(qty).filter(|q| q.is_finite()), limit.filter(|q| q.is_finite()), "qty");
    f
}

fn news(minutes: Option<i32>, limit: Option<u32>) -> Found {
    let distance = minutes.map(|m| m.unsigned_abs());
    let mut f = match (limit, minutes, distance) {
        (None, ..) => say(Missing, "No news window is set. Enter 0 to trade through news on purpose."),
        (Some(0), ..) => say(Pass, "The news window is turned off on purpose."),
        (Some(w), Some(m), Some(d)) if d <= w => {
            let when = if m >= 0 { format!("is in {}", count(d, "minute", "minutes")) } else { format!("was {} ago", count(d, "minute", "minutes")) };
            say(Fail, format!("A high-impact release {when}, inside the window of {}.", count(w, "minute", "minutes")))
        }
        (Some(w), Some(_), Some(d)) => say(Pass, format!("The nearest high-impact release is {} away, outside the window of {w}.", count(d, "minute", "minutes"))),
        _ => say(Pass, "No high-impact release is known within a day. Without a calendar for today this proves nothing."),
    };
    (f.value, f.limit, f.unit) = (distance.map(f64::from), limit.map(f64::from), "minutes");
    f
}

/// The firm's own rules. What the trader left empty is unknown, and unknown refuses.
fn policy(input: &RiskInput, trade: Option<i64>) -> Found {
    let Some(s) = input.policy else { return say(Pass, "No funded account is in use.") };
    let (p, mut wrong, mut unknown) = (&s.policy, Vec::new(), Vec::new());
    if s.policy_status != PolicyStatus::Verified {
        wrong.push(format!("the rules of {} are not confirmed or out of date", p.firm));
    }
    // A broken loss limit ends an account at the firm. Other breaches are reported but do not end it.
    if let Some(b) = s.breaches.iter().find(|b| b.rule == "daily_loss" || b.rule == "max_loss") {
        wrong.push(format!("the account already broke a loss limit ({}: {})", b.rule, b.detail.trim_end_matches('.')));
    }
    // What is left counts closed trades only, and open risk starts at the present price, so the loss the open
    // positions already show lies between the two.
    let floating = input.positions.iter().fold(0i64, |n, x| n.saturating_add(x.realized_micros).saturating_add(x.unrealized_micros)).saturating_neg().max(0);
    // What is open now and waiting now can be lost on top of this trade, on the firm's count as well.
    let staked = with_waiting(input)
        .filter(|_| input.positions.iter().all(|x| x.stop_loss.is_some()))
        .zip(trade)
        .map(|(a, t)| a.open_risk_micros.max(0).saturating_add(floating).saturating_add(t));
    for (name, limit, left) in [("daily loss", p.daily_loss_micros, s.daily.left_micros), ("total loss", p.max_loss_micros, s.total.left_micros)] {
        match (limit, left, staked) {
            // 0 was entered on purpose: this firm has no daily limit. An overall one always exists.
            (Some(0), ..) if name == "daily loss" => {}
            (None, ..) | (_, None, _) => unknown.push(format!("the {name} limit")),
            (_, Some(left), Some(t)) if t > left => wrong.push(format!("{} could be lost but only {} of the {name} limit is left", dollars(t), dollars(left))),
            (_, Some(_), None) => wrong.push(format!("the possible loss cannot be compared with the {name} limit")),
            _ => {}
        }
    }
    match p.max_qty {
        None => unknown.push("the largest size".into()),
        // 0 was entered on purpose: this firm does not limit the size.
        Some(0.0) => {}
        Some(m) => {
            let held = |q: f64| if q.is_finite() { q } else { f64::INFINITY };
            let waiting: f64 = input.open_entry_orders.iter().filter(|o| o.role == OrderRole::Entry && o.state.is_open()).map(|o| o.qty - o.filled_qty).sum();
            let total = held(input.order.qty) + input.positions.iter().map(|x| x.qty).sum::<f64>() + waiting;
            if !m.is_finite() || total > m + input.instrument.qty_step * 1e-3 {
                wrong.push(format!("the size would be {total:.4} in all and the firm allows {m}"));
            }
        }
    }
    match (p.news_window_min, input.minutes_to_news) {
        (None, _) => unknown.push("the news rule".into()),
        (Some(w), Some(m)) if w > 0 && m.unsigned_abs() <= w => wrong.push(format!("the firm forbids trading within {w} minutes of news")),
        _ => {}
    }
    // The other capabilities (automation, copying, holding overnight) are about how an order is made or kept, which
    // the gate cannot see; the caller has to ask them where they apply.
    match s.capabilities.iter().find(|c| c.name == "paper_trading") {
        Some(c) if c.allowed => {}
        Some(c) => wrong.push(format!("paper trading for it is switched off ({})", c.reason.trim_end_matches('.'))),
        None => unknown.push("whether it may be traded on paper".into()),
    }
    if !wrong.is_empty() {
        wrong.extend(unknown.iter().map(|u| format!("{u} is not filled in")));
        return say(Fail, format!("The funded account refuses this order: {}.", wrong.join("; ")));
    }
    if !unknown.is_empty() {
        return say(Missing, format!("The funded account has rules nobody filled in: {}.", unknown.join(", ")));
    }
    say(Pass, format!("The order fits the rules of {} {}.", p.firm, p.program))
}
