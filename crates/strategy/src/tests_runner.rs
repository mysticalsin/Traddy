//! Rules on hand-made bars, then the real engine on long made-up markets.
use crate::testkit::*;
use crate::view::MarketView;
use crate::{StrategyRunner, templates};
use traddy_domain::*;

const TF: Tf = Tf::M15;

/// What the runner says at the last bar of a hand-made market, after seeing it bar by bar.
fn last(when: Condition, m: &Fake) -> Option<StrategySignal> {
    last_with(spec(TF, when), m, &NewsIndex::default())
}
fn last_with(s: StrategySpec, m: &Fake, news: &NewsIndex) -> Option<StrategySignal> {
    let mut r = StrategyRunner::new(s, &gold(), TF).unwrap();
    let all = m.bars(TF).to_vec();
    let mut out = None;
    for n in 1..=all.len() {
        let mut part = Fake::new(TF, all[..n].to_vec());
        part.swings = m.swings.iter().filter(|s| s.confirmed_at <= part.clock).cloned().collect();
        part.levels.clone_from(&m.levels);
        part.vwap = m.vwap;
        part.wave = m.wave.clone();
        out = r.step(&part, news);
    }
    out
}
fn dir(when: Condition, m: &Fake) -> Option<Direction> {
    last(when, m).map(|s| s.direction)
}

/// Twenty calm bars, then the given closes.
fn calm_then(tail: &[i64]) -> Fake {
    let mut cs: Vec<i64> = (0..20).map(|i| 1000 + (i % 2) * 4).collect();
    cs.extend(tail);
    Fake::new(TF, closes(TF, &cs))
}
fn open_t(i: i64) -> Ms {
    MONDAY + i * TF.ms()
}

use Condition::*;
use Direction::*;

#[test]
fn averages_need_the_right_side_and_enough_bars() {
    for kind in [MaKind::Ema, MaKind::Sma] {
        let side = |length| MaSide { tf: TF, kind, length };
        assert_eq!(dir(side(10), &calm_then(&[1100])), Some(Long));
        assert_eq!(dir(side(10), &calm_then(&[900])), Some(Short));
        assert_eq!(dir(side(21), &calm_then(&[1100])), Some(Long));
        assert_eq!(dir(side(22), &calm_then(&[1100])), None, "one bar short of an average");
    }
    let flat = Fake::new(TF, closes(TF, &[1000; 40]));
    assert_eq!(dir(MaSide { tf: TF, kind: MaKind::Ema, length: 10 }, &flat), None, "on the average is on neither side");
}

#[test]
fn a_cross_fires_on_its_own_bar_only() {
    for kind in [MaKind::Ema, MaKind::Sma] {
        let c = MaCross { tf: TF, kind, fast: 2, slow: 10 };
        let falling: Vec<i64> = (0..20).map(|i| 2000 - i * 10).collect();
        let with = |tail: &[i64]| Fake::new(TF, closes(TF, &[&falling[..], tail].concat()));
        assert_eq!(dir(c.clone(), &with(&[])), None);
        assert_eq!(dir(c.clone(), &with(&[2100])), Some(Long));
        assert_eq!(dir(c, &with(&[2100, 2110])), None);
    }
}

#[test]
fn rsi_is_mirrored_around_fifty() {
    let up = Fake::new(TF, closes(TF, &(0..20).map(|i| 1000 + i * 10).collect::<Vec<_>>()));
    let down = Fake::new(TF, closes(TF, &(0..20).map(|i| 1000 - i * 10).collect::<Vec<_>>()));
    let low = || Rsi { tf: TF, length: 14, is: Cmp::Below, value: 30.0 };
    assert_eq!(dir(low(), &down), Some(Long));
    assert_eq!(dir(low(), &up), Some(Short));
    assert_eq!(dir(Rsi { tf: TF, length: 14, is: Cmp::Above, value: 70.0 }, &up), Some(Long));
    assert_eq!(dir(low(), &calm_then(&[])), None);
    assert_eq!(dir(low(), &Fake::new(TF, closes(TF, &[1000; 40]))), None, "nothing moved, nothing is oversold");
}

