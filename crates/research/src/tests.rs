//! Whole-path tests on hand-made and random markets.
use crate::*;
use traddy_market::Dataset;
use traddy_signals::SignalConfig;

const USD: i64 = 1_000_000;
const BALANCE: i64 = 100_000 * USD;

/// One tick is one point is one dollar per unit, so every amount below can be checked in the head.
fn instrument() -> Instrument {
    Instrument {
        id: "TEST".into(),
        symbol: "TEST".into(),
        name: "Test market".into(),
        kind: InstrumentKind::Cfd,
        underlying: "test".into(),
        quote_ccy: "USD".into(),
        tick_size: 1.0,
        price_decimals: 0,
        qty_label: "units".into(),
        qty_step: 1.0,
        min_qty: 1.0,
        max_qty: 10_000.0,
        tick_value_micros: USD,
        convert_by_price: false,
        commission_micros: USD,
        typical_spread_ticks: 2,
        hours: TradingHours { zone: Zone::NewYork, week_open_min: 1080, week_close_min: 1020, break_start_min: None, break_end_min: None },
        aliases: vec![],
        not_equivalent: vec![],
        verified_at: Some(1),
        note: None,
    }
}

fn dataset(bars: Vec<Bar>, provenance: Provenance) -> Dataset {
    let (from, to) = (bars.first().map_or(0, |b| b.t), bars.last().map_or(0, |b| b.t));
    let n = bars.len() as u32;
    Dataset {
        meta: DatasetMeta {
            id: "d1".into(),
            name: "test".into(),
            instrument_id: "TEST".into(),
            base_tf: Tf::M1,
            provenance,
            source: "test".into(),
            source_sha256: None,
            content_hash: "fixed".into(),
            bars: n,
            from,
            to,
            created_at: 0,
            zone: Zone::Utc,
            license_note: String::new(),
            verdict: QualityVerdict::Usable,
            seed: None,
            labelled: false,
        },
        quality: QualityReport {
            dataset_id: "d1".into(),
            bars: n,
            expected_bars: n,
            coverage_pct: 100.0,
            gaps: vec![],
            unexpected_missing: 0,
            duplicates_dropped: 0,
            out_of_order_fixed: 0,
            invalid_dropped: 0,
            spikes: vec![],
            has_volume: true,
            has_spread: true,
            verdict: QualityVerdict::Usable,
            notes: vec![],
        },
        bars,
        truth: vec![],
    }
}

fn context(bars: Vec<Bar>) -> RunContext {
    RunContext { dataset: Arc::new(dataset(bars, Provenance::Imported)), instrument: instrument(), signals: SignalConfig::draft(), news: NewsIndex::default() }
}

/// A walk without drift, eight steps per minute, open on weekdays only.
fn noise(n: usize, seed: u64) -> Vec<Bar> {
    let mut r = Rng::new(seed);
    let (mut t, mut p, mut out) = (utc(2026, 1, 5, 0, 0), 20_000i64, Vec::with_capacity(n));
    while out.len() < n {
        if !matches!(session_at(t), SessionName::Closed) {
            let o = p;
            let (mut h, mut l) = (p, p);
            for _ in 0..8 {
                p += r.below(7) as i64 - 3;
                h = h.max(p);
                l = l.min(p);
            }
            out.push(Bar { t, o, h, l, c: p, v: 100, s: 2 });
        }
        t += MINUTE;
    }
    out
}

fn rule(id: &str, when: Condition) -> Rule {
    Rule { id: id.into(), when, cite: None, note: None }
}

fn breakout() -> StrategySpec {
    let spec = StrategySpec {
        id: "s".into(),
        name: "Breakout".into(),
        version: 1,
        status: StrategyStatus::Draft,
        description: String::new(),
        side: SideFilter::Both,
        base_tf: Tf::M1,
        entry_when: rule("root", Condition::All { rules: vec![rule("chan", Condition::Channel { tf: Tf::M1, length: 10 })] }),
        entry: EntryRule::Market {},
        stop: StopRule::Atr { tf: Tf::M1, multiple: 2.0 },
        target: TargetRule::RMultiple { r: 2.0 },
        management: Management { breakeven_at_r: None, trail_atr: None, time_stop_bars: None, max_trades_per_day: None },
        risk_pct: 1.0,
        notes: String::new(),
        parent: None,
        created_at: 0,
        updated_at: 0,
        hash: String::new(),
    };
    traddy_strategy::seal(spec, 0)
}

fn costs() -> BrokerConfig {
    BrokerConfig { spread_ticks: Some(2), ..Default::default() }
}

