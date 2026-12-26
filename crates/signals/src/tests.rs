use crate::testkit::*;
use crate::*;
use WaveState::*;

const M5: Ms = 5 * MINUTE;

fn states(t: &[WaveTransition]) -> Vec<WaveState> {
    t.iter().map(|t| t.to).collect()
}
fn kinds(e: &SignalEngine) -> Vec<RejectKind> {
    e.wave().rejected.iter().map(|r| r.kind).collect()
}

// ----- the wave -----------------------------------------------------------------------------------------

#[test]
fn textbook_wave_walks_every_state() {
    let tape = Tape::new().textbook();
    let (e, t) = run(&tape.bars, approved());
    assert_eq!(states(&t), [RangeOrNoise, IndicationCandidate, IndicationConfirmed, CorrectionPending, CorrectionObserved, ContinuationPending, WaveConfirmed]);
    // Bar 81 (0-based) is the first 5-minute close beyond 1,005 and bar 83 closes the 15-minute candle.
    let close = |i: usize| tape.bars[i].t + M5;
    let times: Vec<Ms> = t[1..].iter().map(|x| x.at).collect();
    assert_eq!(times, [close(81), close(83), close(84), close(87), close(91), close(95)]);
    let rules: Vec<&str> = t[1..].iter().map(|x| x.rule_id.as_str()).collect();
    assert_eq!(rules, [RULE_INDICATION, RULE_INDICATION, RULE_CORRECTION, RULE_CORRECTION, RULE_CONTINUATION, RULE_CONTINUATION]);
    assert!(t.windows(2).all(|w| w[1].seq == w[0].seq + 1 && w[1].from == w[0].to && !w[1].reason.is_empty()));

    let leg = e.wave().leg.clone().unwrap();
    assert_eq!((leg.direction, leg.origin_price, leg.broken_swing_price), (Direction::Long, 3_999.95, 4_010.05));
    assert_eq!((leg.extreme_price, leg.correction_price, leg.trigger_price), (4_013.05, Some(4_007.95), Some(4_010.15)));
    assert_eq!((leg.indication_close, leg.confirmed_close, leg.confirmed_at), (4_013.0, Some(4_011.0), Some(close(95))));
    assert!((leg.retrace_frac.unwrap() - 510.0 / 1310.0).abs() < 1e-9);
    assert_eq!(e.confirmed_waves(), [leg]);
    assert_eq!(e.wave().transitions.len(), 6, "the cycle starts at the candidate");
}

#[test]
fn the_next_sentence_names_the_price() {
    let at = |n: usize| run(&Tape::new().textbook().bars[..n], approved()).0.wave().next.clone();
    assert_eq!(at(0), "Waiting for enough history: a confirmed 15-minute swing high and swing low.");
    assert_eq!(at(81), "Waiting for a 15-minute close above 4,010.05 or below 3,999.95.");
    assert_eq!(at(82), "Waiting for the 15-minute candle to close above 4,010.05.");
    // 25% of the leg from 3,999.95 to 4,013.05 is reached at 4,009.775, so the first tick that counts is .77.
    assert_eq!(at(85), "Waiting for a correction to 4,009.77 or lower.");
    assert_eq!(at(92), "Waiting for a 5-minute close above 4,010.15.");
}

#[test]
fn mirrored_prices_mirror_the_wave() {
    let tape = Tape::new().textbook();
    let ((up, a), (down, b)) = (run(&tape.bars, approved()), run(&tape.mirrored(), approved()));
    assert_eq!(states(&a), states(&b));
    assert!(a.iter().zip(&b).all(|(a, b)| a.at == b.at && a.rule_id == b.rule_id && a.direction == b.direction.map(Direction::flip)));
    let (l, s) = (up.wave().leg.clone().unwrap(), down.wave().leg.clone().unwrap());
    let sum = |x: f64, y: f64| assert!((x + y - 8_000.0).abs() < 1e-6, "{x} and {y}");
    assert_eq!(s.direction, Direction::Short);
    sum(l.origin_price, s.origin_price);
    sum(l.extreme_price, s.extreme_price);
    sum(l.trigger_price.unwrap(), s.trigger_price.unwrap());
    sum(l.correction_price.unwrap(), s.correction_price.unwrap());
    assert_eq!(l.retrace_frac, s.retrace_frac);
}

#[test]
fn wick_only_break_is_never_an_indication() {
    let mut tape = Tape::new().range();
    tape.leg(900, 9);
    // The wick goes far beyond the swing, one 5-minute body closes beyond it, the 15-minute body does not.
    tape.bar(1_500, 895, 1_400);
    tape.bar(1_450, 950, 1_000);
    tape.bar(1_010, 900, 950);
    let (e, t) = run(&tape.bars, approved());
    assert_eq!(states(&t), [RangeOrNoise, IndicationCandidate, RangeOrNoise]);
    assert_eq!(kinds(&e), [RejectKind::WickOnlyBreak]);
    assert_eq!(e.wave().rejected[0].price, 4_015.0);
    // A close exactly on the swing is not beyond it either.
    let mut tape = Tape::new().range();
    tape.leg(1_005, 12);
    assert_eq!(states(&run(&tape.bars, approved()).1), [RangeOrNoise]);
}