#[test]
fn channel_ignores_its_own_bar_and_wicks() {
    let c = || Channel { tf: TF, length: 10 };
    // Calm bars reach 1005.
    assert_eq!(dir(c(), &calm_then(&[1006])), Some(Long));
    assert_eq!(dir(c(), &calm_then(&[1005])), None);
    assert_eq!(dir(c(), &calm_then(&[998])), Some(Short));
    let mut wick = calm_then(&[1003]);
    wick.bars.get_mut(&TF).unwrap().last_mut().unwrap().h = 1200;
    assert_eq!(dir(c(), &wick), None);
}

#[test]
fn a_break_needs_a_confirmed_swing_a_body_and_happens_once() {
    let c = |n| BreakOfStructure { tf: TF, within_bars: n };
    let with = |tail: &[i64], confirmed: i64| calm_then(tail).swing(SwingKind::High, open_t(5), 1050, open_t(confirmed));
    assert_eq!(dir(c(1), &with(&[1060], 10)), Some(Long));
    assert_eq!(dir(c(1), &with(&[1050], 10)), None, "touching is not breaking");
    assert_eq!(dir(c(1), &with(&[1060], 22)), None, "the swing was not confirmed yet");
    assert_eq!(dir(c(1), &with(&[1060, 1070], 10)), None, "the break was one bar ago");
    assert_eq!(dir(c(2), &with(&[1060, 1070], 10)), Some(Long));
    assert_eq!(dir(c(1), &with(&[1060, 1040, 1060], 10)), None, "a swing breaks once");
    let low = calm_then(&[940]).swing(SwingKind::Low, open_t(5), 950, open_t(10));
    assert_eq!(dir(c(1), &low), Some(Short));
}

#[test]
fn retracement_is_measured_on_the_last_leg() {
    let c = Retrace { tf: TF, min_frac: 0.4, max_frac: 0.6 };
    let up = |close| calm_then(&[close]).swing(SwingKind::Low, open_t(2), 1000, open_t(4)).swing(SwingKind::High, open_t(6), 1100, open_t(8));
    assert_eq!(dir(c.clone(), &up(1050)), Some(Long));
    assert_eq!(dir(c.clone(), &up(1060)), Some(Long), "limits count");
    assert_eq!(dir(c.clone(), &up(1061)), None);
    assert_eq!(dir(c.clone(), &up(1039)), None);
    let down = calm_then(&[1050]).swing(SwingKind::High, open_t(2), 1100, open_t(4)).swing(SwingKind::Low, open_t(6), 1000, open_t(8));
    assert_eq!(dir(c.clone(), &down), Some(Short));
    assert_eq!(dir(c, &calm_then(&[1050])), None, "no leg, no answer");
}

#[test]
fn level_reactions_mirror_and_age() {
    let c = |kinds: Vec<LevelKind>| LevelReaction { kinds, reactions: vec![TouchKind::Rejection], within_bars: 2 };
    let at = |kind, ticks, bars_ago: i64, touch| calm_then(&[1000]).level(kind, ticks, Some((open_t(21 - bars_ago), touch)));
    use LevelKind::*;
    use TouchKind::*;
    assert_eq!(dir(c(vec![PriorDayLow]), &at(PriorDayLow, 990, 0, Rejection)), Some(Long));
    assert_eq!(dir(c(vec![PriorDayLow]), &at(PriorDayHigh, 1010, 0, Rejection)), Some(Short));
    assert_eq!(dir(c(vec![PriorDayLow]), &at(PriorDayLow, 1010, 0, Rejection)), None, "price ended below the low");
    assert_eq!(dir(c(vec![PriorDayLow]), &at(PriorDayLow, 990, 1, Rejection)), Some(Long));
    assert_eq!(dir(c(vec![PriorDayLow]), &at(PriorDayLow, 990, 2, Rejection)), None, "too long ago");
    assert_eq!(dir(c(vec![PriorDayLow]), &at(PriorDayLow, 990, 0, Break)), None);
    assert_eq!(dir(c(vec![SwingLow]), &at(PriorDayLow, 990, 0, Rejection)), None);
}