/// Thirty quiet bars, a breakout close at 1012, then the closes given. Each bar opens at the last close.
fn story(after: &[i64]) -> Vec<Bar> {
    let start = utc(2026, 6, 15, 12, 0);
    let mut out: Vec<Bar> = (0..30).map(|i| Bar { t: start + i * MINUTE, o: 1000, h: 1002, l: 998, c: 1000, v: 10, s: 2 }).collect();
    out.push(Bar { t: start + 30 * MINUTE, o: 1000, h: 1014, l: 998, c: 1012, v: 10, s: 2 });
    let mut last = 1012;
    for (i, c) in after.iter().enumerate() {
        out.push(Bar { t: start + (31 + i as i64) * MINUTE, o: last, h: last.max(*c) + 1, l: last.min(*c) - 1, c: *c, v: 10, s: 2 });
        last = *c;
    }
    out
}

fn tell(spec: &StrategySpec, after: &[i64]) -> RunOutput {
    let bars = story(after);
    let (from, to) = (bars[0].t, bars[bars.len() - 1].t + MINUTE);
    run(&context(bars), spec, &costs(), BALANCE, from, to).unwrap()
}

fn once(mut spec: StrategySpec) -> StrategySpec {
    spec.management.max_trades_per_day = Some(1);
    spec
}

/// Average true range at the breakout: (13 x 4 + 16) / 14 = 4.857, so the stop is floor(1012 - 9.71) = 1002 and
/// the target 1032. Risk per unit is 10 plus 6 of costs (spread 2, slippage 2, commission 2), so 1 percent of
/// 100,000 buys floor(1000 / 16) = 62 units. Entry is the next open plus spread and slippage: 1015.
#[test]
fn a_known_signal_gives_exactly_the_expected_win() {
    let out = tell(&once(breakout()), &[1015, 1020, 1034, 1034, 1034]);
    assert_eq!((out.trades.len(), out.entry_orders, out.filled_entries), (1, 1, 1));
    let t = &out.trades[0];
    let start = utc(2026, 6, 15, 12, 0);
    assert_eq!((t.direction, t.qty, t.entry_price, t.exit_price), (Direction::Long, 62.0, 1015.0, 1032.0));
    assert_eq!((t.stop_loss, t.take_profit, t.exit_reason), (Some(1002.0), Some(1032.0), ExitReason::Target));
    assert_eq!(t.entry_at, start + 31 * MINUTE, "filled at the open of the bar after the signal");
    assert!(t.exit_at >= start + 33 * MINUTE && t.exit_at <= start + 34 * MINUTE);
    // 17 points x 62, minus 1 per unit and side.
    assert_eq!((t.gross_micros, t.commission_micros, t.net_micros), (1054 * USD, 124 * USD, 930 * USD));
    // A stop-out would have cost 1015 - 1001 + 2 = 16 per unit, 992, which is within the 1,000 allowed.
    assert_eq!(t.risk_micros, Some(992 * USD));
    assert!((t.r.unwrap() - 0.9375).abs() < 1e-6);
    assert_eq!((t.source, t.provenance, t.market_session), (TradeSource::Backtest, Provenance::Imported, SessionName::LondonNewYork));
    assert!(t.wave_state.is_some() && t.evidence_score.is_some() && t.dataset_id.as_deref() == Some("d1"));
    assert_eq!(out.equity.last().unwrap().equity_micros, BALANCE + 930 * USD);
}

#[test]
fn a_known_signal_gives_exactly_the_expected_loss() {
    let out = tell(&once(breakout()), &[1010, 1000, 1000]);
    let t = &out.trades[0];
    assert_eq!((t.exit_price, t.exit_reason, t.net_micros, t.r), (1001.0, ExitReason::Stop, -992 * USD, Some(-1.0)));
}

#[test]
fn trades_per_day_and_one_position_at_a_time() {
    let path: Vec<i64> = (0..40).map(|i| 1015 + 5 * i).collect();
    assert_eq!(tell(&once(breakout()), &path).trades.len(), 1);
    let many = tell(&breakout(), &path).trades;
    assert!(many.len() > 1);
    assert!(many.windows(2).all(|w| w[1].entry_at >= w[0].exit_at), "positions never overlap");
}

#[test]
fn management_rules() {
    let mut spec = once(breakout());
    spec.target = TargetRule::RMultiple { r: 20.0 };
    // Time stop: held for 3 bars, closed at the open of the next.
    spec.management.time_stop_bars = Some(3);
    let out = tell(&spec, &[1013, 1014, 1015, 1016, 1017]);
    let t = &out.trades[0];
    assert_eq!((t.exit_reason, t.exit_at - t.entry_at), (ExitReason::TimeStop, 3 * MINUTE));
    assert_eq!(t.exit_price, 1014.0, "bid 1015 minus one tick");

    // Breakeven after 1R (13 points above 1015): the fall then stops out at the entry price, minus slippage.
    spec.management = Management { breakeven_at_r: Some(1.0), trail_atr: None, time_stop_bars: None, max_trades_per_day: Some(1) };
    let t = &tell(&spec, &[1020, 1030, 1020, 1000, 990]).trades[0];
    assert_eq!((t.exit_price, t.exit_reason), (1014.0, ExitReason::Trail), "the broker calls any improved stop a trailing one");
    let t = &tell(&spec, &[1020, 1024, 1020, 1000, 990]).trades[0];
    assert_eq!(t.exit_price, 1001.0, "one R was not reached, so the first stop stands");

    // Trailing: only ever tighter, so the exit is above the entry although price falls through everything.
    spec.management = Management { breakeven_at_r: None, trail_atr: Some(1.0), time_stop_bars: None, max_trades_per_day: Some(1) };
    let t = &tell(&spec, &[1020, 1030, 1040, 1050, 1046, 1000, 900]).trades[0];
    assert_eq!(t.exit_reason, ExitReason::Trail);
    assert!(t.exit_price > 1035.0, "{}", t.exit_price);
    assert_eq!(t.risk_micros, Some(992 * USD), "R still refers to the first stop");
}