#[test]
fn shallow_pullback_is_incomplete() {
    let mut tape = Tape::new().indication();
    // Leg 1,310: 25% is 327. This gives back 205 and then runs on.
    tape.leg(1_100, 3);
    tape.leg(1_400, 3);
    let (e, t) = run(&tape.bars, approved());
    assert_eq!(kinds(&e), [RejectKind::IncompleteCorrection]);
    assert_eq!(states(&t).last(), Some(&CorrectionPending));
    assert_eq!(e.wave().leg.as_ref().unwrap().extreme_price, 4_014.05, "the leg grew");
    assert!(e.confirmed_waves().is_empty());
}

#[test]
fn deep_pullback_ends_the_wave() {
    let mut tape = Tape::new().indication();
    tape.leg(120, 6); // gives back 1,190 of 1,310: 90.8%
    let (e, t) = run(&tape.bars, approved());
    assert_eq!((states(&t).last(), kinds(&e)), (Some(&Abstain), vec![RejectKind::DeepCorrection]));
    assert!(e.wave().abstain_reasons[0].contains("91%"));
    assert!(e.wave().leg.is_none());
    // Just inside the limit survives.
    let mut tape = Tape::new().indication();
    tape.leg(135, 6);
    assert_eq!(states(&run(&tape.bars, approved()).1).last(), Some(&CorrectionObserved));
}

#[test]
fn abstention_ends_after_a_candle_and_keeps_the_reason() {
    let mut tape = Tape::new().indication();
    tape.leg(120, 6);
    let failed_at = tape.t;
    tape.leg(200, 3);
    let (e, t) = run(&tape.bars, approved());
    assert_eq!(states(&t).last(), Some(&RangeOrNoise));
    assert_eq!(t.last().unwrap().at - failed_at, 15 * MINUTE, "a full candle must pass");
    assert!(e.wave().abstain_reasons[0].contains("gave back"));
}

#[test]
fn correction_that_never_comes_expires() {
    let mut tape = Tape::new().indication();
    for _ in 0..16 * 3 {
        tape.bar(1_304, 1_290, 1_300);
    }
    let end = tape.t;
    let (e, t) = run(&tape.bars, approved());
    let last = t.last().unwrap();
    assert_eq!((last.to, last.at, last.rule_id.as_str()), (Abstain, end, RULE_EXPIRY));
    assert_eq!(kinds(&e), [RejectKind::Expired]);
    let (e, _) = run(&tape.bars[..tape.bars.len() - 1], approved());
    assert_eq!(e.wave().state, CorrectionPending, "one bar earlier it is still alive");
    assert_eq!(e.wave().leg.as_ref().unwrap().expires_at, Some(end));
}

#[test]
fn continuation_that_never_comes_expires() {
    let mut tape = Tape::new().correction();
    for _ in 0..12 * 3 {
        tape.bar(910, 800, 850);
    }
    let (e, t) = run(&tape.bars, approved());
    assert!(states(&t).contains(&Abstain) && kinds(&e).contains(&RejectKind::Expired));
    assert!(e.confirmed_waves().is_empty());
}

#[test]
fn trigger_wick_does_not_confirm() {
    let mut tape = Tape::new().correction();
    tape.bar(1_250, 795, 1_015); // far beyond the trigger at 1,015, closing exactly on it
    let (e, _) = run(&tape.bars, approved());
    assert_eq!(e.wave().state, ContinuationPending);
    tape.bar(1_100, 1_000, 1_016);
    let (e, t) = run(&tape.bars, approved());
    assert_eq!((e.wave().state, t.last().unwrap().at), (WaveConfirmed, tape.t));
}

#[test]
fn an_unclosed_candle_confirms_nothing() {
    // One-minute bars: the price is far beyond the trigger for four of the five minutes.
    let split = |bars: &[Bar]| -> Vec<Bar> {
        bars.iter().flat_map(|b| (0..5).map(move |i| Bar { t: b.t + i * MINUTE, o: if i == 0 { b.o } else { b.c }, ..*b })).collect()
    };
    let all = split(&Tape::new().textbook().bars);
    let mut e = SignalEngine::new(&gold(), Tf::M1, approved());
    for b in &all[..all.len() - 1] {
        e.on_bar(b);
    }
    assert!(e.last_price().unwrap() > e.wave().leg.as_ref().unwrap().trigger_price.unwrap());
    assert_eq!(e.wave().state, ContinuationPending);
    e.on_bar(all.last().unwrap());
    assert_eq!(e.wave().state, WaveConfirmed);
}

