//! Checking, editing, comparing and reading strategies.
use crate::testkit::*;
use crate::tests_runner::random_spec;
use crate::*;
use Condition::*;

const TF: Tf = Tf::M15;

fn errors(s: &StrategySpec) -> Vec<String> {
    validate(s).into_iter().filter(|i| i.level == IssueLevel::Error).map(|i| format!("{}: {}", i.at, i.message)).collect()
}
fn bad(when: Condition, part: &str) {
    let e = errors(&spec(TF, when.clone()));
    assert!(e.iter().any(|m| m.contains(part)), "{when:?} gave {e:?}, not {part:?}");
}

#[test]
fn impossible_rules_are_errors() {
    let ma = |length| MaSide { tf: TF, kind: MaKind::Ema, length };
    assert!(errors(&spec(TF, ma(500))).is_empty());
    bad(ma(0), "from 1 to 500");
    bad(ma(501), "from 1 to 500");
    bad(All { rules: vec![] }, "empty");
    bad(Any { rules: vec![rule("a", ma(5)), rule("a", ma(6))] }, "share this id");
    bad(MaCross { tf: TF, kind: MaKind::Ema, fast: 50, slow: 50 }, "shorter");
    bad(Retrace { tf: TF, min_frac: 0.7, max_frac: 0.3 }, "larger than");
    bad(Retrace { tf: TF, min_frac: 0.1, max_frac: 1.01 }, "from 0 to 1");
    bad(Retrace { tf: TF, min_frac: f64::NAN, max_frac: 1.0 }, "from 0 to 1");
    bad(Rsi { tf: TF, length: 14, is: Cmp::Above, value: 100.0 }, "never");
    bad(Rsi { tf: TF, length: 14, is: Cmp::Below, value: 0.0 }, "never");
    bad(Rsi { tf: TF, length: 14, is: Cmp::Below, value: 130.0 }, "from 0 to 100");
    bad(AtrRank { tf: TF, min_pct: 90.0, max_pct: 10.0 }, "above the highest");
    bad(Efficiency { tf: TF, length: 5, min: 2.0 }, "from 0 to 1");
    bad(LevelReaction { kinds: vec![], reactions: vec![], within_bars: 0 }, "kind of level");
    bad(BreakOfStructure { tf: TF, within_bars: 0 }, "from 1");
    bad(SessionIn { sessions: vec![] }, "at least one session");
    bad(SessionIn { sessions: vec![SessionName::Closed] }, "Nothing trades");
    bad(NewsClear { minutes_before: 5000, minutes_after: 0, min_impact: Impact::High }, "1440");
    for state in [WaveState::Unknown, WaveState::RangeOrNoise, WaveState::Abstain, WaveState::PaperProposal] {
        bad(Wave { state }, "never");
    }
    // Both sides and nothing that tells them apart.
    bad(SessionIn { sessions: vec![SessionName::London] }, "long from a short");
}

#[test]
fn contradicting_sessions_are_found_through_groups() {
    let s = |id: &str, x: SessionName| rule(id, SessionIn { sessions: vec![x] });
    use SessionName::*;
    bad(All { rules: vec![s("a", London), rule("g", Any { rules: vec![s("b", Asia), s("c", NewYork)] })] }, "contradict");
    bad(All { rules: vec![s("a", London), rule("n", Not { rule: Box::new(s("b", London)) })] }, "contradict");
    let fine = All { rules: vec![s("a", London), rule("g", Any { rules: vec![s("b", Asia), s("c", London)] }), rule("v", VwapSide {})] };
    assert_eq!(errors(&spec(TF, fine)), Vec::<String>::new());
}

#[test]
fn size_limits() {
    let mut r = rule("leaf", VwapSide {});
    for i in 0..7 {
        r = rule(&format!("n{i}"), Not { rule: Box::new(r) });
    }
    assert!(errors(&spec(TF, r.when.clone())).is_empty(), "eight deep is allowed");
    bad(Not { rule: Box::new(r) }, "9 deep");
    let many = |n: usize| All { rules: (0..n).map(|i| rule(&format!("x{i}"), VwapSide {})).collect() };
    assert!(errors(&spec(TF, many(63))).is_empty());
    bad(many(64), "65 rules");
}