#[test]
fn open_positions_are_settled_at_the_end_and_marked() {
    let t = &tell(&once(breakout()), &[1015, 1016]).trades[0];
    assert_eq!(t.exit_reason, ExitReason::SessionEnd);
}

#[test]
fn signals_too_small_to_size_are_skipped_and_counted() {
    let bars = story(&[1015, 1016]);
    let ctx = context(bars.clone());
    let q = quick(&ctx, &breakout(), &costs(), 1_000 * USD).unwrap();
    assert!(q.trades.is_empty() && q.signals > 0);
    assert!(q.warnings.iter().any(|w| w.contains("smallest order")), "{:?}", q.warnings);
}

#[test]
fn sizing_rounds_down_and_respects_limits() {
    let i = instrument();
    let size = |equity, pct, ticks| lane::size_steps(&i, equity, pct, ticks, 1000.0, 6 * USD);
    assert_eq!(size(BALANCE, 1.0, 10), 62);
    assert_eq!(size(16 * 100 * USD, 1.0, 10), 1);
    assert_eq!(size(16 * 100 * USD - 100, 1.0, 10), 0);
    assert_eq!(size(i64::MAX / 2, 100.0, 1), 10_000);
    assert_eq!(size(-5, 1.0, 10), 0);
    assert_eq!(size(BALANCE, f64::NAN, 10), 0);
}

#[test]
fn warm_up_bars_do_not_trade() {
    let bars = noise(3_000, 5);
    let (from, to) = (bars[1_500].t, bars[2_500].t);
    let out = run(&context(bars), &breakout(), &costs(), BALANCE, from, to).unwrap();
    assert!(!out.trades.is_empty());
    assert_eq!(out.bars, 1_000);
    assert!(out.trades.iter().all(|t| t.entry_at >= from && t.exit_at <= to));
}

#[test]
fn the_future_does_not_change_the_past() {
    let bars = noise(6_000, 8);
    let from = bars[0].t;
    let mut spec = breakout();
    spec.management.trail_atr = Some(2.5);
    let all = run(&context(bars.clone()), &spec, &costs(), BALANCE, from, i64::MAX).unwrap().trades;
    assert!(all.len() > 30, "{}", all.len());
    for k in [5, all.len() / 2, all.len() - 2] {
        let cut = bars.partition_point(|b| b.t <= all[k].exit_at) + 1;
        let short = run(&context(bars[..cut].to_vec()), &spec, &costs(), BALANCE, from, i64::MAX).unwrap().trades;
        assert_eq!(short[..=k], all[..=k], "cut after trade {k}");
    }
}

#[test]
fn bad_input_gives_errors_not_panics() {
    let ctx = context(noise(200, 1));
    let from = ctx.dataset.bars[0].t;
    let go = |ctx: &RunContext, spec: &StrategySpec, c: &BrokerConfig, b, from, to| run(ctx, spec, c, b, from, to).unwrap_err();
    assert!(go(&context(vec![]), &breakout(), &costs(), BALANCE, 0, 1).hint.is_some());
    go(&ctx, &breakout(), &costs(), 0, from, i64::MAX);
    go(&ctx, &breakout(), &costs(), BALANCE, 10, 10);
    go(&ctx, &breakout(), &costs(), BALANCE, i64::MIN, i64::MIN + 5);
    go(&ctx, &breakout(), &BrokerConfig { commission_factor: f64::NAN, ..costs() }, BALANCE, from, i64::MAX);
    let mut s = breakout();
    s.risk_pct = f64::INFINITY;
    go(&ctx, &s, &costs(), BALANCE, from, i64::MAX);
    s = breakout();
    s.stop = StopRule::Atr { tf: Tf::M1, multiple: -1.0 };
    go(&ctx, &s, &costs(), BALANCE, from, i64::MAX);
    // One bar, and a history full of holes, are thin but legal.
    assert!(run(&context(noise(1, 1)), &breakout(), &costs(), BALANCE, i64::MIN, i64::MAX).unwrap().trades.is_empty());
    let holes: Vec<Bar> = noise(4_000, 2).into_iter().enumerate().filter(|(i, _)| i % 7 != 0 && i % 500 > 60).map(|(_, b)| b).collect();
    run(&context(holes), &breakout(), &costs(), BALANCE, i64::MIN, i64::MAX).unwrap();
}

