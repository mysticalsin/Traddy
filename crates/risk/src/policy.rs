//! Funded-account rules as the trader entered them. Unknown rules disable what depends on them.
//!
//! One `Walk` applies the rules trade by trade. The status page and the simulator both use it, so a simulated
//! pass means exactly what a real one would.
use traddy_domain::*;
use traddy_stats::share_ci;

/// Warn from this share of a limit, in percent.
const WARN_PCT: i64 = 70;
const MIN_TRADES: usize = 20;

fn usd(micros: i64) -> String {
    let cents = (micros as i128).abs() / 10_000;
    format!("{}${}.{:02}", if micros < 0 { "-" } else { "" }, cents / 100, cents % 100)
}

/// Named firms with their official pages and no numbers. The trader fills in and signs the rest.
pub fn starters(now: Ms) -> Vec<FirmPolicy> {
    let blank = |id: &str, firm: &str, url: &str| FirmPolicy {
        id: id.into(),
        firm: firm.into(),
        program: String::new(),
        stage: String::new(),
        terminal: String::new(),
        policy_url: url.into(),
        verified_at: None,
        verified_by: None,
        stale_after_days: 30,
        account_size_micros: None,
        daily_loss_micros: None,
        max_loss_micros: None,
        drawdown_kind: None,
        trail_stops_at_start: None,
        profit_target_micros: None,
        min_days: None,
        consistency_pct: None,
        max_qty: None,
        news_window_min: None,
        overnight: Permission::Unknown,
        weekend: Permission::Unknown,
        automation: Permission::Unknown,
        remote_orders: Permission::Unknown,
        copy_trading: Permission::Unknown,
        reset_zone: Zone::Utc,
        reset_min: 0,
        restrictions: vec![],
        notes: "Nothing here has been checked. Copy every rule, including the reset time, from the firm's own page and your agreement.".into(),
        updated_at: now,
        version: None,
    };
    let mut topstep = blank("topstep", "Topstep", "https://www.topstep.com");
    topstep.automation = Permission::LocalOnly;
    topstep.remote_orders = Permission::Forbidden;
    topstep.restrictions = vec![
        "Topstep's public help page on API access says orders through the API must come from the trader's own device.".into(),
        "It does not allow a remote server to place, change, cancel or relay orders.".into(),
        "It does not offer API orders on live funded accounts.".into(),
        "Confirm all of this against your current agreement before relying on it.".into(),
    ];
    vec![
        topstep,
        blank("ftmo", "FTMO", "https://ftmo.com"),
        blank("the5ers", "The5ers", "https://the5ers.com"),
        blank("fundednext", "FundedNext", "https://fundednext.com"),
        blank("apex", "Apex Trader Funding", "https://apextraderfunding.com"),
    ]
}

pub fn policy_status(policy: &FirmPolicy, now: Ms) -> (PolicyStatus, String) {
    let Some(at) = policy.verified_at else {
        return (PolicyStatus::Unverified, "Nobody has checked these rules against the firm's page yet, so only watching is allowed.".into());
    };
    let day = iso_date(civil_from_days(at.div_euclid(DAY)));
    if at > now {
        return (PolicyStatus::Unverified, format!("The check is dated {day}, which is in the future. Check the rules again."));
    }
    let days = now.saturating_sub(at) / DAY;
    if now.saturating_sub(at) > policy.stale_after_days as i64 * DAY {
        return (
            PolicyStatus::Stale,
            format!("The rules were last checked on {day}, {days} days ago. The limit is {} days, so only watching is allowed until you check again.", policy.stale_after_days),
        );
    }
    (PolicyStatus::Verified, format!("Checked on {day}. Check again within {} days.", policy.stale_after_days as i64 - days))
}

/// A limit counts only when it is a positive amount.
fn limit(x: Option<i64>) -> Option<i64> {
    x.filter(|v| *v > 0)
}

/// Number of the policy's trading day. It changes at the reset time on the policy's own clock, so it follows
/// daylight saving there and nowhere else.
fn day_of(policy: &FirmPolicy, t: Ms) -> i64 {
    (policy.reset_zone.to_local(t) - (policy.reset_min % 1440) as i64 * MINUTE).div_euclid(DAY)
}

fn day_start(policy: &FirmPolicy, day: i64) -> Ms {
    policy.reset_zone.from_local(day.saturating_mul(DAY) + (policy.reset_min % 1440) as i64 * MINUTE)
}

/// Best and worst open profit of a trade in money, when it was recorded. The journal keeps it in R.
fn excursions(t: &Trade) -> Option<(i64, i64)> {
    let risk = t.risk_micros.filter(|r| *r > 0)? as f64;
    let ok = |x: f64| x.is_finite().then_some((x * risk) as i64);
    // Sources write the worst point with or without a minus sign.
    Some((ok(t.mfe_r?)?.max(0), -ok(t.mae_r?.abs())?))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Daily { lost: i64 },
    Total { equity: i64, floor: i64 },
}

/// Balance, day and floor after each trade.
#[derive(Debug, Clone)]
struct Walk<'a> {
    policy: &'a FirmPolicy,
    start: i64,
    balance: i64,
    day_open: i64,
    peak: i64,
    floor: Option<i64>,
    best_day: i64,
    days: u32,
    /// Set when a trade's recorded low could have touched the floor but the order of events is unknown.
    maybe_touched: bool,
}

impl<'a> Walk<'a> {
    fn new(policy: &'a FirmPolicy, start: i64) -> Self {
        let mut w = Walk { policy, start, balance: start, day_open: start, peak: start, floor: None, best_day: 0, days: 0, maybe_touched: false };
        w.raise_floor(start);
        w
    }

    /// Moves the floor for a new high. A static floor never moves; no floor ever falls.
    fn raise_floor(&mut self, high: i64) {
        let (Some(max), Some(kind)) = (limit(self.policy.max_loss_micros), self.policy.drawdown_kind) else { return };
        self.peak = self.peak.max(high);
        let mut floor = if kind == DrawdownKind::Static { self.start } else { self.peak }.saturating_sub(max);
        if self.policy.trail_stops_at_start == Some(true) {
            floor = floor.min(self.start);
        }
        self.floor = Some(self.floor.map_or(floor, |f| f.max(floor)));
    }

