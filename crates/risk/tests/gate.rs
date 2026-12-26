//! The gate, the sizing and the breaker, with numbers worked out by hand and thousands of random cases.
use traddy_domain::*;
use traddy_risk::*;

/// Monday 15 June 2026, 08:00 UTC.
const NOW: Ms = 1_781_510_400_000;
const USD: i64 = 1_000_000;

fn gold() -> Instrument {
    Instrument {
        id: "XAUUSD".into(),
        symbol: "XAUUSD".into(),
        name: "Gold".into(),
        kind: InstrumentKind::Cfd,
        underlying: "gold".into(),
        quote_ccy: "USD".into(),
        tick_size: 0.01,
        price_decimals: 2,
        qty_label: "lots".into(),
        qty_step: 0.01,
        min_qty: 0.01,
        max_qty: 100.0,
        tick_value_micros: 10_000,
        convert_by_price: false,
        commission_micros: 30_000,
        typical_spread_ticks: 20,
        hours: TradingHours { zone: Zone::NewYork, week_open_min: 1080, week_close_min: 1020, break_start_min: None, break_end_min: None },
        aliases: vec!["XAU".into()],
        not_equivalent: vec![],
        verified_at: Some(NOW),
        note: None,
    }
}
fn yen() -> Instrument {
    Instrument {
        id: "USDJPY".into(),
        quote_ccy: "JPY".into(),
        tick_size: 0.001,
        price_decimals: 3,
        tick_value_micros: 1_000_000,
        convert_by_price: true,
        ..gold()
    }
}

#[derive(Clone)]
struct Case {
    limits: RiskLimits,
    kill: KillSwitch,
    breaker: CircuitBreaker,
    instrument: Instrument,
    account: AccountState,
    positions: Vec<Position>,
    waiting: Vec<Order>,
    order: OrderRequest,
    price: Option<f64>,
    spread: Option<i64>,
    slippage: i64,
    age: Option<i64>,
    feed: FeedStatus,
    news: Option<i32>,
    reconciled: bool,
    policy: Option<AccountStatus>,
    cost: i64,
}

impl Case {
    fn run(&self) -> RiskDecision {
        evaluate(&RiskInput {
            now: NOW,
            limits: &self.limits,
            kill: &self.kill,
            breaker: &self.breaker,
            instrument: &self.instrument,
            account: &self.account,
            positions: &self.positions,
            open_entry_orders: &self.waiting,
            order: &self.order,
            ref_price: self.price,
            spread_ticks: self.spread,
            slippage_ticks: self.slippage,
            quote_age_ms: self.age,
            feed: self.feed,
            minutes_to_news: self.news,
            reconciliation_ok: self.reconciled,
            policy: self.policy.as_ref(),
            est_cost_micros: self.cost,
        })
    }
    fn check(&self, id: &str) -> RiskCheck {
        self.run().checks.into_iter().find(|c| c.id == id).unwrap()
    }
}

/// Buys 0.1 lot at 2000 with a stop at 1990: 100 dollars at the stop plus 3 dollars of costs.
fn good() -> Case {
    Case {
        limits: RiskLimits {
            max_position_qty: Some(1.0),
            max_trade_loss_micros: Some(103 * USD),
            max_daily_loss_micros: Some(300 * USD),
            max_drawdown_micros: Some(1000 * USD),
            max_leverage: Some(5.0),
            max_open_positions: Some(2),
            max_trades_per_day: Some(3),
            max_spread_ticks: Some(30),
            max_slippage_ticks: Some(2),
            max_quote_age_ms: Some(90_000),
            news_blackout_min: Some(15),
            allowed_instruments: vec!["XAUUSD".into(), "USDJPY".into()],
            updated_at: None,
        },
        kill: KillSwitch { engaged: false, since: None, reason: None, by: None },
        breaker: CircuitBreaker { tripped: false, reason: None, until: None },
        instrument: gold(),
        account: AccountState {
            currency: "USD".into(),
            starting_balance_micros: 10_000 * USD,
            balance_micros: 10_000 * USD,
            equity_micros: 10_000 * USD,
            unrealized_micros: 0,
            day_start_equity_micros: 10_000 * USD,
            day_pnl_micros: 0,
            peak_equity_micros: 10_000 * USD,
            drawdown_micros: 0,
            drawdown_pct: 0.0,
            notional_micros: 0,
            open_risk_micros: 0,
            trades_today: 0,
            commissions_micros: 0,
        },
        positions: vec![],
        waiting: vec![],
        order: OrderRequest {
            client_key: "a".into(),
            side: Side::Buy,
            kind: OrderType::Market,
            qty: 0.1,
            price: None,
            stop_loss: Some(1990.0),
            take_profit: None,
            expires_bars: None,
            setup: None,
            note: None,
            proposal_id: None,
        },
        price: Some(2000.0),
        spread: Some(20),
        slippage: 2,
        age: Some(60_000),
        feed: FeedStatus::Fresh,
        news: None,
        reconciled: true,
        policy: None,
        cost: 3 * USD,
    }
}