// ---------------------------------------------------------------------------------------------- experiments

fn config() -> ExperimentConfig {
    ExperimentConfig {
        name: "Test".into(),
        hypothesis: "Breakouts continue.".into(),
        strategy: breakout(),
        dataset_id: "d1".into(),
        starting_balance_micros: BALANCE,
        costs: costs(),
        split: SplitConfig { embargo_bars: 60, ..Default::default() },
        walk_forward: Some(WalkForwardConfig { folds: 3, train_ratio: 2.0, anchored: false }),
        sweep: vec![],
        ablation: true,
        cost_stress: true,
        baselines: true,
        monte_carlo: Some(MonteCarloConfig { runs: 200, block: 5 }),
        seed: 7,
    }
}

fn axis(path: &str, values: &[f64]) -> SweepAxis {
    SweepAxis { path: path.into(), label: path.into(), values: values.to_vec() }
}

fn finish(ctx: &RunContext, c: ExperimentConfig) -> Experiment {
    let e = plan(ctx, c, "e1", "test", 0, 0, 1).unwrap();
    let total = e.progress.total;
    let mut job = Job::new(ctx.clone(), e).unwrap();
    let mut steps = 0;
    while !job.advance(1, 2) {
        steps += 1;
        assert_eq!(job.experiment.progress.done, steps);
        assert!(!job.experiment.progress.label.is_empty() && steps < total);
    }
    assert_eq!(job.experiment.status, JobStatus::Done, "{:?}", job.experiment.error);
    assert_eq!((job.experiment.progress.done, steps + 1), (total, total));
    job.experiment
}

#[test]
fn an_experiment_is_complete_and_repeats_exactly() {
    let ctx = context(noise(9_000, 3));
    let mut c = config();
    c.sweep = vec![axis("target.r", &[1.0, 2.0, 3.0])];
    let mut a = finish(&ctx, c.clone());
    let b = finish(&ctx, c.clone());
    assert_eq!((&a.result_hash, &a.config_hash), (&b.result_hash, &b.config_hash));
    c.seed += 1;
    assert_ne!(finish(&ctx, c).result_hash, a.result_hash);

    let r = a.report.as_ref().unwrap();
    assert_eq!(r.segments.len(), 2);
    assert_eq!(r.walk_forward.iter().filter(|s| s.name.ends_with("test")).count(), 3);
    assert_eq!((r.cost_stress.len(), r.baselines.len()), (5, 4));
    let sweep = r.sweep.as_ref().unwrap();
    assert_eq!((sweep.cells.len(), sweep.trials), (3, 3));
    // The cell that equals the strategy as written gives the same numbers as the training run.
    assert_eq!(sweep.cells[1].net_micros, r.segments[0].stats.net_micros);
    assert_eq!(r.trades.len() as u32, r.segments[0].stats.n + r.segments[1].stats.n);
    let both = &r.cost_stress[3];
    assert!(both.stats.net_micros < r.segments.iter().map(|s| s.stats.net_micros).sum(), "more cost, less money");

    reproduce(&ctx, &mut a, 5).unwrap();
    assert!(a.reproduction.as_ref().unwrap().equal);
    open_holdout(&ctx, &mut a, 6).unwrap();
    assert!(a.reproduction.is_none());
    // Whoever already repeated the run has to see why that no longer counts.
    assert!(gate(&a, 0).checks.iter().any(|c| c.id == "reproduced" && c.pass.is_none() && c.detail.contains("since the holdout was opened")));
    reproduce(&ctx, &mut a, 7).unwrap();
    assert!(a.reproduction.as_ref().unwrap().equal);
    assert_eq!(a.holdout.times_opened, 1, "a rerun is not another look");
    // An edited record is caught.
    a.report.as_mut().unwrap().trades[0].net_micros += 1;
    reproduce(&ctx, &mut a, 8).unwrap();
    assert!(!a.reproduction.as_ref().unwrap().equal);
    let text = manifest(&a);
    for part in ["e1", "Breakouts continue.", &a.config_hash, &a.dataset_hash, "\"seed\": 7", "holdout", "DIFFERENT"] {
        assert!(text.contains(part), "{part}");
    }
}