#[test]
fn prices_and_management_are_checked() {
    let with = |f: &dyn Fn(&mut StrategySpec)| {
        let mut s = spec(TF, VwapSide {});
        f(&mut s);
        errors(&s).join(" ")
    };
    assert_eq!(with(&|_| {}), "");
    assert!(with(&|s| s.risk_pct = 0.0).contains("risk_pct"));
    assert!(with(&|s| s.risk_pct = 5.01).contains("risk_pct"));
    assert!(with(&|s| s.risk_pct = f64::NAN).contains("risk_pct"));
    assert!(with(&|s| s.stop = StopRule::Atr { tf: TF, multiple: 0.0 }).contains("stop"));
    assert!(with(&|s| s.stop = StopRule::Swing { tf: TF, buffer_atr: -1.0 }).contains("stop"));
    assert!(with(&|s| s.target = TargetRule::RMultiple { r: 0.0 }).contains("target"));
    assert!(with(&|s| s.target = TargetRule::NextLevel { min_r: f64::INFINITY }).contains("target"));
    assert!(with(&|s| s.entry = EntryRule::Limit { offset_atr: 1.0, expires_bars: 0 }).contains("entry"));
    assert!(with(&|s| s.management.time_stop_bars = Some(0)).contains("time_stop"));
    assert!(with(&|s| s.management.max_trades_per_day = Some(0)).contains("max_trades"));
    assert!(with(&|s| s.management.trail_atr = Some(0.0)).contains("trail"));
    assert!(with(&|s| s.management.breakeven_at_r = Some(-1.0)).contains("breakeven"));
}

#[test]
fn notes_and_warnings_do_not_block_and_short_bars_do() {
    let mut s = spec(Tf::H1, MaSide { tf: Tf::M5, kind: MaKind::Ema, length: 5 });
    let i = validate(&s);
    assert!(i.iter().any(|i| i.level == IssueLevel::Note && i.message.contains("engineering hypothesis")));
    assert!(i.iter().any(|i| i.level == IssueLevel::Warning && i.message.contains("5 min")));
    assert!(errors(&s).is_empty());
    assert!(validate_for_data(&s, Tf::M15).iter().any(|i| i.level == IssueLevel::Error && i.at == "root"));
    assert!(!validate_for_data(&s, Tf::M5).iter().any(|i| i.level == IssueLevel::Error));
    s.entry_when.cite = Some("icc.swing".into());
    assert!(!validate(&s).iter().any(|i| i.level == IssueLevel::Note));
}

#[test]
fn hash_covers_behaviour_and_nothing_else() {
    let a = templates(0).remove(2);
    let mut b = a.clone();
    b.id = "other".into();
    b.name = "Other".into();
    b.description = "x".into();
    b.notes = "y".into();
    b.version = 9;
    b.status = StrategyStatus::Champion;
    b.created_at = 5;
    b.parent = Some("p".into());
    b.entry_when.note = Some("z".into());
    b.entry_when.cite = Some("card".into());
    let b = seal(b, 77);
    assert_eq!((a.hash.as_str(), b.updated_at), (b.hash.as_str(), 77));
    assert_eq!(a.hash.len(), 64);
    let mut seen = std::collections::BTreeSet::from([a.hash.clone()]);
    for n in numbers(&a) {
        let c = with_number(&a, &n.path, n.values[0] + 1.0).unwrap();
        assert!(seen.insert(c.hash), "{} does not change the hash", n.path);
    }
    assert!(seen.insert(seal(StrategySpec { side: SideFilter::Long, ..a.clone() }, 0).hash));
    assert!(seen.insert(seal(StrategySpec { base_tf: Tf::H1, ..a }, 0).hash));
}