    /// Ends the trading day: the end-of-day floor looks at this balance and at no other.
    fn close_day(&mut self) {
        if self.policy.drawdown_kind == Some(DrawdownKind::TrailingEndOfDay) {
            self.raise_floor(self.balance);
        }
        self.day_open = self.balance;
    }

    fn day_loss(&self) -> i64 {
        self.day_open.saturating_sub(self.balance).max(0)
    }

    fn trade(&mut self, t: &Trade, first_of_day: bool) -> Option<Hit> {
        self.days += u32::from(first_of_day);
        let before = self.balance;
        let intraday = self.policy.drawdown_kind == Some(DrawdownKind::TrailingIntraday);
        let mut touched = None;
        self.maybe_touched = false;
        if let Some((up, down)) = excursions(t).filter(|_| intraday) {
            // The floor at the open is the lowest it can have been when the trade was at its worst. Touching
            // that one is certain; touching the one raised by this trade's own high is only possible.
            let low = before.saturating_add(down);
            touched = self.floor.filter(|f| low <= *f).map(|floor| Hit::Total { equity: low, floor });
            self.raise_floor(before.saturating_add(up));
            self.maybe_touched = touched.is_none() && self.floor.is_some_and(|f| low <= f);
        }
        self.balance = before.saturating_add(t.net_micros);
        if intraday {
            self.raise_floor(self.balance);
        }
        self.best_day = self.best_day.max(self.balance.saturating_sub(self.day_open));
        if touched.is_some() {
            return touched;
        }
        let daily = limit(self.policy.daily_loss_micros).filter(|l| self.day_loss() >= *l);
        let total = self.floor.filter(|f| self.balance <= *f);
        match (daily, total) {
            // One loss through both lines met the higher one first.
            (Some(l), Some(f)) if self.day_open.saturating_sub(l) < f => Some(Hit::Total { equity: self.balance, floor: f }),
            (Some(_), _) => Some(Hit::Daily { lost: self.day_loss() }),
            (None, Some(f)) => Some(Hit::Total { equity: self.balance, floor: f }),
            _ => None,
        }
    }

    fn profit(&self) -> i64 {
        self.balance.saturating_sub(self.start)
    }

    fn best_share(&self) -> Option<f64> {
        (self.profit() > 0).then(|| self.best_day as f64 / self.profit() as f64 * 100.0)
    }

    fn consistent(&self) -> Option<bool> {
        self.policy.consistency_pct.filter(|p| p.is_finite() && *p > 0.0).zip(self.best_share()).map(|(max, s)| s <= max + 1e-9)
    }

    fn passed(&self) -> bool {
        limit(self.policy.profit_target_micros).is_some_and(|t| self.profit() >= t)
            && self.days >= self.policy.min_days.unwrap_or(0)
            && self.consistent() != Some(false)
    }
}

fn headroom(used: i64, max: Option<i64>) -> Headroom {
    Headroom {
        used_micros: used,
        limit_micros: max,
        left_micros: max.map(|m| m.saturating_sub(used).max(0)),
        used_pct: max.map(|m| used as f64 / m as f64 * 100.0),
    }
}

/// True when the position was open across Friday 17:00 New York, when the trading week ends.
fn over_weekend(from: Ms, to: Ms) -> bool {
    let local = Zone::NewYork.to_local(from);
    let day = local.div_euclid(DAY);
    let mut friday = day + (5 - weekday(day) as i64).rem_euclid(7);
    if Zone::NewYork.from_local(friday * DAY + 17 * HOUR) <= from {
        friday += 7;
    }
    Zone::NewYork.from_local(friday * DAY + 17 * HOUR) < to
}