#[test]
fn failed_confirmation_ends_the_wave() {
    let mut tape = Tape::new().textbook();
    tape.leg(780, 3); // below the end of the correction at 795, far above the origin
    let (e, t) = run(&tape.bars, approved());
    assert_eq!(states(&t).last(), Some(&Abstain));
    assert_eq!(kinds(&e), [RejectKind::FailedConfirmation]);
    assert_eq!(e.plan(2.0), None);
    assert_eq!(e.confirmed_waves().len(), 1, "what was confirmed stays on record");
}

#[test]
fn confirmed_wave_expires_when_ignored() {
    let mut tape = Tape::new().textbook();
    for _ in 0..12 {
        tape.bar(1_110, 1_050, 1_100);
    }
    let (e, t) = run(&tape.bars, approved());
    assert_eq!(states(&t)[7..], [Abstain]);
    assert_eq!(kinds(&e), [RejectKind::Expired]);
    // A proposed one ends without being called a failure.
    let mut e = SignalEngine::new(&gold(), Tf::M5, approved());
    for (i, b) in tape.bars.iter().enumerate() {
        e.on_bar(b);
        if i == 95 {
            assert_eq!(e.mark_proposed().map(|t| t.to), Some(PaperProposal));
            assert_eq!(e.mark_proposed(), None, "one wave, one proposal");
        }
    }
    assert_eq!((e.wave().state, kinds(&e).len()), (RangeOrNoise, 0));
}

#[test]
fn opposite_break_abstains() {
    // After the indication the correction forms a 15-minute swing low at 845, and a body closes below it.
    let mut tape = Tape::new().indication();
    tape.leg(850, 6);
    tape.leg(1_250, 9);
    tape.leg(800, 6);
    let (e, t) = run(&tape.bars, approved());
    let last = t.last().unwrap();
    assert_eq!((last.to, last.rule_id.as_str(), kinds(&e)[0]), (Abstain, RULE_INVALIDATION, RejectKind::Opposed));
    // The next candle that also closes beyond is an indication of its own, the other way.
    tape.leg(780, 3);
    let (e, _) = run(&tape.bars, approved());
    assert_eq!((e.wave().state, e.wave().direction), (IndicationConfirmed, Some(Direction::Short)));
}

#[test]
fn a_range_gives_no_wave() {
    let mut tape = Tape::new();
    let mut rng = Rng::new(7);
    for i in 0..60 {
        let to = if i % 2 == 0 { 1_000 } else { 0 };
        tape.leg(to, 9);
        // Wicks that poke out of the range on the turning bar, by a different amount each time.
        let poke = rng.below(400) as i64;
        let c = to;
        if i % 2 == 0 { tape.bar(1_005 + poke, 990, c) } else { tape.bar(10, -5 - poke, c) }
        tape.bar(c + 5, c - 5, c);
        tape.bar(c + 5, c - 5, c);
    }
    let (e, t) = run(&tape.bars, approved());
    assert!(states(&t).iter().all(|s| matches!(s, RangeOrNoise | IndicationCandidate)), "{t:#?}");
    assert!(e.confirmed_waves().is_empty());
    assert!(kinds(&e).contains(&RejectKind::WickOnlyBreak));
}

#[test]
fn missing_bars_make_the_engine_abstain() {
    let full = Tape::new().textbook().bars;
    // An hour is missing inside the correction.
    let mut bars = full[..88].to_vec();
    bars.extend(full[88..].iter().map(|b| Bar { t: b.t + HOUR, ..*b }));
    let (e, t) = run(&bars, approved());
    let abstain = t.iter().find(|t| t.to == Abstain).unwrap();
    assert_eq!(abstain.at, bars[88].t + M5, "known when the bar after the hole closes");
    assert!(abstain.reason.contains("missing"));
    assert_eq!((e.wave().state, e.confirmed_waves().len()), (Abstain, 0));
    assert!(kinds(&e).contains(&RejectKind::StaleData));
    let s = e.market_state(&ctx(e.clock()));
    assert_eq!((s.quality.status, s.decision.word), (FeedStatus::Gap, DecisionWord::Wait));
    assert!(!s.evidence.vetoes.is_empty());
    // It recovers after enough complete candles.
    let mut more = Tape::new();
    more.t = bars.last().unwrap().t + M5;
    more.leg(500, 15);
    let mut e = run(&bars, approved()).0;
    more.bars.iter().for_each(|b| drop(e.on_bar(b)));
    assert_eq!(e.wave().state, RangeOrNoise);
    assert_eq!(e.market_state(&ctx(e.clock())).quality.status, FeedStatus::Fresh);
}