fn position(stop: Option<f64>) -> Position {
    Position {
        id: "P1".into(),
        direction: Direction::Long,
        qty: 0.1,
        avg_price: 2000.0,
        opened_at: NOW,
        stop_loss: stop,
        take_profit: None,
        mark_price: 2000.0,
        unrealized_micros: 0,
        realized_micros: 0,
        risk_micros: None,
        open_r: None,
        mae_micros: 0,
        mfe_micros: 0,
        setup: None,
        proposal_id: None,
    }
}

fn waiting(qty: f64, price: Option<f64>, stop: Option<f64>) -> Order {
    Order {
        id: "O1".into(),
        client_key: "w".into(),
        side: Side::Buy,
        kind: OrderType::Limit,
        role: OrderRole::Entry,
        qty,
        filled_qty: 0.0,
        price,
        stop_loss: stop,
        take_profit: None,
        avg_fill_price: None,
        state: OrderState::Accepted,
        created_at: NOW,
        updated_at: NOW,
        expires_bars: None,
        position_id: None,
        proposal_id: None,
        setup: None,
        note: None,
        reject_reason: None,
        history: vec![],
    }
}

fn funded() -> AccountStatus {
    let room = |left: i64| Headroom { used_micros: 0, limit_micros: Some(left), left_micros: Some(left), used_pct: Some(0.0) };
    AccountStatus {
        account: FundedAccount { id: "f".into(), alias: "test".into(), policy_id: "p".into(), started_at: 0, starting_balance_micros: 10_000 * USD, note: String::new() },
        policy: FirmPolicy {
            id: "p".into(),
            firm: "Firm".into(),
            program: "One".into(),
            stage: String::new(),
            terminal: String::new(),
            policy_url: String::new(),
            verified_at: Some(NOW),
            verified_by: Some("me".into()),
            stale_after_days: 30,
            account_size_micros: Some(10_000 * USD),
            daily_loss_micros: Some(500 * USD),
            max_loss_micros: Some(1000 * USD),
            drawdown_kind: Some(DrawdownKind::Static),
            trail_stops_at_start: None,
            profit_target_micros: None,
            min_days: None,
            consistency_pct: None,
            max_qty: Some(0.5),
            news_window_min: Some(5),
            overnight: Permission::Allowed,
            weekend: Permission::Allowed,
            automation: Permission::Unknown,
            remote_orders: Permission::Unknown,
            copy_trading: Permission::Forbidden,
            reset_zone: Zone::NewYork,
            reset_min: 1020,
            version: None,
            restrictions: vec![],
            notes: String::new(),
            updated_at: NOW,
        },
        policy_status: PolicyStatus::Verified,
        policy_note: String::new(),
        balance_micros: 10_000 * USD,
        daily: room(500 * USD),
        total: room(1000 * USD),
        floor_micros: None,
        target: room(0),
        days_traded: 0,
        best_day_share_pct: None,
        consistency_ok: None,
        breaches: vec![],
        warnings: vec![],
        capabilities: vec![
            Capability { name: "paper_trading".into(), allowed: true, reason: "Checked.".into() },
            Capability { name: "copy_trading".into(), allowed: false, reason: "Forbidden.".into() },
        ],
        series: vec![],
        trades: 0,
    }
}