#[test]
fn wave_must_have_come_far_enough_in_the_same_direction() {
    let c = || Wave { state: WaveState::ContinuationPending };
    let mut m = calm_then(&[1000]);
    for (state, want) in [
        (WaveState::Unknown, None),
        (WaveState::Abstain, None),
        (WaveState::CorrectionObserved, None),
        (WaveState::ContinuationPending, Some(Short)),
        (WaveState::WaveConfirmed, Some(Short)),
    ] {
        m.wave.state = state;
        m.wave.direction = Some(Short);
        assert_eq!(dir(c(), &m), want, "{state:?}");
    }
    m.wave.direction = None;
    assert_eq!(dir(c(), &m), None);
}

#[test]
fn vwap_needs_volume() {
    let mut m = calm_then(&[1000]);
    assert_eq!(dir(VwapSide {}, &m), None);
    m.vwap = Some(9.90);
    assert_eq!(dir(VwapSide {}, &m), Some(Long));
    m.vwap = Some(10.10);
    assert_eq!(dir(VwapSide {}, &m), Some(Short));
}

/// For conditions without a direction: long only.
fn long_only(when: Condition, m: &Fake, news: &NewsIndex) -> bool {
    last_with(StrategySpec { side: SideFilter::Long, ..spec(TF, when) }, m, news).is_some()
}

#[test]
fn volatility_rank_and_efficiency() {
    let none = NewsIndex::default();
    // Ranges grow all the time, so the last bar is the most volatile one.
    let growing = Fake::new(TF, (0..140).map(|i| bar(TF, i, 5000, 5010 + i, 4990 - i, 5000)).collect());
    let rank = |a, b| AtrRank { tf: TF, min_pct: a, max_pct: b };
    assert!(long_only(rank(90.0, 100.0), &growing, &none));
    assert!(!long_only(rank(0.0, 89.0), &growing, &none));
    let short = Fake::new(TF, growing.bars[&TF][..100].to_vec());
    assert!(!long_only(rank(0.0, 100.0), &short, &none), "no rank before 114 bars");

    let e = |min| Efficiency { tf: TF, length: 10, min };
    let straight = Fake::new(TF, closes(TF, &(0..30).map(|i| 1000 + i * 5).collect::<Vec<_>>()));
    assert!(long_only(e(1.0), &straight, &none));
    assert!(!long_only(e(0.5), &calm_then(&[]), &none));
    assert!(!long_only(e(0.01), &Fake::new(TF, closes(TF, &[1000; 40])), &none), "flat market divides by nothing");
}

#[test]
fn sessions_use_the_close_of_the_bar() {
    let none = NewsIndex::default();
    let london = || SessionIn { sessions: vec![SessionName::London] };
    let ending = |t: Ms| {
        let mut m = calm_then(&[1000]);
        let shift = t - m.clock;
        m.bars.get_mut(&TF).unwrap().iter_mut().for_each(|b| b.t += shift);
        m.clock = t;
        m
    };
    assert!(long_only(london(), &ending(utc(2026, 6, 15, 7, 0)), &none), "the trade is placed as London opens");
    assert!(!long_only(london(), &ending(utc(2026, 6, 15, 6, 45)), &none));
    assert!(!long_only(london(), &ending(utc(2026, 6, 15, 12, 0)), &none), "New York has opened");
    // 12:00 UTC the week the United States has changed clocks and Europe has not, and the week before.
    assert!(!long_only(london(), &ending(utc(2026, 3, 10, 12, 0)), &none));
    assert!(long_only(london(), &ending(utc(2026, 3, 3, 12, 0)), &none));
}