#[test]
fn a_hole_in_coarse_data_is_noticed_too() {
    // No waves are read from bars this long, but an order right after missing hours is just as blind.
    for tf in [Tf::M15, Tf::H1] {
        let mut e = SignalEngine::new(&gold(), tf, approved());
        let mut bar = |n: i64| {
            e.on_bar(&Bar { t: utc(2026, 3, 10, 1, 0) + n * tf.ms(), o: BASE, h: BASE + 3, l: BASE - 3, c: BASE, v: 0, s: 0 });
            e.market_state(&ctx(e.clock())).quality.status
        };
        assert!((0..6).all(|n| bar(n) == FeedStatus::Fresh), "{tf:?}");
        assert!((9..14).all(|n| bar(n) == FeedStatus::Gap), "{tf:?}");
        assert_eq!(bar(14), FeedStatus::Fresh, "{tf:?}");
    }
}

#[test]
fn closed_markets_are_not_gaps() {
    let hours = gold().hours;
    // Three weeks of 15-minute steps across the change to summer time in New York, only when the market is open.
    let mut e = SignalEngine::new(&gold(), Tf::M5, approved());
    let mut t = utc(2026, 3, 1, 0, 0);
    let mut n = 0;
    while t < utc(2026, 3, 22, 0, 0) {
        if traddy_market::calendar::is_open(&hours, t) {
            let c = BASE + (n % 7);
            e.on_bar(&Bar { t, o: c, h: c + 3, l: c - 3, c, v: 0, s: 0 });
            n += 1;
            assert_ne!(e.wave().state, Abstain, "{}", iso_minute(t));
        }
        t += M5;
    }
    assert!(n > 3_500);
}

#[test]
fn repeated_late_and_damaged_bars_change_nothing() {
    let bars = Tape::new().textbook().bars;
    let (clean, a) = run(&bars, approved());
    let mut noisy = SignalEngine::new(&gold(), Tf::M5, approved());
    let mut b = Vec::new();
    for x in &bars {
        b.extend(noisy.on_bar(x));
        for bad in [*x, Bar { t: x.t - M5, ..*x }, Bar { t: x.t + M5, h: 1, ..*x }, Bar { t: Ms::MAX, ..*x }, Bar { t: Ms::MIN, ..*x }, Bar { t: x.t + M5, h: i64::MAX, ..*x }] {
            assert!(noisy.on_bar(&bad).is_empty());
        }
    }
    assert_eq!(a, b);
    assert_eq!(clean.market_state(&ctx(0)), noisy.market_state(&ctx(0)));
}

// ----- approval -----------------------------------------------------------------------------------------

#[test]
fn every_required_card_must_be_approved() {
    let bars = Tape::new().textbook().bars;
    let all = SignalConfig::default_cards(0);
    let required = SignalConfig::draft().required;
    assert_eq!(required.len(), 6);
    for missing in &required {
        let mut cards = all.clone();
        cards.iter_mut().for_each(|c| c.status = if c.id == *missing { CardStatus::InReview } else { CardStatus::Approved });
        let (mut e, _) = run(&bars, SignalConfig::from_cards(&cards));
        assert_eq!(e.wave().state, WaveConfirmed, "tracking does not need approval");
        assert_eq!(e.wave().unapproved_rules, std::slice::from_ref(missing));
        assert_eq!(kinds(&e), [RejectKind::RuleNotApproved]);
        assert_eq!(e.mark_proposed(), None, "{missing}");
        assert_eq!(e.wave().state, WaveConfirmed);
        let ev = e.evidence(None, &ctx(0));
        assert_ne!(ev.outcome, DecisionWord::Candidate);
        assert!(ev.vetoes.iter().any(|v| v.contains(missing.as_str())));
    }
    // Emptying the list does not open the gate.
    let (mut e, _) = run(&bars, SignalConfig { required: vec![], ..SignalConfig::draft() });
    assert_eq!(e.mark_proposed(), None);
    let (mut e, _) = run(&bars, approved());
    assert_eq!(e.mark_proposed().map(|t| (t.from, t.to)), Some((WaveConfirmed, PaperProposal)));
}

#[test]
fn shorts_need_the_bearish_card() {
    let tape = Tape::new().textbook();
    let mut cards = SignalConfig::default_cards(0);
    cards.iter_mut().filter(|c| c.id != RULE_BEARISH).for_each(|c| c.status = CardStatus::Approved);
    let cfg = SignalConfig::from_cards(&cards);
    let (mut e, _) = run(&tape.mirrored(), cfg.clone());
    assert_eq!((e.wave().state, e.wave().unapproved_rules.clone()), (WaveConfirmed, vec![RULE_BEARISH.to_string()]));
    assert_eq!(e.mark_proposed(), None);
    assert!(kinds(&e).iter().all(|k| *k == RejectKind::RuleNotApproved));
    assert!(run(&tape.bars, cfg).0.mark_proposed().is_some(), "longs do not need it");
    assert!(run(&tape.mirrored(), approved()).0.mark_proposed().is_some());
}