#[test]
fn a_sound_order_passes_every_check_in_a_fixed_order() {
    let d = good().run();
    assert!(d.allowed, "{:?}", d.reasons);
    let ids: Vec<&str> = d.checks.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["kill", "breaker", "instrument", "spec", "feed", "quote_age", "stop", "trade_loss", "size", "daily_loss", "drawdown", "leverage", "positions", "trades_day", "spread", "slippage", "news", "reconcile", "policy"]);
    assert_eq!(d.risk_micros, Some(103 * USD));
    assert_eq!(d.limits_hash, hash_json(&good().limits));
    assert!(d.checks.iter().all(|c| c.message.ends_with('.')), "{:?}", d.checks);
}

/// One change at a time: exactly that check must say no, and the order must be refused.
#[test]
fn each_rule_refuses_on_its_own() {
    type Break = fn(&mut Case);
    let cases: Vec<(&str, Break)> = vec![
        ("kill", |c| c.kill.engaged = true),
        ("breaker", |c| c.breaker = CircuitBreaker { tripped: true, reason: None, until: Some(NOW + 1) }),
        ("breaker", |c| c.breaker = CircuitBreaker { tripped: true, reason: None, until: None }),
        ("instrument", |c| c.limits.allowed_instruments = vec!["US30".into()]),
        ("instrument", |c| c.limits.allowed_instruments = vec!["gold".into(), "xau".into()]),
        ("feed", |c| c.feed = FeedStatus::Stale),
        ("feed", |c| c.feed = FeedStatus::Gap),
        ("quote_age", |c| c.age = Some(90_001)),
        ("quote_age", |c| c.age = Some(-1)),
        ("trade_loss", |c| c.cost += 1),
        ("size", |c| c.limits.max_position_qty = Some(0.09)),
        ("size", |c| c.instrument.min_qty = 0.2),
        ("daily_loss", |c| c.account.day_pnl_micros = -197 * USD - 1),
        ("daily_loss", |c| c.account.open_risk_micros = 197 * USD + 1),
        ("drawdown", |c| c.account.drawdown_micros = 897 * USD + 1),
        ("leverage", |c| c.limits.max_leverage = Some(1.99)),
        ("leverage", |c| c.account.notional_micros = 30_001 * USD),
        ("leverage", |c| c.account.equity_micros = 0),
        ("positions", |c| c.positions = vec![position(Some(1990.0)); 2]),
        ("trades_day", |c| c.account.trades_today = 3),
        ("spread", |c| c.spread = Some(31)),
        ("slippage", |c| c.slippage = 3),
        ("news", |c| c.news = Some(15)),
        ("news", |c| c.news = Some(-15)),
        ("news", |c| c.news = Some(0)),
        ("reconcile", |c| c.reconciled = false),
        ("policy", |c| c.policy = Some(AccountStatus { policy_status: PolicyStatus::Stale, ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { breaches: vec![Breach { at: 0, rule: "daily_loss".into(), detail: "x".into() }], ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { daily: Headroom { left_micros: Some(102 * USD), ..funded().daily }, ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { total: Headroom { left_micros: Some(102 * USD), ..funded().total }, ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { policy: FirmPolicy { max_qty: Some(0.05), ..funded().policy }, ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { capabilities: vec![Capability { name: "paper_trading".into(), allowed: false, reason: "No.".into() }], ..funded() })),
    ];
    for (n, (id, change)) in cases.iter().enumerate() {
        let mut c = good();
        change(&mut c);
        let d = c.run();
        let wrong: Vec<&str> = d.checks.iter().filter(|c| c.status != CheckStatus::Pass).map(|c| c.id.as_str()).collect();
        assert_eq!(wrong, [*id], "case {n}");
        assert!(!d.allowed && d.reasons.len() == 1 && c.check(id).status == CheckStatus::Fail, "case {n}");
    }
    let mut c = good();
    c.policy = Some(funded());
    assert!(c.run().allowed, "{:?}", c.run().reasons);
    c.policy = Some(AccountStatus { breaches: vec![Breach { at: 0, rule: "news".into(), detail: "x".into() }], ..funded() });
    assert!(c.run().allowed, "a news breach does not end the account");
    c.breaker = CircuitBreaker { tripped: true, reason: None, until: Some(NOW) };
    assert!(c.run().allowed, "a breaker whose time is over does not count");
}

#[test]
fn whatever_is_missing_refuses() {
    type Break = fn(&mut Case);
    let cases: Vec<(&str, Break)> = vec![
        ("instrument", |c| c.limits.allowed_instruments.clear()),
        ("feed", |c| c.feed = FeedStatus::Unknown),
        ("quote_age", |c| c.limits.max_quote_age_ms = None),
        ("quote_age", |c| c.age = None),
        ("trade_loss", |c| c.limits.max_trade_loss_micros = None),
        ("size", |c| c.limits.max_position_qty = None),
        ("size", |c| c.limits.max_position_qty = Some(f64::NAN)),
        ("daily_loss", |c| c.limits.max_daily_loss_micros = None),
        ("drawdown", |c| c.limits.max_drawdown_micros = None),
        ("leverage", |c| c.limits.max_leverage = None),
        ("leverage", |c| c.limits.max_leverage = Some(f64::NAN)),
        ("positions", |c| c.limits.max_open_positions = None),
        ("trades_day", |c| c.limits.max_trades_per_day = None),
        ("spread", |c| c.limits.max_spread_ticks = None),
        ("spread", |c| c.spread = None),
        ("slippage", |c| c.limits.max_slippage_ticks = None),
        ("news", |c| c.limits.news_blackout_min = None),
        ("policy", |c| c.policy = Some(AccountStatus { capabilities: vec![], ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { policy: FirmPolicy { daily_loss_micros: None, ..funded().policy }, ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { policy: FirmPolicy { max_qty: None, ..funded().policy }, ..funded() })),
        ("policy", |c| c.policy = Some(AccountStatus { policy: FirmPolicy { news_window_min: None, ..funded().policy }, ..funded() })),
    ];
    for (n, (id, change)) in cases.iter().enumerate() {
        let mut c = good();
        change(&mut c);
        assert!(!c.run().allowed, "case {n}");
        assert_eq!(c.check(id).status, CheckStatus::Missing, "case {n}");
    }
    let mut c = good();
    c.limits = RiskLimits::default();
    let d = c.run();
    assert_eq!(d.checks.iter().filter(|c| c.status == CheckStatus::Missing).count(), 12, "{:#?}", d.reasons);
}

#[test]
fn stops_must_exist_and_protect() {
    for (side, stop, ok) in [(Side::Buy, 1999.99, true), (Side::Buy, 2000.0, false), (Side::Buy, 2001.0, false), (Side::Sell, 2001.0, true), (Side::Sell, 1999.0, false)] {
        let mut c = good();
        (c.order.side, c.order.stop_loss) = (side, Some(stop));
        assert_eq!((c.check("stop").status == CheckStatus::Pass, c.run().allowed), (ok, ok), "{side:?} {stop}");
    }
    for stop in [None, Some(f64::NAN), Some(-1.0), Some(0.0), Some(f64::INFINITY), Some(1e300)] {
        let mut c = good();
        c.order.stop_loss = stop;
        for id in ["stop", "trade_loss", "daily_loss", "drawdown"] {
            assert_eq!(c.check(id).status, CheckStatus::Fail, "{stop:?} {id}");
        }
    }
    // A limit order is judged at its own price, not at the last one.
    let mut c = good();
    (c.order.kind, c.order.price) = (OrderType::Limit, Some(1985.0));
    assert_eq!(c.check("stop").status, CheckStatus::Fail);
}

#[test]
fn an_unverified_specification_warns_but_passes_and_a_broken_one_fails() {
    let mut c = good();
    c.instrument.verified_at = None;
    assert!(c.run().allowed && c.check("spec").message.starts_with("Warning"));
    for broken in [Instrument { tick_size: 0.0, ..gold() }, Instrument { qty_step: f64::NAN, ..gold() }, Instrument { tick_value_micros: 0, ..gold() }] {
        c.instrument = broken;
        assert!(!c.run().allowed && c.check("spec").status == CheckStatus::Fail);
    }
}

#[test]
fn waiting_entries_and_open_positions_count() {
    let mut c = good();
    // Another 10 ounces with 10 dollars to its stop: 100 plus 0.60 commission, plus the spread and two slippages.
    c.waiting = vec![waiting(0.1, Some(1995.0), Some(1985.0))];
    let ticks = (c.spread.unwrap() + 2 * c.slippage) as f64;
    assert_eq!(c.check("daily_loss").value, Some(((103.0 + 100.6 + ticks * 0.1) * 1e6).round()));
    assert_eq!((c.check("positions").value, c.check("trades_day").value), (Some(2.0), Some(2.0)));
    assert_eq!(c.check("leverage").value, Some(3.995));
    assert!(c.run().allowed);
    c.waiting.push(waiting(0.1, Some(1995.0), Some(1985.0)));
    assert!(!c.run().allowed);
    // Without a stop nobody can say what is at stake.
    for (positions, orders) in [(vec![position(None)], vec![]), (vec![], vec![waiting(0.01, Some(1995.0), None)])] {
        let mut c = good();
        (c.positions, c.waiting) = (positions, orders);
        assert_eq!(c.check("daily_loss").status, CheckStatus::Fail);
        assert_eq!(c.check("drawdown").status, CheckStatus::Fail);
    }
}

#[test]
fn a_firms_loss_limit_counts_what_open_positions_already_lost() {
    let mut c = good();
    (c.policy, c.limits.max_daily_loss_micros) = (Some(funded()), Some(5000 * USD));
    // 300 lost on paper and 100 more down to the stop. With 103 for this order that is 503 of the firm's 500.
    (c.account.open_risk_micros, c.account.day_pnl_micros) = (100 * USD, -300 * USD);
    c.positions = vec![Position { unrealized_micros: -299 * USD, realized_micros: -USD, ..position(Some(1960.0)) }];
    let p = c.check("policy");
    assert!(p.status == CheckStatus::Fail && p.message.contains("503.00 could be lost"), "{}", p.message);
    c.positions[0].unrealized_micros = -295 * USD;
    assert_eq!(c.check("policy").status, CheckStatus::Pass, "499 fit");
    // A profit on paper can be gone before the stop is reached, so it buys nothing.
    c.positions[0].unrealized_micros = 4000 * USD;
    c.account.open_risk_micros = 450 * USD;
    assert_eq!(c.check("policy").status, CheckStatus::Fail);
}

#[test]
fn a_profitable_day_does_not_buy_more_risk() {
    let mut c = good();
    c.account.day_pnl_micros = 5000 * USD;
    assert_eq!(c.check("daily_loss").value, Some(103e6));
}

#[test]
fn closing_never_asks_the_gate() {
    assert!([OrderRole::Close, OrderRole::StopLoss, OrderRole::TakeProfit].into_iter().all(closing_allowed));
    assert!(!closing_allowed(OrderRole::Entry));
}

#[test]
fn worked_sizes() {
    let mut c = good();
    c.limits.max_trade_loss_micros = Some(1000 * USD);
    let size = |c: &Case, pct, cost| suggest_size(&c.limits, &c.instrument, &c.account, 2000.0, 1990.0, pct, cost);
    // One percent of 10,000 is 100. One ounce loses 10.00 plus 0.30: nine fit.
    let s = size(&c, 1.0, 300_000);
    assert_eq!((s.qty, s.risk_micros, s.stop_ticks, s.limited_by.as_str()), (0.09, 92_700_000, 1000, "risk_budget"));
    c.limits.max_trade_loss_micros = Some(50 * USD);
    assert_eq!((size(&c, 1.0, 300_000).qty, size(&c, 1.0, 300_000).limited_by.as_str()), (0.04, "trade_loss"));
    c.account.day_pnl_micros = -270 * USD;
    assert_eq!((size(&c, 1.0, 300_000).qty, size(&c, 1.0, 300_000).limited_by.as_str()), (0.02, "daily_loss"));
    c.limits.max_leverage = Some(0.2);
    assert_eq!((size(&c, 1.0, 300_000).qty, size(&c, 1.0, 300_000).limited_by.as_str()), (0.01, "leverage"));
    c.limits.max_leverage = None;
    assert_eq!((size(&c, 1.0, 300_000).qty, size(&c, 1.0, 300_000).limited_by.as_str()), (0.0, "leverage"));

    // 0.5 yen on 1000 dollars is 500 yen, at 149.500 that is 3.344482 dollars, plus 0.06: 29 steps in 100.
    let c = Case { instrument: yen(), ..good() };
    let limits = RiskLimits { max_trade_loss_micros: Some(1000 * USD), max_leverage: Some(50.0), ..c.limits.clone() };
    let s = suggest_size(&limits, &c.instrument, &c.account, 150.0, 149.5, 1.0, 60_000);
    assert_eq!((s.qty, s.risk_micros, s.limited_by.as_str()), (0.29, 98_729_967, "risk_budget"));
}

#[test]
fn nonsense_sizes_to_zero() {
    let c = good();
    for (entry, stop, pct) in [(2000.0, 2000.0, 1.0), (f64::NAN, 1990.0, 1.0), (2000.0, 0.0, 1.0), (2000.0, 1990.0, f64::NAN), (2000.0, 1990.0, 0.0), (2000.0, 1990.0, 101.0), (1e300, 1990.0, 1.0)] {
        let s = suggest_size(&c.limits, &c.instrument, &c.account, entry, stop, pct, 0);
        assert_eq!((s.qty, s.limited_by.as_str()), (0.0, "input"));
    }
    let ruined = AccountState { equity_micros: -5, ..c.account.clone() };
    assert_eq!(suggest_size(&c.limits, &c.instrument, &ruined, 2000.0, 1990.0, 1.0, 0).qty, 0.0);
    assert_eq!(suggest_size(&c.limits, &c.instrument, &c.account, 2000.0, 1990.0, 1.0, i64::MAX).qty, 0.0);
}

/// Thousands of random accounts, limits and trades.
#[test]
fn a_suggested_size_passes_and_a_decision_is_only_its_checks() {
    let mut r = Rng::new(11);
    let (mut suggested, mut allowed, mut refused, mut deciders) = (0, 0, 0, std::collections::BTreeSet::new());
    for n in 0..20_000 {
        let mut c = good();
        c.instrument = if n % 2 == 0 { gold() } else { yen() };
        c.instrument.commission_micros = r.below(50_000) as i64;
        c.instrument.max_qty = 0.05 + r.below(300) as f64 / 100.0;
        let money = |r: &mut Rng, most: u64| (1 + r.below(most)) as i64 * 7919;
        c.limits.max_trade_loss_micros = Some(money(&mut r, 60_000));
        c.limits.max_daily_loss_micros = Some(money(&mut r, 90_000));
        c.limits.max_drawdown_micros = Some(money(&mut r, 150_000));
        c.limits.max_leverage = Some(r.f64() * 40.0);
        c.limits.max_position_qty = Some(r.f64() * 3.0);
        c.account.equity_micros = r.below(20_000) as i64 * 999_983;
        c.account.day_pnl_micros = r.below(400) as i64 * USD - 200 * USD;
        c.account.drawdown_micros = r.below(300) as i64 * USD;
        c.account.open_risk_micros = r.below(100) as i64 * USD;
        c.account.notional_micros = r.below(20_000) as i64 * USD;
        c.account.trades_today = r.below(4) as u32;
        let i = c.instrument.clone();
        let base = 150_000 + r.below(100_000) as i64;
        let away = 1 + r.below(2000) as i64;
        let long = r.below(2) == 0;
        let (entry, stop) = (i.to_price(base), i.to_price(if long { base - away } else { base + away }));
        c.order.side = if long { Side::Buy } else { Side::Sell };
        (c.order.stop_loss, c.price) = (Some(stop), Some(entry));
        // The same sum the broker makes: price part, then each side's commission with a factor.
        let factor = [1.0, 0.37, 1.913][r.below(3) as usize];
        let ticks = r.below(40) as i64;
        let cost = |steps: i64| i.pnl_micros(ticks * steps, 1, entry) + 2 * (i.commission_micros as f64 * steps as f64 * factor).round() as i64;
        let s = suggest_size(&c.limits, &i, &c.account, entry, stop, 0.1 + r.f64() * 3.0, cost(1));
        deciders.insert(s.limited_by.clone());
        if s.qty > 0.0 {
            suggested += 1;
            c.order.qty = s.qty;
            c.cost = cost(i.to_steps(s.qty));
            let d = c.run();
            assert!(d.allowed, "{s:?} {:?}", d.reasons);
            assert!((s.risk_micros - d.risk_micros.unwrap()).abs() <= 2 * i.to_steps(s.qty));
            // One step more breaks the rule that decided.
            if s.limited_by != "risk_budget" && s.limited_by != "min_qty" {
                c.order.qty = i.to_qty(i.to_steps(s.qty) + 1);
                c.cost = cost(i.to_steps(c.order.qty)) + 3 * i.to_steps(c.order.qty);
                let id = if s.limited_by == "instrument_max" { "size" } else { &s.limited_by };
                assert_eq!(c.check(id).status, CheckStatus::Fail, "{s:?}");
            }
        }
        // And orders of any size, with odd values thrown in.
        c.order.qty = [0.01, 0.1, 0.5, 1.0, 0.015, -1.0, 0.0, f64::NAN, 1e300][r.below(9) as usize];
        c.reconciled = r.below(4) > 0;
        c.spread = (r.below(5) > 0).then(|| r.below(40) as i64);
        c.news = (r.below(3) == 0).then(|| r.below(60) as i32 - 30);
        let d = c.run();
        assert_eq!(d.checks.len(), 19);
        assert_eq!(d.allowed, d.checks.iter().all(|c| c.status == CheckStatus::Pass));
        assert_eq!(d.allowed, d.reasons.is_empty());
        assert!(serde_json::to_string(&d).is_ok());
        if d.allowed { allowed += 1 } else { refused += 1 }
    }
    assert!(suggested > 5000 && allowed > 100 && refused > 5000, "{suggested} {allowed} {refused}");
    for id in ["risk_budget", "trade_loss", "daily_loss", "drawdown", "leverage", "size", "instrument_max", "trades_day"] {
        assert!(deciders.contains(id), "{id} never decided: {deciders:?}");
    }
}

#[test]
fn breaker_trips_on_the_third_loss_of_a_day() {
    let mut b = Breaker::default();
    b.on_trade(-1, NOW);
    b.on_trade(-1, NOW);
    b.on_trade(0, NOW);
    assert!(!b.view(NOW).tripped);
    b.on_trade(1, NOW);
    b.on_trade(-1, NOW);
    b.on_trade(-1, NOW);
    assert!(!b.view(NOW).tripped, "the win ended the first run");
    b.on_trade(-1, NOW + HOUR);
    let v = b.view(NOW + HOUR);
    // The next trading day starts at 17:00 New York, 21:00 UTC in summer.
    assert_eq!((v.tripped, v.until), (true, Some(utc(2026, 6, 15, 21, 0))));
    b.on_trade(100, NOW + 2 * HOUR);
    assert!(b.view(NOW + 2 * HOUR).tripped, "a win does not lift it");
    assert!(b.view(utc(2026, 6, 15, 20, 59)).tripped);
    assert!(!b.view(utc(2026, 6, 15, 21, 0)).tripped);
    let back: Breaker = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
    assert_eq!(back, b);
}

#[test]
fn breaker_counts_start_again_each_day_across_a_clock_change() {
    // Friday 6 March 2026, 21:59 UTC is still Friday's trading day; the clocks change that Sunday.
    let late = utc(2026, 3, 8, 20, 30);
    let mut b = Breaker::default();
    b.on_trade(-1, late);
    b.on_trade(-1, late);
    b.on_trade(-1, utc(2026, 3, 8, 21, 0)); // 17:00 in New York, already on summer time
    assert_eq!((b.view(late + HOUR).tripped, b.consecutive_losses), (false, 1));
    for _ in 0..3 {
        b.on_fault("the feed stopped", utc(2026, 3, 8, 22, 0));
    }
    let v = b.view(utc(2026, 3, 9, 20, 59));
    assert!(v.tripped && v.reason.unwrap().contains("the feed stopped"));
    assert_eq!(v.until, Some(utc(2026, 3, 9, 21, 0)));
}

#[test]
fn a_firm_without_a_daily_or_a_size_limit_can_be_recorded_as_such() {
    let mut c = good();
    let free = AccountStatus { policy: FirmPolicy { daily_loss_micros: Some(0), max_qty: Some(0.0), ..funded().policy }, ..funded() };
    c.policy = Some(AccountStatus { daily: Headroom { limit_micros: None, left_micros: None, ..free.daily.clone() }, ..free.clone() });
    assert_eq!(c.check("policy").status, CheckStatus::Pass, "{:?}", c.check("policy"));
    // The overall limit still counts.
    c.policy = Some(AccountStatus { total: Headroom { left_micros: Some(1), ..free.total.clone() }, ..free });
    assert_eq!(c.check("policy").status, CheckStatus::Fail);
}