/// Walks the trades in order and applies the policy, including the trailing floor.
///
/// Trades that carry another account's id, started before the account or closed after `now` are ignored.
pub fn account_status(account: &FundedAccount, policy: &FirmPolicy, trades: &[Trade], news: &NewsIndex, now: Ms) -> AccountStatus {
    let mut mine: Vec<&Trade> = trades
        .iter()
        .filter(|t| t.account_id.as_ref().is_none_or(|id| *id == account.id))
        .filter(|t| t.entry_at >= account.started_at && t.exit_at <= now)
        .collect();
    mine.sort_by(|a, b| (a.exit_at, a.entry_at, &a.id).cmp(&(b.exit_at, b.entry_at, &b.id)));

    let mut w = Walk::new(policy, account.starting_balance_micros);
    let mut breaches: Vec<Breach> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut series = vec![FloorPoint { t: account.started_at, equity_micros: w.balance, floor_micros: w.floor }];
    let mut add = |at: Ms, rule: &str, detail: String| breaches.push(Breach { at, rule: rule.into(), detail });
    let (mut day, mut daily_hit, mut total_hit) = (None, false, false);
    let (mut no_excursion, mut maybe, mut no_calendar) = (0u32, 0u32, 0u32);

    for t in &mine {
        let today = day_of(policy, t.exit_at);
        let new_day = day != Some(today);
        if new_day {
            if day.is_some() {
                w.close_day();
                series.push(FloorPoint { t: day_start(policy, today), equity_micros: w.balance, floor_micros: w.floor });
            }
            (day, daily_hit) = (Some(today), false);
        }
        no_excursion += u32::from(excursions(t).is_none());
        let hit = w.trade(t, new_day);
        maybe += u32::from(w.maybe_touched);
        series.push(FloorPoint { t: t.exit_at, equity_micros: w.balance, floor_micros: w.floor });

        // Both rules are checked here even when one trade broke both: the trader should see everything.
        if let Some(max) = limit(policy.daily_loss_micros).filter(|m| w.day_loss() >= *m && !daily_hit) {
            daily_hit = true;
            add(t.exit_at, "daily_loss", format!("The day's loss reached {}; the limit is {}.", usd(w.day_loss()), usd(max)));
        }
        let through = match hit {
            Some(Hit::Total { equity, floor }) => Some((equity, floor)),
            _ => w.floor.filter(|f| w.balance <= *f).map(|f| (w.balance, f)),
        };
        if let Some((equity, floor)) = through.filter(|_| !total_hit) {
            total_hit = true;
            let how = if equity == w.balance { "Equity" } else { "Open equity, estimated from the trade's worst point," };
            add(t.exit_at, "max_loss", format!("{how} reached {}; the floor was {}.", usd(equity), usd(floor)));
        }
        if let Some(max) = policy.max_qty.filter(|m| *m > 0.0 && t.qty > *m + 1e-9) {
            add(t.entry_at, "max_qty", format!("Size {} on {}; the most allowed is {max}.", t.qty, t.instrument_id));
        }
        if let Some(win) = policy.news_window_min.filter(|m| *m > 0) {
            for (at, what) in [(t.entry_at, "opened"), (t.exit_at, "closed")] {
                if let Some(e) = news.near(at, win, win, Impact::High) {
                    let apart = (e.at - at).abs() / MINUTE;
                    add(at, "news", format!("A trade was {what} {apart} minutes from {}; the rule is {win} minutes.", e.title));
                } else if !news.covers(at) {
                    no_calendar += 1;
                }
            }
        }
        let crossed = day_of(policy, t.entry_at) < day_of(policy, t.exit_at.saturating_sub(1).max(t.entry_at));
        if policy.overnight == Permission::Forbidden && crossed {
            let at = day_start(policy, day_of(policy, t.entry_at) + 1);
            add(at, "overnight", format!("A position on {} was held through the daily reset.", t.instrument_id));
        }
        if policy.weekend == Permission::Forbidden && over_weekend(t.entry_at, t.exit_at) {
            add(t.exit_at, "weekend", format!("A position on {} was held over the weekend.", t.instrument_id));
        }
    }
    let today = day_of(policy, now);
    if day.is_some_and(|d| d < today) {
        w.close_day();
        series.push(FloorPoint { t: day_start(policy, today), equity_micros: w.balance, floor_micros: w.floor });
    }

    let target = limit(policy.profit_target_micros);
    let consistency_ok = w.consistent();
    if let (Some(false), Some(share), Some(max)) = (consistency_ok, w.best_share(), policy.consistency_pct) {
        let text = format!("The best day made {share:.1}% of the profit; the most allowed is {max}%.");
        // Before the target the share can still fall. At the target it is what stands between here and a pass.
        match target.filter(|t| w.profit() >= *t) {
            Some(_) => add(mine.last().map_or(now, |t| t.exit_at), "consistency", text),
            None => warnings.push(text),
        }
    }

    let daily = headroom(w.day_loss(), limit(policy.daily_loss_micros));
    let max_loss = limit(policy.max_loss_micros).filter(|_| w.floor.is_some());
    let used_total = max_loss.zip(w.floor).map_or(w.start.saturating_sub(w.balance).max(0), |(m, f)| m.saturating_sub(w.balance.saturating_sub(f)).max(0));
    let mut total = headroom(used_total, max_loss);
    // Profit above the start is room too, once the floor has stopped or never moved.
    total.left_micros = w.floor.map(|f| w.balance.saturating_sub(f).max(0));
    for (name, h) in [("daily loss", &daily), ("total loss", &total)] {
        if let Some(max) = h.limit_micros.filter(|m| h.used_micros as i128 * 100 >= *m as i128 * WARN_PCT as i128) {
            warnings.push(format!("{} of the {} {name} limit is used, {} is left.", usd(h.used_micros), usd(max), usd(h.left_micros.unwrap_or(0))));
        }
    }
    let trailing = matches!(policy.drawdown_kind, Some(DrawdownKind::TrailingEndOfDay | DrawdownKind::TrailingIntraday));
    if trailing && policy.trail_stops_at_start.is_none() {
        warnings.push("It is not recorded whether the trailing floor stops at the starting balance. The stricter reading, that it keeps rising, is shown.".into());
    }
    if policy.drawdown_kind == Some(DrawdownKind::TrailingIntraday) {
        warnings.push("The intraday floor is an approximation: it uses each trade's best and worst point, not every price in between.".into());
        if no_excursion > 0 {
            warnings.push(format!("{no_excursion} trades have no recorded best and worst point, so the real floor may be higher than shown."));
        }
        if maybe > 0 {
            warnings.push(format!("{maybe} trades may have touched the floor while open. The record cannot settle it."));
        }
    } else if !mine.is_empty() {
        warnings.push("Losses count closed trades only. Many firms also count open losses.".into());
    }
    if no_calendar > 0 {
        warnings.push(format!("{no_calendar} trade times are outside the imported calendar, so the news rule could not be checked there."));
    }
    if policy.account_size_micros.is_some_and(|s| s != account.starting_balance_micros) {
        warnings.push("The account's starting balance differs from the programme's account size.".into());
    }

    let (status, note) = policy_status(policy, now);
    let ended = breaches.iter().find(|b| matches!(b.rule.as_str(), "daily_loss" | "max_loss"));
    let capabilities = capabilities(policy, status, &note, ended, news, now);
    breaches.sort_by_key(|b| b.at);
    AccountStatus {
        account: account.clone(),
        policy: policy.clone(),
        policy_status: status,
        policy_note: note,
        balance_micros: w.balance,
        daily,
        total,
        floor_micros: w.floor,
        target: headroom(w.profit().max(0), target),
        days_traded: w.days,
        best_day_share_pct: w.best_share(),
        consistency_ok,
        breaches,
        warnings,
        capabilities,
        series,
        trades: mine.len() as u32,
    }
}