#[test]
fn nothing_from_the_holdout_leaks_before_it_is_opened() {
    let bars = noise(6_000, 4);
    let ctx = context(bars.clone());
    let mut c = config();
    c.sweep = vec![axis("target.r", &[1.0, 2.0])];
    let mut e = finish(&ctx, c.clone());
    let first = e.holdout.from;
    let r = e.report.as_ref().unwrap();
    assert!(e.holdout.sealed && e.holdout.result.is_none());
    assert!(r.trades.iter().all(|t| t.exit_at < first) && r.equity.iter().all(|p| p.t <= first));
    assert!(r.segments.iter().chain(&r.walk_forward).all(|s| s.to < first && s.name != "holdout"));

    // The strongest form: replace every holdout bar and nothing in the report may move.
    let wild: Vec<Bar> = bars.iter().map(|b| if b.t < first { *b } else { Bar { o: 50_000, h: 90_000, l: 10, c: 50_000, ..*b } }).collect();
    let other = finish(&context(wild), c);
    assert_eq!(other.report, e.report);
    assert_eq!(other.result_hash, e.result_hash);

    assert!(open_holdout(&ctx, &mut plan(&ctx, config(), "q", "", 0, 0, 1).unwrap(), 9).is_err(), "not before it has run");
    let before = e.result_hash.clone();
    open_holdout(&ctx, &mut e, 9).unwrap();
    assert_eq!((e.holdout.sealed, e.holdout.opened_at, e.holdout.times_opened), (false, Some(9), 1));
    assert!(e.holdout.result.is_some() && e.result_hash != before);
    assert_eq!(e.report.as_ref().unwrap().segments.last().unwrap().name, "holdout");
    assert!(open_holdout(&ctx, &mut e, 10).is_err(), "only once");
}

#[test]
fn embargo_bars_are_removed_at_each_boundary() {
    let bars = noise(5_000, 1);
    let mut c = config();
    c.walk_forward = Some(WalkForwardConfig { folds: 3, train_ratio: 2.0, anchored: true });
    let l = layout::layout(&bars, Tf::M1, &c).unwrap();
    let ix = |t: Ms| bars.partition_point(|b| b.t < t);
    assert_eq!((ix(l.train.0), ix(l.train.1)), (0, 3_000 - 60));
    assert_eq!((ix(l.validation.0), ix(l.validation.1)), (3_000, 4_000 - 60));
    assert_eq!((ix(l.holdout.0), ix(l.holdout.1)), (4_000, 5_000));
    for f in &l.folds {
        assert_eq!(ix(f.test.0) - ix(f.train.1), 60);
        assert_eq!(f.train.0, bars[0].t);
        assert!(f.test.1 <= l.validation.1);
    }
    assert!(l.folds.windows(2).all(|w| w[0].test.1 == w[1].test.0));
}

#[test]
fn plan_explains_what_is_wrong() {
    let ctx = context(noise(5_000, 1));
    let fails = |change: &dyn Fn(&mut ExperimentConfig), needle: &str| {
        let mut c = config();
        change(&mut c);
        let e = plan(&ctx, c, "e", "v", 0, 0, 1).expect_err(needle);
        assert!(e.message.contains(needle) && e.hint.is_some(), "{needle}: {e:?}");
    };
    fails(&|c| c.split.holdout_pct = 10.0, "90.00 percent");
    fails(&|c| c.split.train_pct = f64::NAN, "share above zero");
    fails(&|c| c.split.embargo_bars = u32::MAX, "too little data");
    fails(&|c| c.sweep = vec![axis("target.r", &(1..=401).map(f64::from).collect::<Vec<_>>())], "401 combinations");
    fails(&|c| c.sweep = vec![axis("target.r", &[]); 1], "valid number");
    fails(&|c| c.sweep = vec![axis("nothing.here", &[1.0])], "invalid strategy");
    fails(&|c| c.sweep = (0..4).map(|i| axis(&format!("a{i}"), &[1.0])).collect(), "at most 3");
    fails(&|c| c.strategy.risk_pct = -1.0, "Risk per trade");
    fails(&|c| c.strategy.stop = StopRule::Atr { tf: Tf::M1, multiple: 0.0 }, "not valid");
    fails(&|c| c.dataset_id = "other".into(), "different dataset");
    fails(&|c| c.walk_forward = Some(WalkForwardConfig { folds: 1, train_ratio: 2.0, anchored: true }), "2 to 20");
    fails(&|c| c.monte_carlo = Some(MonteCarloConfig { runs: 0, block: 0 }), "Monte Carlo");
    assert!(plan(&context(noise(300, 1)), config(), "e", "v", 0, 0, 1).unwrap_err().message.contains("too little data"));
}

#[test]
fn changed_data_or_configuration_is_refused() {
    let ctx = context(noise(5_000, 1));
    let mut e = plan(&ctx, config(), "e", "v", 0, 0, 1).unwrap();
    e.config.seed = 99;
    assert!(Job::new(ctx.clone(), e).is_err());
    let e = plan(&ctx, config(), "e", "v", 0, 0, 1).unwrap();
    let mut other = ctx.clone();
    other.instrument.verified_at = None;
    assert!(Job::new(other.clone(), e.clone()).is_ok(), "a confirmation changes no number");
    other.instrument.tick_value_micros += 1;
    assert!(Job::new(other, e.clone()).err().unwrap().message.contains("specification"));
    let mut d = (*ctx.dataset).clone();
    d.meta.content_hash = "new".into();
    assert!(Job::new(RunContext { dataset: Arc::new(d), ..ctx }, e).is_err());
}