#[test]
fn news_blocks_and_an_unknown_calendar_blocks_too() {
    let m = calm_then(&[1000]);
    let c = || NewsClear { minutes_before: 30, minutes_after: 10, min_impact: Impact::High };
    let event = |min: i64, impact| {
        let e = NewsRef { event_id: "e".into(), at: m.clock + min * MINUTE, title: "CPI".into(), impact, currency: "USD".into() };
        NewsIndex::new(vec![e], Some((0, i64::MAX)))
    };
    assert!(long_only(c(), &m, &event(31, Impact::High)));
    assert!(!long_only(c(), &m, &event(30, Impact::High)));
    assert!(!long_only(c(), &m, &event(-10, Impact::High)));
    assert!(long_only(c(), &m, &event(-11, Impact::High)));
    assert!(long_only(c(), &m, &event(5, Impact::Medium)));
    assert!(!long_only(c(), &m, &NewsIndex::default()));
    let not = Not { rule: Box::new(rule("n", c())) };
    assert!(!long_only(not, &m, &NewsIndex::default()), "unknown stays unknown under not");
}

#[test]
fn candle_patterns() {
    let with = |p: (i64, i64, i64, i64), b: (i64, i64, i64, i64)| {
        let mut bars = closes(TF, &(0..20).map(|i| 1000 + (i % 2) * 4).collect::<Vec<_>>());
        bars.push(bar(TF, 20, p.0, p.1, p.2, p.3));
        bars.push(bar(TF, 21, b.0, b.1, b.2, b.3));
        Fake::new(TF, bars)
    };
    let c = |pattern| Candle { tf: TF, pattern };
    use CandlePattern::*;
    let p = (1010, 1012, 998, 1000);
    assert_eq!(dir(c(StrongBody), &with(p, (1000, 1010, 1000, 1006))), Some(Long));
    assert_eq!(dir(c(StrongBody), &with(p, (1000, 1010, 1000, 1005))), None);
    assert_eq!(dir(c(StrongBody), &with(p, (1010, 1010, 1000, 1004))), Some(Short));
    assert_eq!(dir(c(StrongBody), &with(p, (1000, 1000, 1000, 1000))), None, "a bar without range has no body");
    assert_eq!(dir(c(Engulfing), &with(p, (1000, 1013, 999, 1011))), Some(Long));
    assert_eq!(dir(c(Engulfing), &with(p, (1000, 1013, 999, 1009))), None);
    assert_eq!(dir(c(Engulfing), &with((1000, 1012, 998, 1010), (1010, 1012, 990, 999))), Some(Short));
    assert_eq!(dir(c(RejectionWick), &with(p, (1010, 1012, 990, 1012))), Some(Long));
    assert_eq!(dir(c(RejectionWick), &with(p, (1010, 1030, 1008, 1008))), Some(Short));
    assert_eq!(dir(c(RejectionWick), &with(p, (1000, 1010, 995, 1010))), None);
    let none = NewsIndex::default();
    assert!(long_only(c(InsideBar), &with(p, (1005, 1012, 998, 1001)), &none));
    assert!(!long_only(c(InsideBar), &with(p, (1005, 1013, 998, 1001)), &none));
}

#[test]
fn groups_and_unknown_answers() {
    let up = || rule("up", MaSide { tf: TF, kind: MaKind::Sma, length: 5 });
    let early = || rule("early", MaSide { tf: TF, kind: MaKind::Sma, length: 400 });
    let m = calm_then(&[1100]);
    assert_eq!(dir(Any { rules: vec![early(), up()] }, &m), Some(Long));
    assert_eq!(dir(All { rules: vec![early(), up()] }, &m), None);
    assert_eq!(dir(Not { rule: Box::new(early()) }, &m), None, "not enough bars is not a no");
    assert_eq!(dir(Not { rule: Box::new(up()) }, &m), Some(Short), "not above holds for the short's mirror");
    let s = last(All { rules: vec![up(), rule("not", Not { rule: Box::new(rule("inner", Candle { tf: TF, pattern: CandlePattern::InsideBar })) })] }, &m).unwrap();
    assert_eq!(s.rule_ids, ["root", "up", "not"]);
}