#[test]
fn cards_are_drafts_and_parameters_are_clamped() {
    let cards = SignalConfig::default_cards(5);
    assert!(cards.iter().all(|c| c.status == CardStatus::Draft && c.namespace == "ICC" && c.params.iter().all(|p| p.hypothesis)));
    assert_eq!(SignalConfig::from_cards(&cards), SignalConfig::draft());
    assert_eq!(SignalConfig::from_cards(&[]), SignalConfig::draft());
    let with = |key: &str, f: &dyn Fn(&mut CardParam)| {
        let mut cards = cards.clone();
        for c in &mut cards {
            c.status = CardStatus::Approved;
            c.params.iter_mut().filter(|p| p.key == key).for_each(f);
        }
        SignalConfig::from_cards(&cards)
    };
    assert_eq!(with("swing_left", &|p| p.value = 99.0).swing_left, 10);
    assert_eq!(with("min_retrace_frac", &|p| p.value = -3.0).min_retrace_frac, 0.05);
    // Unreadable numbers fall back to the default and lose the approval.
    for broken in [&(|p: &mut CardParam| p.value = f64::NAN) as &dyn Fn(&mut CardParam), &|p| p.min = f64::NAN, &|p| p.max = p.min - 1.0, &|p| p.key = "x".into()] {
        let c = with("swing_left", broken);
        assert_eq!(c.swing_left, 2);
        assert!(!c.approved.iter().any(|a| a == RULE_SWING) && c.approved.len() == 7);
    }
    // The approved version decides, not a newer draft.
    let mut two = cards.clone();
    two[0].status = CardStatus::Approved;
    let mut newer = cards[0].clone();
    newer.version = 2;
    newer.params[0].value = 5.0;
    two.push(newer);
    let c = SignalConfig::from_cards(&two);
    assert_eq!((c.swing_left, c.approved), (2, vec![RULE_SWING.to_string()]));
}

// ----- evidence and picture -----------------------------------------------------------------------------

/// Two weeks of rising steps, so that the larger structure points up, then the textbook wave.
fn with_uptrend() -> Vec<Bar> {
    let mut tape = Tape::new();
    tape.t = utc(2026, 6, 1, 1, 0);
    let mut out: Vec<Bar> = Vec::new();
    let hours = gold().hours;
    let mut low = -20_000;
    let mut t = utc(2026, 5, 18, 1, 0);
    let stop = utc(2026, 6, 2, 1, 0);
    let mut phase = 0;
    let mut c = low;
    while t < stop {
        if traddy_market::calendar::is_open(&hours, t) {
            let o = c;
            c += if phase % 288 < 192 { 20 } else { -25 };
            phase += 1;
            out.push(Bar { t, o: BASE + o, h: BASE + o.max(c) + 5, l: BASE + o.min(c) - 5, c: BASE + c, v: 100, s: 0 });
        }
        t += M5;
    }
    low = c;
    out.extend(Tape::new().textbook().bars.iter().map(|b| Bar { o: b.o + low, h: b.h + low, l: b.l + low, c: b.c + low, ..*b }));
    out
}

#[test]
fn evidence_has_six_rows_and_reaches_candidate() {
    let bars = with_uptrend();
    let (e, _) = run(&bars, approved());
    assert_eq!(e.wave().state, WaveConfirmed);
    let ev = e.evidence(None, &ctx(0));
    use EvidenceGroup::*;
    assert_eq!(ev.items.iter().map(|i| i.group).collect::<Vec<_>>(), [Structure, LevelReaction, Wave, SessionLiquidity, NewsRegime, DataQuality]);
    assert_eq!(ev.items.iter().filter(|i| i.mandatory).map(|i| i.group).collect::<Vec<_>>(), [Wave, DataQuality]);
    assert_eq!(ev.outcome, DecisionWord::Candidate, "{ev:#?}");
    assert!(ev.score.abs() <= 6.0 && ev.supports <= 6 && !ev.contrary.is_empty());
    assert!(ev.items[0].merged.len() > 1, "agreeing signals inside a group are listed");
    let s = e.market_state(&ctx(0));
    assert!(s.decision.headline.starts_with("Candidate."), "{}", s.decision.headline);
    // The other direction gets a different answer from the same bars.
    let other = e.evidence(Some(Direction::Short), &ctx(0));
    assert_eq!((other.items[2].verdict, other.outcome), (EvidenceVerdict::Opposes, DecisionWord::Wait));
}