/// What the account may be used for. The default answer is no, with the reason.
fn capabilities(p: &FirmPolicy, status: PolicyStatus, note: &str, ended: Option<&Breach>, news: &NewsIndex, now: Ms) -> Vec<Capability> {
    const NAMES: [&str; 8] =
        ["paper_trading", "proposals", "automation", "remote_orders", "copy_trading", "trading_during_news", "overnight", "weekend"];
    let mut missing: Vec<&str> = Vec::new();
    for (name, known) in [
        // 0 means the firm has no such rule, which is an answer. Empty means nobody knows.
        ("daily loss limit", p.daily_loss_micros.is_some_and(|l| l >= 0)),
        ("total loss limit", limit(p.max_loss_micros).is_some()),
        ("kind of drawdown", p.drawdown_kind.is_some()),
        ("largest size", p.max_qty.is_some_and(|q| q >= 0.0)),
    ] {
        if !known {
            missing.push(name);
        }
    }
    let by_rule = |x: Permission, what: &str| match x {
        Permission::Allowed => (true, format!("The recorded rules allow {what}.")),
        Permission::Forbidden => (false, format!("The recorded rules forbid {what}.")),
        Permission::LocalOnly => (false, format!("The recorded rules allow {what} only on the trader's own device.")),
        Permission::Unknown => (false, format!("The rules do not say whether {what} is allowed.")),
    };
    NAMES
        .iter()
        .map(|&name| {
            let (allowed, reason) = if name == "remote_orders" {
                let rule = if p.remote_orders == Permission::Forbidden { " The recorded rules forbid it as well." } else { "" };
                (false, format!("Traddy never sends orders to a broker.{rule}"))
            } else if status != PolicyStatus::Verified {
                (false, note.to_string())
            } else if let Some(b) = ended {
                (false, format!("The account broke a loss limit on {} UTC. {} Start a new account record if the firm kept it open.", iso_minute(b.at), b.detail))
            } else if !missing.is_empty() {
                (false, format!("Not recorded yet: {}.", missing.join(", ")))
            } else {
                match name {
                    "paper_trading" => (true, "Simulated trades are checked against the recorded limits.".into()),
                    "proposals" => (true, "Trade ideas may be shown for you to review. You place them yourself.".into()),
                    "automation" if p.automation == Permission::LocalOnly => {
                        (true, "Only on the trader's own device, never through a remote server. In Traddy it covers simulated orders only.".into())
                    }
                    "automation" => by_rule(p.automation, "automation"),
                    "copy_trading" => by_rule(p.copy_trading, "copying trades between accounts"),
                    "overnight" => by_rule(p.overnight, "holding overnight"),
                    "weekend" => by_rule(p.weekend, "holding over the weekend"),
                    _ => match p.news_window_min {
                        None => (false, "The rules do not say whether trading around news is allowed.".into()),
                        Some(0) => (true, "The recorded rules have no news restriction.".into()),
                        Some(m) => {
                            let state = match (news.near(now, m, m, Impact::High), news.covers(now)) {
                                (Some(e), _) => format!("{} is inside that window now.", e.title),
                                (None, true) => "No such release is that close now.".into(),
                                (None, false) => "No calendar covers this moment, so check the news yourself.".into(),
                            };
                            (false, format!("No trading within {m} minutes of a high-impact release. {state}"))
                        }
                    },
                }
            };
            Capability { name: name.into(), allowed, reason }
        })
        .collect()
}

/// Resamples trading days to estimate how often the programme is passed.
pub fn simulate(policy: &FirmPolicy, trades: &[Trade], params: &AccountSimParams) -> ApiResult<AccountSimResult> {
    if trades.len() < MIN_TRADES {
        return Err(ApiError::invalid(format!("There are {} trades; a simulation needs at least {MIN_TRADES}.", trades.len()))
            .hint("Use an experiment with more trades, or trade more on paper first."));
    }
    let mut missing = Vec::new();
    for (name, known) in [
        ("the daily loss limit", policy.daily_loss_micros.is_some_and(|l| l >= 0)),
        ("the total loss limit", limit(policy.max_loss_micros).is_some()),
        ("the kind of drawdown", policy.drawdown_kind.is_some()),
        ("the profit target", limit(policy.profit_target_micros).is_some()),
    ] {
        if !known {
            missing.push(name);
        }
    }
    if !missing.is_empty() {
        return Err(ApiError::refused(format!("The rules are incomplete. Missing: {}.", missing.join(", ")))
            .hint("Copy them from the firm's page. Traddy never guesses a limit."));
    }
    if !(100..=20_000).contains(&params.runs) || !(1..=1000).contains(&params.max_days) {
        return Err(ApiError::invalid("Runs must be between 100 and 20000, and days between 1 and 1000.").hint("Try 2000 runs over 60 days."));
    }
    let per_day = params.trades_per_day;
    if per_day.is_some_and(|x| !(x.is_finite() && x > 0.0 && x <= 100.0)) {
        return Err(ApiError::invalid("Trades per day must be more than 0 and at most 100.").hint("Leave it empty to keep the days as they were."));
    }

    let mut sorted: Vec<&Trade> = trades.iter().collect();
    sorted.sort_by(|a, b| (a.exit_at, a.entry_at, &a.id).cmp(&(b.exit_at, b.entry_at, &b.id)));
    let days: Vec<&[&Trade]> = sorted.chunk_by(|a, b| day_of(policy, a.exit_at) == day_of(policy, b.exit_at)).collect();
    // Streaks survive inside a block. The cube root of the sample is the usual compromise for its length.
    let units = if per_day.is_some() { sorted.len() } else { days.len() };
    let block = math::cbrt(units as f64).round().max(1.0) as usize;

    let mut rng = Rng::new(params.seed);
    let (mut pass, mut daily, mut total) = (0u32, 0u32, 0u32);
    let mut took: Vec<u32> = Vec::new();
    for _ in 0..params.runs {
        let mut w = Walk::new(policy, policy.account_size_micros.unwrap_or(0));
        let (mut pos, mut left) = (0usize, 0usize);
        // Next index of the source, following a block and then jumping to a new random one.
        let mut next = |rng: &mut Rng| {
            if left == 0 {
                (pos, left) = (rng.below(units as u64) as usize, block);
            }
            let i = pos;
            (pos, left) = ((pos + 1) % units, left - 1);
            i
        };
        'run: for day in 1..=params.max_days {
            let today: Vec<&Trade> = match per_day {
                None => days[next(&mut rng)].to_vec(),
                Some(x) => {
                    let n = x.floor() as usize + usize::from(rng.f64() < x.fract());
                    (0..n).map(|_| sorted[next(&mut rng)]).collect()
                }
            };
            for (i, t) in today.iter().enumerate() {
                match w.trade(t, i == 0) {
                    Some(Hit::Daily { .. }) => daily += 1,
                    Some(Hit::Total { .. }) => total += 1,
                    None if w.passed() => {
                        pass += 1;
                        took.push(day);
                    }
                    None => continue,
                }
                break 'run;
            }
            w.close_day();
        }
    }
    let pct = |n: u32| n as f64 / params.runs as f64 * 100.0;
    let pass_pct = share_ci(pass, params.runs).ok_or_else(|| ApiError::internal("The simulation produced no runs."))?;
    took.sort_unstable();
    let median = (!took.is_empty()).then(|| (took[(took.len() - 1) / 2] + took[took.len() / 2]) as f64 / 2.0);

    let mut notes = vec![
        "The interval covers the randomness of the simulation only. If the source trades were lucky, so is this result.".to_string(),
        "Reaching either loss limit ends a run, and a run stops as soon as the target and the other conditions are met.".into(),
        format!("Days are drawn in blocks of {block} so that streaks stay together."),
    ];
    if days.len() < 20 {
        notes.push(format!("The trades come from only {} trading days, which is thin.", days.len()));
    }
    if policy.drawdown_kind == Some(DrawdownKind::TrailingIntraday) {
        notes.push("The intraday floor is an approximation from each trade's best and worst point.".into());
    } else {
        notes.push("Open losses are not counted, so real failures are more likely than shown.".into());
    }
    if policy.verified_at.is_none() {
        notes.push("The rules have not been checked against the firm's page.".into());
    }
    if trades.iter().any(|t| t.provenance == Provenance::Synthetic) {
        notes.push("Some source trades come from synthetic prices, so this says nothing about a real account.".into());
    }
    Ok(AccountSimResult {
        runs: params.runs,
        source_trades: trades.len() as u32,
        pass_pct,
        fail_daily_pct: pct(daily),
        fail_total_pct: pct(total),
        unfinished_pct: pct(params.runs - pass - daily - total),
        median_days_to_pass: median,
        notes,
    })
}