#[test]
fn numbers_round_trip_by_path() {
    let s = &templates(0)[1];
    let paths: Vec<String> = numbers(s).into_iter().map(|n| n.path).collect();
    assert_eq!(
        paths,
        ["entry_when.rules[0].when.fast", "entry_when.rules[0].when.slow", "entry_when.rules[1].when.length", "stop.multiple", "target.r", "management.trail_atr", "risk_pct"]
    );
    let mut r = Rng::new(3);
    for _ in 0..200 {
        let s = random_spec(&mut r);
        for n in numbers(&s) {
            let v = n.values[0];
            let same = with_number(&s, &n.path, v).unwrap();
            assert_eq!(diff(&s, &same), vec![], "{}", n.path);
            for x in [v + 1.0, v * 0.5] {
                if let Ok(c) = with_number(&s, &n.path, x) {
                    assert_eq!(numbers(&c).iter().find(|m| m.path == n.path).unwrap().values, [x]);
                    assert_eq!(diff(&s, &c).len(), usize::from(x != v), "{} {v} {x}", n.path);
                }
            }
        }
    }
    let on = with_number(s, "management.breakeven_at_r", 1.0).unwrap();
    assert_eq!(on.management.breakeven_at_r, Some(1.0));
}

#[test]
fn bad_numbers_are_refused_in_words() {
    let s = &templates(0)[1];
    for (path, v, part) in [
        ("target.x", 1.0, "no number"),
        ("", 1.0, "no number"),
        ("target.r", f64::NAN, "not a number"),
        ("target.r", -1.0, "above 0"),
        ("entry_when.rules[1].when.length", 20.5, "whole number"),
        ("entry_when.rules[1].when.length", 1e12, "whole number"),
        ("entry_when.rules[1].when.length", 0.0, "from 1 to 500"),
        ("entry_when.rules[0].when.fast", 60.0, "shorter"),
        ("risk_pct", 6.0, "at most 5"),
    ] {
        let e = with_number(s, path, v).unwrap_err();
        assert!(e.contains(part), "{path} {v}: {e}");
    }
}

#[test]
fn removing_rules() {
    let s = &templates(0)[2];
    let less = without_rule(s, "london").unwrap();
    assert_eq!(walk::children(&less.entry_when).len(), 2);
    assert_ne!(less.hash, s.hash);
    assert_eq!(without_rule(s, "all"), None);
    assert_eq!(without_rule(s, "nothing-like-it"), None);
    // The efficiency filter alone cannot tell a long from a short.
    let r = &templates(0)[3];
    assert_eq!(without_rule(r, "stretched"), None);
    assert_eq!(walk::children(&without_rule(r, "trending").unwrap().entry_when).len(), 1, "an empty not disappears");
    assert_eq!(without_rule(&spec(TF, All { rules: vec![rule("a", VwapSide {})] }), "a"), None);
}

#[test]
fn diff_follows_rules_by_id() {
    let a = templates(0).remove(1);
    let mut b = a.clone();
    b.target = TargetRule::RMultiple { r: 3.0 };
    b.name = "New".into();
    if let All { rules } = &mut b.entry_when.when {
        rules.reverse();
        rules[0].when = MaSide { tf: Tf::H4, kind: MaKind::Ema, length: 50 };
        rules.push(rule("extra", VwapSide {}));
        rules.remove(1);
    }
    let text: Vec<String> = diff(&a, &b)
        .iter()
        .map(|c| format!("{}: {} -> {}", c.path, c.before.as_deref().unwrap_or("-"), c.after.as_deref().unwrap_or("-")))
        .collect();
    assert_eq!(
        text,
        [
            "name: Moving-average trend follower -> New",
            "target.r: 4 -> 3",
            "rule bigger-trend.tf: H1 -> H4",
            "rule cross: The 20-bar EMA crosses above the 50-bar EMA on 15 min -> -",
            "rule extra: - -> Close above the day's volume-weighted average price",
        ]
    );
    assert_eq!(diff(&a, &a), vec![]);
}