#[test]
fn blackout_and_stale_data_veto() {
    let (e, _) = run(&with_uptrend(), approved());
    let base = ctx(e.clock() + MINUTE);
    let outcome = |c: &StateContext| {
        let ev = e.evidence(None, c);
        (ev.outcome, ev.vetoes.len())
    };
    assert_eq!(outcome(&base), (DecisionWord::Candidate, 0));
    let mut c = base.clone();
    c.news.blackout = true;
    assert_eq!(outcome(&c), (DecisionWord::Watch, 1));
    let live = StateContext { live: true, max_quote_age_ms: Some(MINUTE), ..base.clone() };
    assert_eq!(outcome(&live), (DecisionWord::Candidate, 0), "exactly at the limit is still fresh");
    let late = StateContext { now: live.now + 1, ..live.clone() };
    assert_eq!(outcome(&late), (DecisionWord::Wait, 1));
    assert_eq!(e.market_state(&late).quality.status, FeedStatus::Stale);
    assert_eq!(outcome(&StateContext { max_quote_age_ms: None, ..live.clone() }), (DecisionWord::Wait, 1), "no limit is not a pass");
    assert_eq!(outcome(&StateContext { now: 0, ..live.clone() }), (DecisionWord::Wait, 1), "bars from the future");
    assert_eq!(outcome(&StateContext { now: Ms::MAX, ..live }).0, DecisionWord::Wait);
    let blocked = StateContext { blockers: vec!["The kill switch is on.".into()], ..base };
    assert_eq!(outcome(&blocked).0, DecisionWord::Blocked);
    assert_eq!(e.market_state(&blocked).decision.headline, "Blocked. The kill switch is on.");
}

#[test]
fn opposite_larger_structure_is_a_veto() {
    let bars = with_uptrend();
    let (e, _) = run(&bars[..bars.len() - Tape::new().textbook().bars.len()], approved());
    assert_eq!((e.structure(Tf::H1).trend, e.structure(Tf::H4).trend), (Trend::Up, Trend::Up), "the set-up");
    let ev = e.evidence(Some(Direction::Short), &ctx(0));
    assert!(ev.vetoes.iter().any(|v| v.contains("both point against")), "{ev:#?}");
    assert_eq!((ev.items[0].verdict, ev.items[0].strength), (EvidenceVerdict::Opposes, 1.0));
    let ev = e.evidence(Some(Direction::Long), &ctx(0));
    assert_eq!((ev.items[0].verdict, ev.vetoes.len()), (EvidenceVerdict::Supports, 0));
}

#[test]
fn range_headline_names_the_range() {
    let (e, _) = run(&Tape::new().range().bars, approved());
    let s = e.market_state(&ctx(e.clock()));
    assert_eq!(s.decision.headline, "Wait. Price is ranging inside 3,999.95 to 4,010.05.");
    assert_eq!((s.evidence.items.len(), s.levels.len() <= 24), (6, true));
    assert!(s.levels.windows(2).all(|w| (w[0].price - s.price.unwrap()).abs() <= (w[1].price - s.price.unwrap()).abs()));
}

#[test]
fn plan_puts_the_stop_beyond_the_correction() {
    let tape = Tape::new().textbook();
    let (e, _) = run(&tape.bars, approved());
    let p = e.plan(2.0).unwrap();
    let room = (e.atr(Tf::M5).unwrap() * 0.1 * 100.0).ceil() / 100.0;
    assert_eq!(p.entry, 4_011.0);
    assert!((p.stop - (4_007.95 - room)).abs() < 1e-9, "{p:?}");
    let risk = p.entry - p.stop;
    assert!(p.reward_r >= 2.0 && (p.target - p.entry - risk * p.reward_r).abs() < 0.01);
    for l in e.levels() {
        assert!(l.price < p.entry + 2.0 * risk || l.price >= p.target, "a nearer level was skipped: {l:?}");
    }
    let s = run(&tape.mirrored(), approved()).0.plan(2.0).unwrap();
    assert!(s.stop > s.entry && s.target < s.entry && (p.stop + s.stop - 8_000.0).abs() < 1e-6);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(e.plan(bad), None);
    }
    assert_eq!(run(&Tape::new().correction().bars, approved()).0.plan(2.0), None);
}

// ----- causality ----------------------------------------------------------------------------------------

fn synthetic(seed: u64, days: u32) -> traddy_market::synth::Generated {
    let i = gold();
    let p = GenerateParams { instrument_id: i.id.clone(), seed, days, start: None, name: None };
    traddy_market::synth::generate(&p, &i).unwrap()
}