#[test]
fn random_entries_on_a_driftless_market_lose_about_their_costs() {
    let ctx = context(noise(30_000, 21));
    let mut c = config();
    c.strategy.stop = StopRule::Atr { tf: Tf::M1, multiple: 5.0 };
    (c.walk_forward, c.ablation, c.cost_stress, c.monte_carlo) = (None, false, false, None);
    let e = finish(&ctx, c);
    let r = e.report.unwrap();
    let random = r.baselines.iter().find(|b| b.name == baseline::RANDOM).unwrap();
    let ex = random.stats.expectancy_r.as_ref().unwrap();
    let base: u32 = r.segments.iter().map(|s| s.stats.n).sum();
    assert!((random.stats.n as f64 / base as f64 - 1.0).abs() < 0.25, "{} against {base} trades", random.stats.n);
    // A trade pays 2 spread, 1 to 2 slippage and 2 commission on a risk of 5 ranges plus those costs. The rest of
    // the loss is the pessimism of the broker (limits need a tick through, stop first), which is small.
    let risk = r.trades.iter().map(|t| t.risk_micros.unwrap() as f64 / t.qty / USD as f64).sum::<f64>() / r.trades.len() as f64;
    let cost = 5.6 / risk;
    assert!(ex.high < 0.0, "{ex:?}");
    assert!((ex.value + cost).abs() < 0.6 * cost, "average {:.4} R against costs of {cost:.4} R", ex.value);
    let idle = &r.baselines[0].stats;
    assert_eq!((idle.n, idle.net_micros), (0, 0));
    assert_eq!(r.baselines[1].stats.n, 2, "buy and hold: one position per part");
    assert!(r.baselines[3].stats.n > 20);
}

#[test]
fn a_sweep_on_noise_does_not_pass_the_gate() {
    for seed in [31, 32, 33] {
        let ctx = context(noise(12_000, seed));
        let mut c = config();
        c.sweep = vec![axis("target.r", &[1.0, 1.5, 2.0, 3.0]), axis("stop.multiple", &[1.0, 2.0, 3.0, 4.0])];
        (c.ablation, c.monte_carlo) = (false, None);
        // Without costs, so that luck gets its best chance.
        c.costs = BrokerConfig { spread_ticks: Some(0), slippage_ticks: 0, commission_factor: 0.0, ..costs() };
        let mut e = finish(&ctx, c);
        open_holdout(&ctx, &mut e, 3).unwrap();
        reproduce(&ctx, &mut e, 4).unwrap();
        let g = gate(&e, 100);
        assert_eq!(g.status, GateStatus::NotEligible);
        let s = e.report.unwrap().sweep.unwrap();
        assert!(s.best.is_some());
        assert!(s.adjusted_p.unwrap() > 0.05, "seed {seed}: {:?}", s.adjusted_p);
        assert!(s.deflated_sharpe.unwrap() < 0.95, "seed {seed}: {:?}", s.deflated_sharpe);
    }
}

/// An experiment in which every check passes, built by hand.
fn perfect() -> Experiment {
    let ctx = context(noise(5_000, 1));
    let mut e = plan(&ctx, config(), "e", "v", 0, 0, 1).unwrap();
    let est = |value: f64, low: f64, high: f64| Some(Estimate { value, low, high, n: 200, method: String::new() });
    let mut good = traddy_stats::perf(&[], &Default::default());
    (good.n, good.net_micros, good.expectancy_r) = (200, 5, est(0.3, 0.1, 0.5));
    let segment = |name: &str| SegmentResult { name: name.into(), from: 0, to: 1, stats: good.clone() };
    let variant = |name: &str, delta| VariantResult { name: name.into(), detail: String::new(), stats: good.clone(), delta_r: delta };
    let mut r: ExperimentReport = serde_json::from_value(serde_json::json!({
        "segments": [], "walk_forward": [], "walk_forward_total": null, "equity": [], "trades": [], "baselines": [], "ablation": [],
        "cost_stress": [], "sweep": null, "monte_carlo": null, "by_session": [], "by_regime": [], "by_month": [], "r_histogram": [],
        "false_wave_rate": null, "rejected_setups": 0, "rejected_that_would_have_won": null, "warnings": []
    }))
    .unwrap();
    r.segments = vec![segment("train"), segment("validation")];
    r.walk_forward = vec![segment("fold 1 test"), segment("fold 2 test"), segment("fold 3 test")];
    r.walk_forward_total = Some(good.clone());
    r.cost_stress = vec![variant(stress::BOTH, None)];
    r.baselines = vec![variant(baseline::RANDOM, est(-0.4, -0.6, -0.2))];
    e.report = Some(r);
    e.status = JobStatus::Done;
    e.result_hash = Some("h".into());
    e.reproduction = Some(Reproduction { at: 1, equal: true, first_hash: "h".into(), second_hash: "h".into() });
    (e.holdout.sealed, e.holdout.times_opened, e.holdout.result) = (false, 1, Some(good));
    e
}