#[test]
fn templates_are_valid_distinct_and_honest() {
    let all = templates(42);
    assert_eq!(all.len(), 5);
    let hashes: std::collections::BTreeSet<_> = all.iter().map(|t| &t.hash).collect();
    assert_eq!(hashes.len(), 5);
    for t in &all {
        assert_eq!(errors(t), Vec::<String>::new(), "{}", t.name);
        assert!(!validate(t).iter().any(|i| i.level == IssueLevel::Warning), "{}: {:?}", t.name, validate(t));
        assert!(t.description.contains("example") && t.description.contains("not trading advice"));
        assert_eq!(serde_json::from_str::<StrategySpec>(&serde_json::to_string(t).unwrap()).unwrap(), *t);
    }
}

#[test]
fn descriptions_read_as_english() {
    let d = |c| describe(&c);
    assert_eq!(d(MaSide { tf: TF, kind: MaKind::Ema, length: 50 }), "Close above the 50-bar EMA on 15 min");
    assert_eq!(d(Channel { tf: TF, length: 20 }), "Close above the highest high of the previous 20 bars on 15 min");
    assert_eq!(d(Rsi { tf: TF, length: 14, is: Cmp::Below, value: 30.0 }), "RSI over 14 bars is below 30 on 15 min");
    assert_eq!(describe::describe_for(&Rsi { tf: TF, length: 14, is: Cmp::Below, value: 30.0 }, Direction::Short), "RSI over 14 bars is above 70 on 15 min");
    assert_eq!(d(Not { rule: Box::new(rule("x", Channel { tf: TF, length: 2 })) }), "Not: close above the highest high of the previous 2 bars on 15 min");
    assert_eq!(d(Retrace { tf: TF, min_frac: 0.29, max_frac: 0.618 }), "Price has given back 29% to 61.8% of the last leg up on 15 min");
    let mut r = Rng::new(1);
    for _ in 0..100 {
        walk::each(&random_spec(&mut r).entry_when, &mut |x, _, _| {
            let t = d(x.when.clone());
            assert!(t.len() > 8 && !t.contains('{') && t.chars().next().is_some_and(char::is_uppercase), "{t}");
        });
    }
}

// Reading text.

fn rules(t: &TextStrategy) -> Vec<Condition> {
    walk::children(&t.spec.entry_when).iter().map(|r| r.when.clone()).collect()
}
fn read(text: &str) -> TextStrategy {
    from_text(text, 0)
}

#[test]
fn the_example_sentence_is_read_completely() {
    let t = read(
        "Buy when the 15 minute closes above the last swing high during London, only if price is above the 50 EMA on the 1 hour, \
         stop 1.5 ATR, target 2R, risk 0.5%, no trades 30 minutes around high impact news, max 2 trades a day",
    );
    assert_eq!(t.not_understood, Vec::<String>::new());
    assert_eq!(
        rules(&t),
        [
            BreakOfStructure { tf: Tf::M15, within_bars: 1 },
            SessionIn { sessions: vec![SessionName::London, SessionName::LondonNewYork] },
            MaSide { tf: Tf::H1, kind: MaKind::Ema, length: 50 },
            NewsClear { minutes_before: 30, minutes_after: 30, min_impact: Impact::High },
        ]
    );
    assert_eq!((t.spec.side, t.spec.base_tf, t.spec.risk_pct), (SideFilter::Long, Tf::M15, 0.5));
    assert_eq!(t.spec.stop, StopRule::Atr { tf: Tf::M15, multiple: 1.5 });
    assert_eq!(t.spec.target, TargetRule::RMultiple { r: 2.0 });
    assert_eq!(t.spec.management.max_trades_per_day, Some(2));
    assert_eq!(errors(&t.spec), Vec::<String>::new());
    let assumed: Vec<&str> = t.issues.iter().filter(|i| i.message.starts_with("Assumed")).map(|i| i.at.as_str()).collect();
    assert_eq!(assumed, ["entry"], "only the entry type was left open");
}