#[test]
fn nothing_known_at_a_time_changes_later() {
    let bars = synthetic(11, 12).bars;
    let news = NewsIndex::default();
    // What one engine that sees everything said at T, recorded on the way.
    let mut full = SignalEngine::new(&gold(), Tf::M1, approved());
    let step = bars.len() / 40 + 1;
    let mut seen = Vec::new();
    let mut all = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        all.extend(full.on_bar(b));
        if i % step == step - 1 {
            seen.push((i, full.market_state(&ctx(0))));
        }
    }
    assert!(seen.len() >= 35 && all.len() > 50);
    for (i, state) in seen {
        // An engine that never received a later bar.
        let mut e = SignalEngine::new(&gold(), Tf::M1, approved());
        let t: Vec<_> = bars[..=i].iter().flat_map(|b| e.on_bar(b)).collect();
        let clock = e.clock();
        assert_eq!(e.market_state(&ctx(0)), state);
        // And what the finished run now claims was known at T is what was known at T.
        assert_eq!(all.iter().filter(|x| x.at <= clock).cloned().collect::<Vec<_>>(), t);
        for tf in Tf::ALL {
            let later = full.swings(tf);
            let first = later.first().map_or(0, |s| s.confirmed_at);
            let a: Vec<_> = later.iter().filter(|s| s.confirmed_at <= clock && s.confirmed_at > first).collect();
            let b: Vec<_> = e.swings(tf).iter().filter(|s| s.confirmed_at > first).collect();
            assert_eq!(a, b, "{tf:?}");
            assert!(b.iter().all(|s| s.confirmed_at >= s.t + (1 + e.config().swing_right as i64) * tf.ms() || tf >= Tf::H4));
        }
        assert!(e.levels().iter().all(|l| l.created_at <= clock && l.touches.iter().all(|t| t.at <= clock && t.at > l.created_at)));
        let o = e.overlays(Tf::M15, Ms::MIN, &news);
        assert!(o.swings.iter().all(|s| s.confirmed_at <= clock) && o.sessions.iter().all(|s| s.from < clock));
    }
}

#[test]
fn the_future_cannot_move_the_past() {
    // Same bars up to T, then a crash or a rally: everything recorded at or before T must be identical.
    let bars = Tape::new().textbook().bars;
    for cut in (20..bars.len()).step_by(7) {
        let futures = [30_000, -30_000].map(|to| {
            let mut v = bars[..cut].to_vec();
            let mut c = v[cut - 1].c;
            for i in 0..60 {
                let o = c;
                c += to / 60;
                v.push(Bar { t: bars[cut - 1].t + (i + 1) * M5, o, h: o.max(c) + 9, l: o.min(c) - 9, c, v: 1, s: 0 });
            }
            v
        });
        let clock = bars[cut - 1].t + M5;
        let past = futures.map(|f| {
            let (e, t) = run(&f, approved());
            let sw: Vec<Swing> = Tf::ALL.iter().flat_map(|tf| e.swings(*tf).to_vec()).filter(|s| s.confirmed_at <= clock).collect();
            (t.into_iter().filter(|x| x.at <= clock).collect::<Vec<_>>(), sw)
        });
        assert_eq!(past[0], past[1]);
    }
}

// ----- robustness ---------------------------------------------------------------------------------------

#[test]
fn hostile_input_never_panics() {
    let mut rng = Rng::new(3);
    let news = NewsIndex::default();
    for base in Tf::ALL {
        for broken_market in [false, true] {
            let mut inst = gold();
            if broken_market {
                inst.tick_size = 0.0;
                inst.typical_spread_ticks = 0;
                inst.price_decimals = 255;
            }
            let cfg = SignalConfig { swing_left: 0, swing_right: u32::MAX, min_retrace_frac: f64::NAN, ..approved() };
            let mut e = SignalEngine::new(&inst, base, if broken_market { cfg } else { approved() });
            let touch = |e: &SignalEngine| {
                for live in [true, false] {
                    e.market_state(&StateContext { live, ..ctx(rng_now(live)) });
                }
                e.overlays(base, Ms::MIN, &news);
                e.overlays(base, Ms::MAX, &news);
                e.plan(1.0);
                e.vwap();
            };
            touch(&e);
            let mut t = utc(2026, 3, 6, 0, 0);
            for i in 0..400 {
                t += base.ms() * [1, 1, 1, 1, 1, 2, 0, 50, -3, 4_000][rng.below(10) as usize];
                let mut p = || [1, 2, 400_000, 400_100, 1 << 40, i64::MAX, -5, 0, 399_000][rng.below(9) as usize];
                let (o, c) = (p(), p());
                e.on_bar(&Bar { t, o, h: o.max(c).max(p()), l: o.min(c).min(p()), c, v: p(), s: p() as i32 });
                if i % 40 == 1 {
                    touch(&e);
                }
            }
            touch(&e);
            e.mark_proposed();
        }
    }
}
fn rng_now(live: bool) -> Ms {
    if live { Ms::MIN } else { Ms::MAX }
}

#[test]
fn coarse_data_says_that_waves_are_impossible() {
    let mut e = SignalEngine::new(&gold(), Tf::H1, approved());
    for i in 0..100 {
        let c = BASE + (i % 9) * 50;
        e.on_bar(&Bar { t: utc(2026, 6, 1, 0, 0) + i * HOUR, o: c, h: c + 9, l: c - 9, c, v: 0, s: 0 });
    }
    assert_eq!(e.wave().state, Unknown);
    assert!(e.wave().next.contains("5-minute bars or shorter"));
    assert!(e.bars(Tf::M15).is_empty() && e.atr(Tf::M5).is_none() && !e.levels().is_empty());
    assert_eq!(e.market_state(&ctx(0)).decision.word, DecisionWord::Wait);
}