#[test]
fn prices_are_on_the_grid_and_the_right_side() {
    let when = || MaSide { tf: TF, kind: MaKind::Sma, length: 5 };
    let g = gold();
    // True ranges: 2 on the first bar, 6 on the calm ones, 1101 - 1003 = 98 on the last. Average of the first
    // 14, then Wilder's smoothing.
    let s = last(when(), &calm_then(&[1100])).unwrap();
    let atr = [6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 98.0].iter().fold((2.0 + 13.0 * 6.0) / 14.0, |a: f64, r| a + (r - a) / 14.0);
    assert_eq!(g.to_ticks(s.entry), 1100);
    assert_eq!(g.to_ticks(s.stop), (1100.0 - 2.0 * atr).floor() as i64);
    assert_eq!(g.to_ticks(s.target), 1100 + 2 * (1100 - g.to_ticks(s.stop)));
    assert_eq!(s.at, MONDAY + 21 * TF.ms());

    let with = |f: &dyn Fn(&mut StrategySpec), m: &Fake| {
        let mut s = spec(TF, when());
        f(&mut s);
        last_with(s, m, &NewsIndex::default())
    };
    let low = |t| calm_then(&[1100]).swing(SwingKind::Low, open_t(5), t, open_t(8));
    let swing = |s: &mut StrategySpec| s.stop = StopRule::Swing { tf: TF, buffer_atr: 0.0 };
    assert_eq!(g.to_ticks(with(&swing, &low(1098)).unwrap().stop), 1098);
    assert!(with(&swing, &low(1099)).is_none(), "one tick is too close");
    assert!(with(&swing, &low(1100)).is_none());
    assert!(with(&swing, &low(1150)).is_none(), "a stop above a long entry");
    assert!(with(&swing, &calm_then(&[1100])).is_none(), "no swing, no stop");
    assert!(with(&|s| s.stop = StopRule::Atr { tf: TF, multiple: 50.0 }, &calm_then(&[1100])).is_some());
    let flat = |s: &mut StrategySpec| s.entry_when = rule("x", Not { rule: Box::new(rule("y", when())) });
    assert!(with(&flat, &Fake::new(TF, (0..30).map(|i| bar(TF, i, 1000, 1000, 1000, 1000)).collect())).is_none(), "no range, no stop");

    // Limit below the close, stop order above it, both measured from the entry.
    let l = with(&|s| s.entry = EntryRule::Limit { offset_atr: 1.0, expires_bars: 3 }, &calm_then(&[1100])).unwrap();
    assert_eq!(g.to_ticks(l.entry), (1100.0 - atr).floor() as i64);
    let e = with(&|s| s.entry = EntryRule::Stop { offset_atr: 1.0, expires_bars: 3 }, &calm_then(&[1100])).unwrap();
    assert_eq!(g.to_ticks(e.entry), (1100.0 + atr).ceil() as i64);

    // The nearest level at least 1R away wins; nearer ones and broken ones do not count.
    let next = |s: &mut StrategySpec| {
        swing(s);
        s.target = TargetRule::NextLevel { min_r: 1.0 };
    };
    let mut m = low(1090).level(LevelKind::RoundNumber, 1105, None).level(LevelKind::Manual, 1112, None).level(LevelKind::PriorDayHigh, 1120, None);
    m.levels[1].status = LevelStatus::Broken;
    assert_eq!(g.to_ticks(with(&next, &m).unwrap().target), 1120);
    m.levels.clear();
    assert_eq!(g.to_ticks(with(&next, &m).unwrap().target), 1110);
}

#[test]
fn wave_stop_uses_the_correction_of_the_same_wave() {
    let mut m = calm_then(&[1100]);
    m.wave.state = WaveState::WaveConfirmed;
    m.wave.direction = Some(Long);
    let mut s = spec(TF, Wave { state: WaveState::WaveConfirmed });
    s.stop = StopRule::WaveCorrection { buffer_atr: 0.0 };
    assert!(last_with(s.clone(), &m, &NewsIndex::default()).is_none(), "no leg, no stop");
    m.wave.leg = Some(WaveLeg {
        direction: Long,
        origin_t: 0,
        origin_price: 9.0,
        broken_swing_t: 0,
        broken_swing_price: 10.0,
        indication_at: 0,
        indication_close: 10.5,
        extreme_t: 0,
        extreme_price: 10.9,
        correction_t: Some(0),
        correction_price: Some(10.4),
        retrace_frac: Some(0.3),
        trigger_price: Some(10.8),
        confirmed_at: None,
        confirmed_close: None,
        invalidation_price: 9.0,
        expires_at: None,
    });
    assert_eq!(last_with(s.clone(), &m, &NewsIndex::default()).unwrap().stop, 10.4);
    s.stop = StopRule::WaveCorrection { buffer_atr: 0.5 };
    assert_eq!(last_with(s, &m, &NewsIndex::default()).unwrap().stop, 10.35, "half of the wave's own ATR of 0.10");
}