#[test]
fn synonyms() {
    let one = |text: &str, want: Condition| {
        let t = read(text);
        assert_eq!((rules(&t), &t.not_understood), (vec![want], &vec![]), "{text}");
    };
    let bos = |tf, within_bars| BreakOfStructure { tf, within_bars };
    one("long on a break of structure on the 5m", bos(Tf::M5, 3));
    one("go long after a BOS on M5 within the last 6 bars", bos(Tf::M5, 6));
    one("Buy if H1 candle closes over the previous swing high", bos(Tf::H1, 1));
    one("sell when the 4h closes below the last swing low", bos(Tf::H4, 1));
    one("trade both ways, break of structure, 15-min", bos(Tf::M15, 3));
    one("Buy when wave confirmed", Wave { state: WaveState::WaveConfirmed });
    one("Buy a confirmed wave", Wave { state: WaveState::WaveConfirmed });
    let rsi = |tf, length, is, value| Rsi { tf, length, is, value };
    one("Buy when RSI is below 30 on the 15m chart", rsi(Tf::M15, 14, Cmp::Below, 30.0));
    one("buy when rsi(7) < 25 on h1", rsi(Tf::H1, 7, Cmp::Below, 25.0));
    one("Sell when RSI is above 70 on the 30 min", rsi(Tf::M30, 14, Cmp::Below, 30.0));
    one("buy, RSI oversold", rsi(Tf::M15, 14, Cmp::Below, 30.0));
    one("buy above VWAP", VwapSide {});
    one("short when price is below vwap", VwapSide {});
    one("buy above the 200 period moving average", MaSide { tf: Tf::M15, kind: MaKind::Sma, length: 200 });
    one("buy when the 20 EMA crosses above the 50 EMA on the hourly", MaCross { tf: Tf::H1, kind: MaKind::Ema, fast: 20, slow: 50 });
    one("sell when the 20 EMA crosses below the 50 EMA", MaCross { tf: Tf::M15, kind: MaKind::Ema, fast: 20, slow: 50 });
    one("buy a 20 bar breakout on the daily", Channel { tf: Tf::D1, length: 20 });
    one("buy when price closes above the highest high of the last 20 bars", Channel { tf: Tf::M15, length: 20 });
    one("buy when price pulls back 38% to 62%", Retrace { tf: Tf::M15, min_frac: 0.38, max_frac: 0.62 });
    one("buy during the New York session", SessionIn { sessions: vec![SessionName::NewYork, SessionName::LondonNewYork] });
    one("buy in the london new york overlap", SessionIn { sessions: vec![SessionName::LondonNewYork] });
    one("buy a bullish engulfing candle on the 1 hour", Candle { tf: Tf::H1, pattern: CandlePattern::Engulfing });
    let low = |k| LevelReaction { kinds: vec![k], reactions: vec![TouchKind::Rejection, TouchKind::WickOnly], within_bars: 3 };
    one("buy a rejection of the previous day's low", low(LevelKind::PriorDayLow));
    one("sell when price rejects yesterday's high", low(LevelKind::PriorDayLow));
    one("buy and avoid asia", Not { rule: Box::new(Rule { note: Some("asia".into()), ..rule("r1", SessionIn { sessions: vec![SessionName::Asia] }) }) });
}

#[test]
fn trade_management_phrases() {
    let t = read(
        "Buy a break of structure on 15m. Move stop to breakeven at 1R; trailing stop 3 ATR; time stop after 20 bars; \
         stop below the last swing low; risk reward 1:3; risk 1 percent per trade; no more than 3 trades per day",
    );
    assert_eq!(t.not_understood, Vec::<String>::new());
    let m = &t.spec.management;
    assert_eq!((m.breakeven_at_r, m.trail_atr, m.time_stop_bars, m.max_trades_per_day), (Some(1.0), Some(3.0), Some(20), Some(3)));
    assert_eq!(t.spec.stop, StopRule::Swing { tf: Tf::M15, buffer_atr: 0.1 });
    assert_eq!((t.spec.target.clone(), t.spec.risk_pct), (TargetRule::RMultiple { r: 3.0 }, 1.0));
    let t = read("Buy when wave confirmed, stop beyond the correction, target the next level");
    assert_eq!(t.not_understood, Vec::<String>::new());
    assert_eq!((t.spec.stop, t.spec.target), (StopRule::WaveCorrection { buffer_atr: 0.1 }, TargetRule::NextLevel { min_r: 1.5 }));
}