/// Connections, and whether each has been seen working.
pub fn adapters(host: Host) -> Vec<AdapterInfo> {
    use AdapterStatus::{NotBuilt, Prohibited, Working};
    let row = |id: &str, name: &str, kind: &str, status, capabilities: &[&str], evidence: &str, note: &str| AdapterInfo {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        status,
        capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        evidence: evidence.into(),
        note: note.into(),
    };
    // The browser version has no process that can watch a file or receive a request.
    let server = host == Host::Server;
    let on_server = |id: &str, name: &str, kind: &str, caps: &[&str], evidence: &str, note: &str| {
        if server {
            row(id, name, kind, Working, caps, evidence, note)
        } else {
            row(id, name, kind, NotBuilt, &[], "Not part of the browser version.", "Run the Traddy server to use it.")
        }
    };
    let none = "Nothing has been built or tested.";
    vec![
        row("file_import", "Price file import", "data", Working, &["read bars from CSV files"],
            "Covered by automated tests with sample files.", "Reads files you export yourself from MetaTrader, TradingView or elsewhere."),
        on_server("live_file", "Live price file", "data", &["follow new bars in a file"],
            "Covered by automated tests with a file that grows. Not tested against a running trading terminal.",
            "Another program, for example a script in your terminal, has to write the file."),
        row("statement_import", "Statement import", "statement", Working, &["read closed trades from a broker report"],
            "Covered by automated tests with sample statements. Your broker's layout may differ.", "Imported trades are labelled Reported."),
        on_server("tradingview_alerts", "TradingView alert receiver", "alerts", &["receive alerts", "paper observation"],
            "Covered by automated tests with sample messages. Not tested against a TradingView account.",
            "An alert is recorded for observation on paper. It never becomes a broker order."),
        row("simulator", "Built-in simulator", "execution", Working, &["paper orders", "replay", "backtest"],
            "Covered by automated tests.", "Fills are simulated with spread, slippage and commission."),
        row("metatrader", "Direct MetaTrader terminal link", "data", NotBuilt, &[], none, "Use file import or the live file."),
        row("ctrader", "cTrader", "data", NotBuilt, &[], none, "Use file import."),
        row("ninjatrader", "NinjaTrader", "data", NotBuilt, &[], none, "Use file import."),
        row("tradovate", "Tradovate", "data", NotBuilt, &[], none, "Use file import."),
        row("screen_reading", "Desktop screen reading", "data", NotBuilt, &[], none, "Would need the platform's permission first."),
        row("topstep_remote_orders", "Remote order routing for Topstep", "execution", Prohibited, &[],
            "Topstep's public help page on API access does not allow it.", "Confirm the current wording in your own agreement."),
        row("live_orders", "Live order submission", "execution", Prohibited, &[],
            "There is no code in Traddy that sends an order to a broker.", "You place real trades yourself, in your own platform."),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const USD: i64 = 1_000_000;
    const START: i64 = 50_000 * USD;

    /// The day resets at 17:00 Chicago. All limits are invented.
    fn policy(kind: DrawdownKind) -> FirmPolicy {
        FirmPolicy {
            verified_at: Some(utc(2026, 1, 1, 0, 0)),
            stale_after_days: 3650,
            daily_loss_micros: Some(1000 * USD),
            max_loss_micros: Some(2000 * USD),
            drawdown_kind: Some(kind),
            trail_stops_at_start: Some(true),
            profit_target_micros: Some(3000 * USD),
            max_qty: Some(5.0),
            overnight: Permission::Forbidden,
            weekend: Permission::Forbidden,
            reset_zone: Zone::Chicago,
            reset_min: 17 * 60,
            ..starters(0).remove(1)
        }
    }

    fn account() -> FundedAccount {
        FundedAccount { id: "a".into(), alias: "x".into(), policy_id: "ftmo".into(), started_at: utc(2026, 1, 1, 0, 0), starting_balance_micros: START, note: String::new() }
    }

    /// A one-hour trade that ends at `exit` with this result in dollars. One R is 100 dollars.
    fn trade(exit: Ms, net: i64) -> Trade {
        Trade {
            id: format!("t{exit}"), source: TradeSource::Paper, provenance: Provenance::Paper, session_id: None, account_id: None,
            dataset_id: None, instrument_id: "US30".into(), direction: Direction::Long, qty: 1.0, entry_at: exit - HOUR, entry_price: 1.0,
            exit_at: exit, exit_price: 1.0, stop_loss: None, take_profit: None, exit_reason: ExitReason::Manual, gross_micros: net * USD,
            commission_micros: 0, net_micros: net * USD, risk_micros: Some(100 * USD), r: None, mae_r: None, mfe_r: None,
            market_session: SessionName::NewYork, regime: VolRegime::Unknown, setup: None, wave_state: None, evidence_score: None,
            news_minutes: None, proposal_id: None, plan: None, tags: vec![], mistakes: vec![], note: String::new(), rating: None,
            playbook_id: None, screenshots: vec![], reviewed_at: None,
        }
    }

    /// 15:00 UTC on a day in January 2026.
    fn jan(d: u32) -> Ms {
        utc(2026, 1, d, 15, 0)
    }

    fn status(p: &FirmPolicy, trades: &[Trade]) -> AccountStatus {
        account_status(&account(), p, trades, &NewsIndex::default(), utc(2026, 6, 1, 0, 0))
    }

    fn rules(s: &AccountStatus) -> Vec<&str> {
        s.breaches.iter().map(|b| b.rule.as_str()).collect()
    }

    fn can(s: &AccountStatus, name: &str) -> bool {
        s.capabilities.iter().find(|c| c.name == name).unwrap().allowed
    }

    #[test]
    fn starters_carry_no_numbers_and_block_everything() {
        let all = starters(5);
        assert_eq!(all.iter().map(|p| p.firm.as_str()).collect::<Vec<_>>(), ["Topstep", "FTMO", "The5ers", "FundedNext", "Apex Trader Funding"]);
        for p in &all {
            assert!(p.policy_url.starts_with("https://") && p.verified_at.is_none() && p.account_size_micros.is_none());
            assert!(p.daily_loss_micros.is_none() && p.max_loss_micros.is_none() && p.profit_target_micros.is_none() && p.max_qty.is_none());
            assert!(p.min_days.is_none() && p.consistency_pct.is_none() && p.news_window_min.is_none() && p.drawdown_kind.is_none());
            let s = status(p, &[trade(jan(5), -100)]);
            assert_eq!((s.policy_status, s.floor_micros, s.daily.limit_micros, s.total.left_micros), (PolicyStatus::Unverified, None, None, None));
            assert!(s.capabilities.len() == 8 && s.capabilities.iter().all(|c| !c.allowed && !c.reason.is_empty()));
        }
        assert_eq!((all[0].automation, all[0].remote_orders), (Permission::LocalOnly, Permission::Forbidden));
        assert!(all[0].restrictions.iter().any(|r| r.contains("agreement")));
    }

    #[test]
    fn a_check_expires_after_its_days() {
        let mut p = policy(DrawdownKind::Static);
        (p.verified_at, p.stale_after_days) = (Some(1000), 30);
        let at = |now| policy_status(&p, now).0;
        assert_eq!(at(1000 + 30 * DAY), PolicyStatus::Verified);
        assert_eq!(at(1000 + 30 * DAY + 1), PolicyStatus::Stale);
        assert_eq!(at(999), PolicyStatus::Unverified, "a check from the future is no check");
        assert_eq!(at(i64::MAX), PolicyStatus::Stale);
        let s = account_status(&account(), &p, &[], &NewsIndex::default(), utc(2026, 6, 1, 0, 0));
        assert!(s.capabilities.iter().all(|c| !c.allowed), "stale rules allow watching only");
    }

    #[test]
    fn unknown_limits_block_what_depends_on_them() {
        let full = policy(DrawdownKind::Static);
        assert!(can(&status(&full, &[]), "paper_trading") && can(&status(&full, &[]), "proposals"));
        for drop in 0..4 {
            let mut p = full.clone();
            match drop {
                0 => p.daily_loss_micros = None,
                1 => p.max_loss_micros = Some(0),
                2 => p.drawdown_kind = None,
                _ => p.max_qty = None,
            }
            let s = status(&p, &[]);
            assert!(!can(&s, "paper_trading") && !can(&s, "proposals") && s.total.used_pct.is_none_or(f64::is_finite), "{drop}");
        }
        let mut p = full;
        (p.daily_loss_micros, p.max_qty) = (Some(0), Some(0.0));
        let s = status(&p, &[trade(jan(5), -1500)]);
        assert!(can(&s, "paper_trading") && rules(&s).is_empty() && s.daily.limit_micros.is_none(), "0 says the firm has no such rule");
        p.max_loss_micros = Some(0);
        assert!(!can(&status(&p, &[]), "paper_trading"), "no firm lets an account lose everything");
        p.max_loss_micros = Some(2000 * USD);
        p.remote_orders = Permission::Allowed;
        assert!(!can(&status(&p, &[]), "remote_orders"), "no rule can switch on what does not exist");
        assert!(!can(&status(&p, &[]), "automation"), "unknown is not allowed");
        p.automation = Permission::LocalOnly;
        assert!(can(&status(&p, &[]), "automation"));
    }

    #[test]
    fn daily_loss_breaks_exactly_at_the_limit() {
        let p = policy(DrawdownKind::Static);
        let s = account_status(&account(), &p, &[trade(jan(5), -999)], &NewsIndex::default(), jan(5));
        assert_eq!((s.daily.used_micros, s.daily.left_micros), (999 * USD, Some(USD)));
        assert!(s.breaches.is_empty() && s.warnings.iter().any(|w| w.contains("daily loss")) && can(&s, "proposals"));
        let s = status(&p, &[trade(jan(5), -1000)]);
        assert_eq!(rules(&s), ["daily_loss"]);
        assert!(s.breaches[0].at == jan(5) && s.breaches[0].detail.contains("$1000.00") && !can(&s, "proposals"));
        assert_eq!(s.daily.used_micros, 0, "a later day starts fresh");
        // Warnings start at 70 percent, not before.
        let warns = |loss| account_status(&account(), &p, &[trade(jan(5), loss)], &NewsIndex::default(), jan(5)).warnings.iter().any(|w| w.contains("daily loss"));
        assert!(warns(-700) && !warns(-699));
        // Profit earlier in the day is given back first.
        assert!(status(&p, &[trade(jan(5), 500), trade(jan(5) + HOUR, -999)]).breaches.is_empty());
    }

    #[test]
    fn the_day_resets_on_the_policy_clock_through_daylight_saving() {
        let p = policy(DrawdownKind::Static);
        // 17:00 Chicago is 23:00 UTC on Friday 6 March and 22:00 UTC on Monday 9 March 2026.
        for (y, m, d, reset) in [(2026, 3, 5, 23), (2026, 3, 9, 22), (2026, 10, 29, 22), (2026, 11, 2, 23)] {
            let r = utc(y, m, d, reset, 0);
            let split = |second: Ms| {
                let a = [trade(r - 30 * MINUTE, -600), trade(second, -600)];
                let mut q = p.clone();
                q.overnight = Permission::Allowed;
                account_status(&account(), &q, &a, &NewsIndex::default(), r + DAY).breaches.len()
            };
            assert_eq!((split(r - 1), split(r)), (1, 0), "{m}-{d}");
        }
    }

    #[test]
    fn a_static_floor_stays_and_breaks_exactly_there() {
        let mut p = policy(DrawdownKind::Static);
        p.daily_loss_micros = Some(100_000 * USD);
        let s = status(&p, &[trade(jan(5), 1000), trade(jan(6), -2999)]);
        assert_eq!((s.floor_micros, s.total.left_micros, s.breaches.len()), (Some(START - 2000 * USD), Some(USD), 0));
        let s = status(&p, &[trade(jan(5), 1000), trade(jan(6), -3000), trade(jan(7), -10)]);
        assert_eq!(rules(&s), ["max_loss"], "reported once");
        assert!(s.breaches[0].detail.contains("$48000.00"));
    }

    #[test]
    fn end_of_day_floor_looks_at_closing_balances_only() {
        let mut p = policy(DrawdownKind::TrailingEndOfDay);
        p.daily_loss_micros = Some(100_000 * USD);
        // Up 1500 and back to 500 within a day: only the 500 counts.
        let day = [trade(jan(5), 1500), trade(jan(5) + HOUR, -1000)];
        assert_eq!(account_status(&account(), &p, &day, &NewsIndex::default(), jan(5) + HOUR).floor_micros, Some(START - 2000 * USD));
        let s = status(&p, &day);
        assert_eq!(s.floor_micros, Some(START - 1500 * USD), "the day has ended since");
        // The floor never falls, and stops at the start when the rule says so.
        let up = [trade(jan(5), 5000), trade(jan(6), -1000)];
        assert_eq!(status(&p, &up).floor_micros, Some(START));
        p.trail_stops_at_start = Some(false);
        let s = status(&p, &up);
        assert_eq!((s.floor_micros, s.total.left_micros), (Some(START + 3000 * USD), Some(1000 * USD)));
        p.trail_stops_at_start = None;
        assert!(status(&p, &up).warnings.iter().any(|w| w.contains("stricter")));
    }

    #[test]
    fn intraday_floor_uses_the_best_and_worst_point() {
        let mut p = policy(DrawdownKind::TrailingIntraday);
        p.daily_loss_micros = Some(100_000 * USD);
        p.trail_stops_at_start = Some(false);
        let with = |net, mfe, mae| {
            let mut t = trade(jan(5), net);
            (t.mfe_r, t.mae_r) = (Some(mfe), Some(mae));
            t
        };
        // Best point +15 R = 1500 dollars, closed flat: the floor followed the open profit.
        let s = status(&p, &[with(0, 15.0, 0.0)]);
        assert_eq!(s.floor_micros, Some(START - 500 * USD));
        assert!(s.warnings.iter().any(|w| w.contains("approximation")));
        // Closing 2000 under the high touches it; one dollar less does not.
        assert_eq!(rules(&status(&p, &[with(-500, 15.0, 5.0)])), ["max_loss"]);
        assert!(status(&p, &[with(-499, 15.0, 4.99)]).breaches.is_empty());
        // Open loss through the first floor is a breach even when the trade came back. Either sign is read.
        assert_eq!(rules(&status(&p, &[with(100, 1.0, 20.0)])), ["max_loss"]);
        assert_eq!(rules(&status(&p, &[with(100, 1.0, -20.0)])), ["max_loss"]);
        // Worst point between the two floors: possible, not certain.
        let s = status(&p, &[with(1000, 15.0, 6.0)]);
        assert!(s.breaches.is_empty() && s.warnings.iter().any(|w| w.contains("may have touched")));
        assert!(status(&p, &[trade(jan(5), 10)]).warnings.iter().any(|w| w.contains("no recorded")));
        assert!(status(&p, &[with(0, f64::NAN, f64::INFINITY)]).breaches.is_empty());
    }

    #[test]
    fn size_news_overnight_and_weekend_rules() {
        let mut p = policy(DrawdownKind::Static);
        let mut big = trade(jan(5), 10);
        big.qty = 5.0;
        assert!(status(&p, &[big.clone()]).breaches.is_empty());
        big.qty = 5.01;
        assert_eq!(rules(&status(&p, &[big])), ["max_qty"]);

        p.news_window_min = Some(5);
        let e = |min: i64| NewsRef { event_id: "e".into(), at: jan(5) + min * MINUTE, title: "CPI m/m".into(), impact: Impact::High, currency: "USD".into() };
        let news = |min| NewsIndex::new(vec![e(min)], Some((jan(4), jan(6))));
        let run = |min, now| account_status(&account(), &p, &[trade(jan(5), 10)], &news(min), now);
        assert_eq!((rules(&run(5, jan(6))), rules(&run(6, jan(6))).len()), (vec!["news"], 0));
        assert!(!can(&run(6, jan(6)), "trading_during_news"));
        assert!(status(&p, &[trade(jan(5), 10)]).warnings.iter().any(|w| w.contains("calendar")));

        // Friday 9 January: 22:00 UTC is 17:00 New York, 23:00 UTC is the reset at 17:00 Chicago.
        let hold = |from: Ms, to: Ms| {
            let mut t = trade(to, 10);
            t.entry_at = from;
            rules(&status(&policy(DrawdownKind::Static), &[t])).join(",")
        };
        let friday = utc(2026, 1, 9, 0, 0);
        assert_eq!(hold(friday + 20 * HOUR, friday + 22 * HOUR), "");
        assert_eq!(hold(friday + 20 * HOUR, friday + 22 * HOUR + MINUTE), "weekend");
        assert_eq!(hold(friday - 2 * HOUR, friday - HOUR), "", "closed at the reset is not overnight");
        assert_eq!(hold(friday - 2 * HOUR, friday - HOUR + 1000), "overnight");
        assert_eq!(hold(friday + 20 * HOUR, friday + 72 * HOUR), "overnight,weekend");
    }

    #[test]
    fn target_consistency_and_days() {
        let mut p = policy(DrawdownKind::Static);
        p.consistency_pct = Some(50.0);
        let s = status(&p, &[trade(jan(5), 500), trade(jan(6), 500)]);
        assert_eq!((s.days_traded, s.best_day_share_pct, s.consistency_ok, s.target.left_micros), (2, Some(50.0), Some(true), Some(2000 * USD)));
        let s = status(&p, &[trade(jan(5), 501), trade(jan(6), 499)]);
        assert!(s.consistency_ok == Some(false) && s.breaches.is_empty() && s.warnings.iter().any(|w| w.contains("best day")));
        let s = status(&p, &[trade(jan(5), 2500), trade(jan(6), 500)]);
        assert_eq!(rules(&s), ["consistency"]);
        assert!(can(&s, "proposals"), "more days can still repair the share");
        assert_eq!(status(&p, &[trade(jan(5), -10)]).best_day_share_pct, None);
    }

    #[test]
    fn only_this_accounts_past_trades_count_whatever_their_order() {
        let p = policy(DrawdownKind::Static);
        let (mut other, late) = (trade(jan(6), -5000), trade(utc(2027, 1, 1, 0, 0), -5000));
        other.account_id = Some("b".into());
        let old = trade(utc(2025, 12, 1, 0, 0), -5000);
        let s = status(&p, &[trade(jan(7), 20), other, late, old, trade(jan(5), 10)]);
        assert_eq!((s.trades, s.balance_micros), (2, START + 30 * USD));
        assert!(s.series.windows(2).all(|w| w[0].t <= w[1].t));
        assert_eq!(s, status(&p, &[trade(jan(5), 10), trade(jan(7), 20)]));
        let mut huge = trade(jan(5), 0);
        (huge.net_micros, huge.mae_r, huge.mfe_r) = (i64::MIN, Some(1e300), Some(1e300));
        for k in [DrawdownKind::Static, DrawdownKind::TrailingEndOfDay, DrawdownKind::TrailingIntraday] {
            assert!(!status(&policy(k), &[huge.clone(), huge.clone()]).breaches.is_empty());
        }
    }

    fn params(runs: u32, max_days: u32) -> AccountSimParams {
        AccountSimParams { policy_id: "p".into(), experiment_id: None, runs, trades_per_day: None, max_days, seed: 3 }
    }

    /// Weekday trades, one a day, cycling through these results.
    fn history(n: usize, nets: &[i64]) -> Vec<Trade> {
        (0..n).map(|i| trade(jan(5) + i as i64 * DAY, nets[i % nets.len()])).collect()
    }

    #[test]
    fn simulation_outcomes_are_what_the_rules_make_them() {
        let p = policy(DrawdownKind::Static);
        let run = |nets: &[i64], days| simulate(&p, &history(30, nets), &params(500, days)).unwrap();
        let r = run(&[300], 60);
        assert_eq!((r.pass_pct.value, r.median_days_to_pass, r.source_trades), (100.0, Some(10.0), 30));
        assert!(r.pass_pct.low < 100.0 && r.pass_pct.n == 500);
        assert_eq!(run(&[300], 9).unfinished_pct, 100.0);
        assert_eq!(run(&[-1000], 60).fail_daily_pct, 100.0);
        assert_eq!(run(&[-999], 60).fail_total_pct, 100.0);
        assert_eq!((run(&[-500], 4).fail_total_pct, run(&[-500], 3).fail_total_pct), (100.0, 0.0), "exactly at the floor");
        assert_eq!(run(&[0], 60).unfinished_pct, 100.0);
        assert_eq!(run(&[0], 60).median_days_to_pass, None);
        let mixed = run(&[600, -400, 300, -700, 500], 40);
        let sum = mixed.pass_pct.value + mixed.fail_daily_pct + mixed.fail_total_pct + mixed.unfinished_pct;
        assert!((sum - 100.0).abs() < 1e-9 && mixed.pass_pct.value > 0.0 && mixed.fail_total_pct > 0.0);
        assert_eq!(mixed, run(&[600, -400, 300, -700, 500], 40), "same seed, same answer");
        // Four trades a day pass faster and can break the daily limit together.
        let mut four = params(500, 60);
        four.trades_per_day = Some(4.0);
        assert_eq!(simulate(&p, &history(30, &[300]), &four).unwrap().median_days_to_pass, Some(3.0));
        assert_eq!(simulate(&p, &history(30, &[-250]), &four).unwrap().fail_daily_pct, 100.0);
        // Minimum days hold back a pass.
        let mut slow = p.clone();
        slow.min_days = Some(12);
        assert_eq!(simulate(&slow, &history(30, &[300]), &params(100, 60)).unwrap().median_days_to_pass, Some(12.0));
    }

    #[test]
    fn simulation_refuses_thin_or_incomplete_input() {
        let p = policy(DrawdownKind::Static);
        assert!(simulate(&p, &history(19, &[1]), &params(100, 5)).unwrap_err().hint.is_some());
        assert!(simulate(&p, &history(20, &[1]), &params(100, 5)).is_ok());
        assert!(simulate(&starters(0)[0], &history(20, &[1]), &params(100, 5)).unwrap_err().message.contains("profit target"));
        for bad in [params(0, 5), params(100, 0), params(u32::MAX, 5)] {
            assert!(simulate(&p, &history(20, &[1]), &bad).is_err());
        }
        for x in [0.0, f64::NAN, -1.0, 1e9] {
            let mut q = params(100, 5);
            q.trades_per_day = Some(x);
            assert!(simulate(&p, &history(20, &[1]), &q).is_err());
        }
    }

    #[test]
    fn adapters_do_not_overclaim() {
        for host in [Host::Server, Host::Browser] {
            let all = adapters(host);
            let get = |id: &str| all.iter().find(|a| a.id == id).unwrap();
            for id in ["live_file", "tradingview_alerts"] {
                assert_eq!(get(id).status == AdapterStatus::Working, host == Host::Server);
            }
            for id in ["live_orders", "topstep_remote_orders"] {
                assert_eq!(get(id).status, AdapterStatus::Prohibited);
            }
            for a in &all {
                assert!(!a.evidence.is_empty());
                assert!(a.status == AdapterStatus::Working || a.capabilities.is_empty(), "{} claims something it cannot do", a.id);
            }
            assert_eq!(all.iter().filter(|a| a.status == AdapterStatus::NotBuilt && a.id != "live_file" && a.id != "tradingview_alerts").count(), 5);
        }
    }
}