#[test]
fn undecided_late_and_repeated_bars_give_nothing() {
    // One rule for each side, joined so that both directions hold.
    let both = Any { rules: vec![rule("a", MaSide { tf: TF, kind: MaKind::Sma, length: 5 }), rule("b", Not { rule: Box::new(rule("c", MaSide { tf: TF, kind: MaKind::Sma, length: 5 })) })] };
    assert_eq!(dir(both, &calm_then(&[1100])), None);

    let m = calm_then(&[1100]);
    let s = || spec(TF, MaSide { tf: TF, kind: MaKind::Sma, length: 5 });
    let mut r = StrategyRunner::new(s(), &gold(), TF).unwrap();
    let none = NewsIndex::default();
    assert!(r.step(&m, &none).is_some());
    assert!(r.step(&m, &none).is_none(), "the same bar cannot fire twice");
    let mut late = calm_then(&[1100]);
    late.clock += 2 * DAY;
    assert!(StrategyRunner::new(s(), &gold(), TF).unwrap().step(&late, &none).is_none(), "a price from before the weekend");
    assert!(StrategyRunner::new(s(), &gold(), TF).unwrap().step(&Fake::new(TF, vec![]), &none).is_none());
    assert!(StrategyRunner::new(s(), &gold(), TF).unwrap().step(&Fake::new(TF, vec![bar(TF, 0, 5, 6, 4, 5)]), &none).is_none());
    assert_eq!(last_with(StrategySpec { side: SideFilter::Short, ..s() }, &m, &none), None);
}

#[test]
fn trace_explains_and_agrees_with_the_signal() {
    let m = calm_then(&[1100]);
    let none = NewsIndex::default();
    let when = All { rules: vec![rule("up", MaSide { tf: TF, kind: MaKind::Sma, length: 5 }), rule("rsi", Rsi { tf: TF, length: 200, is: Cmp::Above, value: 50.0 })] };
    let mut r = StrategyRunner::new(spec(TF, when), &gold(), TF).unwrap();
    assert!(r.step(&m, &none).is_none());
    let t = r.trace_view(Long, &m, &none);
    assert!(!t.fired && t.signal.is_none());
    assert_eq!(t.rules.iter().map(|x| (x.rule_id.as_str(), x.depth, x.pass)).collect::<Vec<_>>(), [("root", 0, false), ("up", 1, true), ("rsi", 1, false)]);
    assert!(t.rules[1].observed.contains("11.00") && t.rules[2].observed.contains("Not enough"));
    let mut r = StrategyRunner::new(spec(TF, MaSide { tf: TF, kind: MaKind::Sma, length: 5 }), &gold(), TF).unwrap();
    let s = r.step(&m, &none);
    assert_eq!(r.trace_view(Long, &m, &none).signal, s);
    assert!(!r.trace_view(Short, &m, &none).fired);
}

#[test]
fn a_strategy_that_cannot_run_is_refused_in_words() {
    let s = spec(TF, MaSide { tf: TF, kind: MaKind::Sma, length: 5 });
    let e = StrategyRunner::new(s.clone(), &gold(), Tf::H1).err().unwrap();
    assert!(e.message.contains("1 hour") && e.hint.is_some(), "{e}");
    assert!(StrategyRunner::new(StrategySpec { risk_pct: f64::NAN, ..s.clone() }, &gold(), TF).is_err());
    assert!(StrategyRunner::new(s, &Instrument { tick_size: 0.0, ..gold() }, TF).is_err());
}

// From here on the real signal engine is used.