#[test]
fn nothing_is_silently_dropped() {
    let left = |text: &str| read(text).not_understood;
    assert_eq!(left("Buy above VWAP when Mercury is in retrograde"), ["Mercury is in retrograde"]);
    assert_eq!(left("Buy above VWAP, stop 20 pips"), ["stop 20 pips"]);
    assert_eq!(left("Buy above VWAP on the 3 minute chart"), ["3 minute"]);
    assert_eq!(left("Buy above the 200 day moving average"), ["above the 200 day moving average"], "days are not this chart's bars");
    // Words that turn the meaning around take their whole clause with them.
    let t = read("Buy above VWAP, exit when RSI is above 70");
    assert_eq!((rules(&t).len(), t.not_understood), (1, vec!["exit when RSI is above 70".to_string()]));
    let t = read("Buy above VWAP, or RSI below 30");
    assert_eq!((rules(&t).len(), t.not_understood), (1, vec!["or RSI below 30".to_string()]));
    let t = read("Buy above VWAP and sell when RSI is above 70");
    assert_eq!((t.spec.side, rules(&t).len(), t.not_understood), (SideFilter::Long, 1, vec!["sell when RSI is above 70".to_string()]));
    assert_eq!(left("Buy when price closes below the last swing low"), ["closes below the last swing low"]);
    // A long below its average is a real condition, only turned around.
    let t = read("Buy when price is below the 20 EMA");
    assert!(matches!(&rules(&t)[..], [Not { .. }]) && t.not_understood.is_empty());
    let t = read("Buy when price is above VWAP or RSI is below 30");
    assert!(matches!(&rules(&t)[..], [Any { rules }] if rules.len() == 2), "{:?}", rules(&t));
    let t = read("Buy above VWAP, risk 50%");
    assert!(errors(&t.spec).iter().any(|e| e.contains("risk_pct")), "an absurd number is kept and refused, not replaced");
}

#[test]
fn every_word_is_accounted_for() {
    // Unusual input must come back as an error or a leftover, and never crash.
    for text in ["", " ", "\u{1F680}\u{1F680}", "....,,,;;;", "buy", "-5", "1e999 99999999999999999999999999 EMA", "\u{645}\u{631}\u{62d}\u{628}\u{627} buy", "rsi", "stop", "ema ema ema", "between to and", "%%%:::", "Ünïcödé — “quotes” 15m"] {
        let t = read(text);
        assert!(t.issues.iter().any(|i| i.level == IssueLevel::Error), "{text:?} looks runnable");
    }
    let words = [
        "buy", "sell", "when", "the", "15", "minute", "closes", "above", "below", "last", "swing", "high", "low", "rsi", "30", "ema", "50", "or", "not",
        "and", ",", "stop", "atr", "1.5", "target", "2r", "risk", "%", "london", "news", "no", "max", "trades", "a", "day", "banana", "crosses", "-", ":",
    ];
    let mut r = Rng::new(11);
    for _ in 0..4_000 {
        let text = (0..1 + r.below(14)).map(|_| words[r.below(words.len() as u64) as usize]).collect::<Vec<_>>().join(" ");
        let t = read(&text);
        if text.contains("banana") {
            assert!(t.not_understood.iter().any(|n| n.contains("banana")), "{text:?} lost a word: {:?}", t.not_understood);
        }
        // "not below" is stored as "above", so only texts without "below" must show the word itself.
        if text.contains("not") && !text.contains("below") {
            let kept = t.not_understood.iter().any(|n| n.contains("not")) || t.understood.iter().any(|n| n.contains("Not: "));
            assert!(kept, "{text:?} lost its not: {:?} {:?}", t.understood, t.not_understood);
        }
    }
}