#[test]
fn the_gate_needs_every_check() {
    let e = perfect();
    let g = gate(&e, 30);
    assert_eq!(g.status, GateStatus::Eligible, "{:#?}", g.checks);
    assert_eq!(gate(&e, 29).status, GateStatus::NotEligible);
    type Change = fn(&mut Experiment);
    let breaks: [(&str, Change); 16] = [
        ("real_data", |e| e.provenance = Provenance::Synthetic),
        ("data_quality", |e| e.data_verdict = Some(QualityVerdict::Degraded)),
        ("data_quality", |e| e.data_verdict = None),
        ("hypothesis", |e| e.config.hypothesis = "  ".into()),
        ("oos_trades", |e| e.report.as_mut().unwrap().walk_forward_total.as_mut().unwrap().n = 99),
        ("oos_expectancy", |e| e.report.as_mut().unwrap().walk_forward_total.as_mut().unwrap().expectancy_r.as_mut().unwrap().low = 0.0),
        ("costs", |e| e.report.as_mut().unwrap().cost_stress[0].stats.expectancy_r.as_mut().unwrap().value = -0.01),
        ("costs", |e| e.report.as_mut().unwrap().cost_stress.clear()),
        ("random", |e| e.report.as_mut().unwrap().baselines[0].delta_r.as_mut().unwrap().high = 0.01),
        ("walk_forward", |e| e.report.as_mut().unwrap().walk_forward[..2].iter_mut().for_each(|s| s.stats.net_micros = -1)),
        ("adjusted_p", |e| e.prior_trials = Some(400)),
        ("holdout", |e| e.holdout.times_opened = 2),
        ("holdout", |e| e.holdout.sealed = true),
        ("holdout", |e| e.holdout.result.as_mut().unwrap().net_micros = -1),
        ("reproduced", |e| e.reproduction.as_mut().unwrap().equal = false),
        ("reproduced", |e| e.result_hash = Some("other".into())),
    ];
    for (id, change) in breaks {
        let mut e = perfect();
        change(&mut e);
        let g = gate(&e, 30);
        assert_eq!(g.status, GateStatus::NotEligible, "{id}");
        assert!(g.checks.iter().all(|c| (c.id == id) == (c.pass != Some(true))), "{id}: {:#?}", g.checks);
    }
    // A sweep that prefers other values is evidence for another strategy.
    let mut e = perfect();
    e.config.sweep = vec![axis("target.r", &[2.0, 3.0])];
    let cell = |v: f64| SweepCell { values: vec![v], n: 50, net_micros: 1, expectancy_r: Some(0.1), profit_factor: None, max_drawdown_pct: 0.0, validation_r: None, validation_n: None };
    let sweep = SweepResult { axes: e.config.sweep.clone(), cells: vec![cell(2.0), cell(3.0)], best: Some(0), trials: 2, adjusted_p: Some(0.01), deflated_sharpe: None, neighbour_support_pct: None, note: String::new() };
    e.report.as_mut().unwrap().sweep = Some(sweep);
    assert_eq!(gate(&e, 30).status, GateStatus::Eligible);
    e.report.as_mut().unwrap().sweep.as_mut().unwrap().best = Some(1);
    assert_eq!(gate(&e, 30).status, GateStatus::NotEligible);
    // A person's promotion survives a recomputation only while everything still passes.
    let mut e = perfect();
    e.gate.status = GateStatus::Promoted;
    assert_eq!((gate(&e, 30).status, gate(&e, 0).status), (GateStatus::Promoted, GateStatus::NotEligible));
}