#[test]
fn every_template_signals_on_made_up_markets_and_mirrors() {
    let none = NewsIndex::default();
    for t in templates(0) {
        let (mut longs, mut shorts) = (0, 0);
        for seed in 1..=4 {
            let bars = random_market(seed, Tf::M5, 12_000);
            let a = run(&t, Tf::M5, &bars, &none);
            let b = run(&t, Tf::M5, &mirror(&bars), &none);
            let flip = |s: &StrategySignal| {
                let g = gold();
                (s.at, s.direction.flip(), 460_000 - g.to_ticks(s.entry), 460_000 - g.to_ticks(s.stop), s.rule_ids.clone())
            };
            let key = |s: &StrategySignal| (s.at, s.direction, gold().to_ticks(s.entry), gold().to_ticks(s.stop), s.rule_ids.clone());
            assert_eq!(a.iter().map(flip).collect::<Vec<_>>(), b.iter().map(key).collect::<Vec<_>>(), "{} seed {seed}", t.name);
            longs += a.iter().filter(|s| s.direction == Long).count();
            shorts += a.iter().filter(|s| s.direction == Short).count();
            for s in &a {
                assert!((s.entry - s.stop) * s.direction.sign() as f64 > 0.0 && (s.target - s.entry) * s.direction.sign() as f64 > 0.0);
            }
        }
        println!("{}: {longs} long, {shorts} short", t.name);
        assert!(longs > 0 && shorts > 0, "{} never signals", t.name);
    }
}

#[test]
fn cutting_the_future_off_changes_nothing() {
    let none = NewsIndex::default();
    let bars = random_market(9, Tf::M5, 4_000);
    // The far future is replaced by something violent. Everything before it has to stay the same.
    for t in templates(0) {
        for cut in [1_499, 2_803, 3_600] {
            let mut other = bars.clone();
            for b in &mut other[cut..] {
                (b.o, b.h, b.l, b.c) = (b.o + 9_000, b.h + 20_000, b.l + 5_000, b.c + 9_000);
            }
            let end = bars[cut].t;
            let until = |v: Vec<StrategySignal>| v.into_iter().filter(|s| s.at <= end).collect::<Vec<_>>();
            let full = until(run(&t, Tf::M5, &bars, &none));
            assert_eq!(full, run(&t, Tf::M5, &bars[..cut], &none), "{} cut {cut}", t.name);
            assert_eq!(full, until(run(&t, Tf::M5, &other, &none)), "{} changed {cut}", t.name);
        }
    }
}

fn random_rule(r: &mut Rng, depth: u32, n: &mut u32) -> Rule {
    *n += 1;
    let id = format!("r{n}");
    let tf = [Tf::M5, Tf::M15, Tf::H1, Tf::H4, Tf::D1][r.below(5) as usize];
    let len = |r: &mut Rng| 1 + if r.below(8) == 0 { r.below(500) } else { r.below(30) } as u32;
    let kind = if r.below(2) == 0 { MaKind::Ema } else { MaKind::Sma };
    let pick = if depth >= 6 { 3 + r.below(15) } else { r.below(18) };
    let mut group = |r: &mut Rng| (0..=r.below(3)).map(|_| random_rule(r, depth + 1, n)).collect::<Vec<_>>();
    let when = match pick {
        0 => All { rules: group(r) },
        1 => Any { rules: group(r) },
        2 => Not { rule: Box::new(group(r).remove(0)) },
        3 => Wave { state: [WaveState::IndicationCandidate, WaveState::CorrectionPending, WaveState::WaveConfirmed][r.below(3) as usize] },
        4 => BreakOfStructure { tf, within_bars: len(r) },
        5 => Retrace { tf, min_frac: r.f64() * 0.5, max_frac: 0.5 + r.f64() * 0.5 },
        6 => LevelReaction {
            kinds: vec![LevelKind::PriorDayLow, LevelKind::SwingLow, LevelKind::RoundNumber],
            reactions: vec![TouchKind::Rejection, TouchKind::Approach, TouchKind::Break],
            within_bars: len(r),
        },
        7 => MaSide { tf, kind, length: len(r) },
        8 => {
            let fast = 1 + r.below(200) as u32;
            MaCross { tf, kind, fast, slow: fast + 1 + r.below(300) as u32 }
        }
        9 => Rsi { tf, length: len(r), is: if r.below(2) == 0 { Cmp::Above } else { Cmp::Below }, value: 1.0 + r.f64() * 98.0 },
        10 => Channel { tf, length: len(r) },
        11 => VwapSide {},
        12 => AtrRank { tf, min_pct: r.f64() * 50.0, max_pct: 50.0 + r.f64() * 50.0 },
        13 => Efficiency { tf, length: len(r), min: r.f64() },
        14 => SessionIn { sessions: vec![SessionName::London, SessionName::Asia] },
        15 => NewsClear { minutes_before: r.below(1441) as u32, minutes_after: r.below(1441) as u32, min_impact: Impact::Low },
        _ => Candle { tf, pattern: [CandlePattern::StrongBody, CandlePattern::Engulfing, CandlePattern::RejectionWick, CandlePattern::InsideBar][r.below(4) as usize] },
    };
    rule(&id, when)
}