#[test]
fn prior_day_levels_wait_for_the_day_to_end() {
    let bars = synthetic(5, 8).bars;
    let mut e = SignalEngine::new(&gold(), Tf::M1, approved());
    let mut checked = 0;
    let mut day: Option<(Ms, i64, i64)> = None;
    let mut prior: Option<(i64, i64)> = None;
    for b in &bars {
        let start = trading_day_start(b.t);
        match &mut day {
            Some(d) if d.0 == start => (d.1, d.2) = (d.1.max(b.h), d.2.min(b.l)),
            d => {
                prior = d.replace((start, b.h, b.l)).map(|d| (d.1, d.2));
            }
        }
        e.on_bar(b);
        let high = e.levels().iter().find(|l| l.kind == LevelKind::PriorDayHigh);
        if let (Some(l), Some((h, _))) = (high, prior)
            && l.label.starts_with("Prior day high")
        {
            assert_eq!(l.price, gold().to_price(h), "{}", iso_minute(b.t));
            assert!(l.created_at > start && l.created_at <= start + HOUR + MINUTE);
            checked += 1;
        }
    }
    assert!(checked > 1_000, "{checked}");
}

#[test]
fn memory_is_bounded() {
    let bars = synthetic(9, 20).bars;
    let mut e = SignalEngine::new(&gold(), Tf::M1, approved());
    bars.iter().for_each(|b| drop(e.on_bar(b)));
    let kept = e.bars(Tf::M1).len();
    assert!((500..2_000).contains(&kept), "{kept}");
    assert!(e.swings(Tf::M1).len() == 200 && e.levels().len() < 80 && e.wave().transitions.len() <= 64 && e.wave().rejected.len() <= 50);
    assert_eq!(e.bars(Tf::M1).last(), bars.last());
}

/// cargo test -p traddy-signals --release measure -- --ignored --nocapture
#[test]
#[ignore = "a measurement, run in release"]
fn measure_speed_and_detection() {
    let bars = synthetic(1, 90).bars;
    let n = bars.len().min(100_000);
    let mut e = SignalEngine::new(&gold(), Tf::M1, approved());
    let t0 = std::time::Instant::now();
    for b in &bars[..n] {
        std::hint::black_box(e.on_bar(b));
    }
    println!("{n} bars: {:.3} us per bar", t0.elapsed().as_secs_f64() * 1e6 / n as f64);
    let t0 = std::time::Instant::now();
    for _ in 0..1_000 {
        std::hint::black_box(e.market_state(&ctx(0)));
    }
    println!("market_state: {:.1} us", t0.elapsed().as_secs_f64() * 1e3);

    let (mut minutes, mut in_wave) = (0, 0);
    let (mut waves, mut genuine, mut found, mut hits, mut decoys, mut fooled) = (0, 0, 0, 0, 0, 0);
    for seed in 1..=10 {
        let g = synthetic(seed, 60);
        let mut e = SignalEngine::new(&gold(), Tf::M1, approved());
        let mut legs = Vec::new();
        for b in &g.bars {
            if e.on_bar(b).iter().any(|t| t.to == WaveState::WaveConfirmed) {
                legs.push(e.confirmed_waves().last().unwrap().clone());
            }
        }
        let inside = |l: &WaveLeg, t: &TruthWave| l.direction == t.direction && l.confirmed_at.is_some_and(|c| c > t.start && c <= t.end);
        minutes += g.bars.len();
        in_wave += g.truth.iter().filter(|t| t.genuine).map(|t| ((t.end - t.start) / MINUTE) as usize).sum::<usize>();
        waves += legs.len();
        hits += legs.iter().filter(|l| g.truth.iter().any(|t| t.genuine && inside(l, t))).count();
        genuine += g.truth.iter().filter(|t| t.genuine).count();
        found += g.truth.iter().filter(|t| t.genuine && legs.iter().any(|l| inside(l, t))).count();
        decoys += g.truth.iter().filter(|t| !t.genuine).count();
        fooled += g.truth.iter().filter(|t| !t.genuine && legs.iter().any(|l| inside(l, t))).count();
    }
    println!("confirmed {waves}, inside a genuine wave {hits} (precision {:.2})", hits as f64 / waves as f64);
    println!("a random time and direction would score {:.2}", in_wave as f64 / minutes as f64 / 2.0);
    println!("genuine {genuine}, found {found} (recall {:.2}); decoys {decoys}, fooled by {fooled}", found as f64 / genuine as f64);
}