/// Built-in templates on a generated market: the parts fit together, waves are judged, and nothing passes.
#[test]
fn synthetic_markets_exercise_everything_and_never_pass() {
    let gold = traddy_market::registry::built_in().into_iter().find(|i| i.id == "XAUUSD").unwrap();
    let params = GenerateParams { instrument_id: gold.id.clone(), seed: 5, days: 25, start: None, name: None };
    let bars = traddy_market::synth::generate(&params, &gold).unwrap().bars;
    let mut data = dataset(bars, Provenance::Synthetic);
    data.meta.instrument_id = gold.id.clone();
    let mut signals = SignalConfig::draft();
    signals.approved = signals.required.clone();
    let ctx = RunContext { dataset: Arc::new(data), instrument: gold, signals, news: NewsIndex::default() };
    let mut traded = 0;
    for spec in traddy_strategy::templates(0) {
        let q = quick(&ctx, &spec, &BrokerConfig::default(), BALANCE).unwrap();
        assert!(!q.warnings.iter().any(|w| w.contains("paper broker reported")), "{}: {:?}", spec.name, q.warnings);
        assert!(q.trades.iter().all(|t| t.r.is_none_or(|r| r > -3.0)), "{}", spec.name);
        println!("{}: {} trades", spec.name, q.trades.len());
        traded += u32::from(!q.trades.is_empty());
    }
    assert!(traded >= 3, "only {traded} templates traded");
    let mut c = config();
    c.strategy = traddy_strategy::templates(0).remove(0);
    (c.costs, c.walk_forward) = (BrokerConfig::default(), None);
    let mut e = finish(&ctx, c);
    let r = e.report.as_ref().unwrap();
    println!("false waves {:?}\nmissed {:?} of {}\nablation {:?}", r.false_wave_rate, r.rejected_that_would_have_won, r.rejected_setups, r.ablation.iter().map(|a| &a.name).collect::<Vec<_>>());
    assert!(r.false_wave_rate.is_some());
    assert!(r.warnings.iter().any(|w| w.contains("synthetic")));
    open_holdout(&ctx, &mut e, 3).unwrap();
    reproduce(&ctx, &mut e, 4).unwrap();
    assert_eq!(gate(&e, 1_000).checks[0].pass, Some(false));
    assert_eq!(gate(&e, 1_000).status, GateStatus::NotEligible);
}

/// Draft rule cards are named only to a strategy whose rules rest on them.
#[test]
fn draft_cards_are_named_only_where_they_matter() {
    let mut ctx = context(noise(3_000, 9));
    ctx.signals = SignalConfig::draft();
    let said = |spec: &StrategySpec| quick(&ctx, spec, &costs(), BALANCE).unwrap().warnings.into_iter().find(|w| w.contains("still drafts"));
    let plain = breakout();
    assert_eq!(said(&plain), None);
    let swing = StrategySpec { stop: StopRule::Swing { tf: plain.base_tf, buffer_atr: 0.1 }, ..plain.clone() };
    assert_eq!(said(&swing).unwrap(), "These rule cards are still drafts: icc.swing.");
    let mut wave = plain;
    wave.entry_when = Rule { when: Condition::Wave { state: WaveState::WaveConfirmed }, ..wave.entry_when };
    assert!(said(&wave).unwrap().contains("icc.expiry"));
}

#[test]
fn monte_carlo_by_hand() {
    let ctx = context(noise(6_000, 9));
    let trades = run(&ctx, &breakout(), &costs(), BALANCE, 0, i64::MAX).unwrap().trades;
    let m = |runs, block| montecarlo::monte_carlo(&trades, BALANCE, &MonteCarloConfig { runs, block }, 1).unwrap();
    let a = m(300, 3);
    assert_eq!(a.p50.len(), trades.len().min(500) + 1);
    assert_eq!(a.p5[0], BALANCE);
    let last = a.p50.len() - 1;
    assert!(a.p5[last] < a.p50[last] && a.p50[last] < a.p95[last]);
    assert!(a.drawdown_p50_pct <= a.drawdown_p95_pct);
    // Whole-length blocks only rotate the trades, so every run ends at the same total.
    let whole = m(100, 100_000);
    let total = BALANCE + trades.iter().map(|t| t.net_micros).sum::<i64>();
    assert_eq!((whole.p5[last], whole.p95[last]), (total, total));
    assert!(montecarlo::monte_carlo(&trades[..1], BALANCE, &MonteCarloConfig { runs: 10, block: 1 }, 1).is_none());
}

/// Processor seconds of this thread, which other programs on the machine do not distort. Wall time elsewhere.
fn seconds() -> f64 {
    let read = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
    let ns = read.and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
    ns.map_or_else(|| std::time::UNIX_EPOCH.elapsed().map_or(0.0, |d| d.as_secs_f64()), |n| n / 1e9)
}

/// `cargo test -p traddy-research --release -- --ignored --nocapture speed`
#[test]
#[ignore = "a measurement, only meaningful in release"]
fn speed() {
    let ctx = context(noise(100_000, 1));
    let mut specs = vec![("breakout, 1 minute".to_string(), breakout())];
    specs.extend(traddy_strategy::templates(0).into_iter().map(|s| (s.name.clone(), s)));
    for (name, spec) in specs {
        let start = seconds();
        let out = run(&ctx, &spec, &costs(), BALANCE, i64::MIN / 2, i64::MAX).unwrap();
        let s = seconds() - start;
        println!("{name}: {s:.3} s, {:.0} bars per second, {} trades", 100_000.0 / s, out.trades.len());
    }
    let mut c = config();
    c.sweep = vec![axis("target.r", &(2..22).map(|i| i as f64 / 2.0).collect::<Vec<_>>()), axis("stop.multiple", &(2..22).map(|i| i as f64 / 2.0).collect::<Vec<_>>())];
    let start = seconds();
    let e = finish(&ctx, c);
    println!("full experiment with 400 combinations and 3 folds: {:.1} s in {} units, {} bars", seconds() - start, e.progress.total, e.bars_processed);
}