pub(crate) fn random_spec(r: &mut Rng) -> StrategySpec {
    let mut s = templates(0).remove(0);
    s.base_tf = [Tf::M5, Tf::M15, Tf::H1][r.below(3) as usize];
    s.side = [SideFilter::Both, SideFilter::Long, SideFilter::Short][r.below(3) as usize];
    let expires_bars = 1 + r.below(20) as u32;
    s.entry_when = random_rule(r, 1, &mut 0);
    s.entry = match r.below(3) {
        0 => EntryRule::Market {},
        1 => EntryRule::Limit { offset_atr: r.f64() * 20.0, expires_bars },
        _ => EntryRule::Stop { offset_atr: r.f64() * 20.0, expires_bars },
    };
    s.stop = match r.below(3) {
        0 => StopRule::Atr { tf: Tf::H1, multiple: 0.01 + r.f64() * 49.0 },
        1 => StopRule::Swing { tf: Tf::M5, buffer_atr: r.f64() * 20.0 },
        _ => StopRule::WaveCorrection { buffer_atr: r.f64() },
    };
    s.target = if r.below(2) == 0 { TargetRule::RMultiple { r: 0.01 + r.f64() * 99.0 } } else { TargetRule::NextLevel { min_r: 0.5 } };
    s
}

#[test]
fn random_valid_strategies_never_panic() {
    let mut r = Rng::new(77);
    let bars = random_market(5, Tf::M5, 700);
    let g = gold();
    let (mut ran, mut signals) = (0, 0);
    while ran < 300 {
        let s = random_spec(&mut r);
        if StrategyRunner::new(s.clone(), &g, Tf::M5).is_err() {
            continue;
        }
        ran += 1;
        // Holes and one absurd bar, as a damaged file would have.
        let mut data = bars.clone();
        let hole = r.below(500) as usize;
        data.drain(hole..hole + 40);
        let odd = r.below(600) as usize;
        data[odd].h = 90_000_000;
        data[odd].l = 1;
        let mut engine = traddy_signals::SignalEngine::new(&g, Tf::M5, traddy_signals::SignalConfig::draft());
        let mut runner = StrategyRunner::new(s.clone(), &g, Tf::M5).unwrap();
        for b in &data {
            engine.on_bar(b);
            if let Some(x) = runner.on_bar(b, &engine, &NewsIndex::default()) {
                signals += 1;
                let (e, st, t) = (g.to_ticks(x.entry), g.to_ticks(x.stop), g.to_ticks(x.target));
                let k = x.direction.sign();
                assert!((e - st) * k >= 2 && (t - e) * k >= 1 && e.min(st).min(t) > 0, "{x:?}");
                assert!((g.to_price(e) - x.entry).abs() < 1e-9);
            }
        }
        for d in [Long, Short] {
            let t = runner.trace(d, &engine, &NewsIndex::default());
            assert!(t.rules.iter().all(|r| !r.observed.contains("NaN") && !r.observed.contains("inf")), "{t:?}");
        }
        crate::to_pine(&s, &g);
        crate::numbers(&s);
    }
    println!("{ran} strategies, {signals} signals");
    assert!(signals > 100);
}
