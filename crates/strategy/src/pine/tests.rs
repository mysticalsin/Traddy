//! Mechanical checks of the generated text. They cannot replace the platform's compiler, but they catch what
//! usually breaks: unbalanced brackets, wrong indentation, unknown names.
use crate::testkit::*;
use crate::tests_runner::random_spec;
use crate::{seal, templates, to_pine};
use std::collections::BTreeSet;
use traddy_domain::*;

/// Every built-in name the generator may use, all part of Pine v6.
const KNOWN: &str = "indicator strategy input.int input.float input.bool input.string timeframe.in_seconds runtime.error \
 request.security syminfo.tickerid syminfo.mintick syminfo.pointvalue barmerge.gaps_off barmerge.lookahead_off time time_close \
 barstate.isconfirmed barstate.islast bar_index open high low close hlc3 volume na nz ta.ema ta.sma ta.rsi ta.atr ta.highest ta.lowest \
 ta.percentrank math.floor math.ceil math.round math.max math.min math.abs math.sign math.sum dayofmonth dayofweek hour minute \
 plotshape plot plot.style_cross shape.triangleup shape.triangledown location.belowbar location.abovebar size.small color.teal \
 color.orange color.gray color.red color.green color.white label.new label.delete str.tostring alert alert.freq_once_per_bar_close \
 strategy.fixed strategy.commission.cash_per_contract strategy.entry strategy.exit strategy.long strategy.short strategy.cancel_all \
 strategy.close_all strategy.position_size strategy.position_avg_price strategy.equity strategy.convert_to_symbol strategy.opentrades \
 strategy.opentrades.entry_bar_index currency.USD";
const WORDS: &str = "if else and or not true false var float int bool string label simple";

/// Words the language keeps for itself. A variable or parameter with such a name does not compile.
const RESERVED: &str = "to by for while switch in import export method type enum catch class do ellipse is polygon range return struct text throw try";

/// The code with comments removed and the contents of strings blanked.
fn bare(line: &str) -> String {
    let (mut out, mut quote, mut chars) = (String::new(), None, line.chars().peekable());
    while let Some(c) = chars.next() {
        match quote {
            Some(_) if c == '\\' => {
                chars.next();
            }
            Some(q) if c == q => {
                quote = None;
                out.push('"');
            }
            Some(_) => {}
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                out.push('"');
            }
            None if c == '/' && chars.peek() == Some(&'/') => break,
            None => out.push(c),
        }
    }
    assert!(quote.is_none(), "open string: {line}");
    out
}

fn names(code: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = code;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() || c == '_') {
        // Skips numbers' own letters, which do not occur in generated code.
        let tail = &rest[i..];
        let end = tail.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(tail.len());
        out.push((tail[..end].to_string(), tail[end..].trim_start().to_string()));
        rest = &tail[end..];
    }
    out
}

pub fn lint(script: &str) {
    assert!(script.starts_with("//@version=6\n"));
    assert!(!script.contains('\t') && script.is_ascii(), "tabs or odd characters");
    let known: BTreeSet<&str> = KNOWN.split_whitespace().chain(WORDS.split_whitespace()).collect();
    let mut declared: BTreeSet<String> = BTreeSet::new();
    let mut previous = (0, false);
    for line in script.lines() {
        let code = bare(line);
        if code.trim().is_empty() {
            continue;
        }
        let mut open = Vec::new();
        for c in code.chars() {
            match c {
                '(' | '[' => open.push(c),
                ')' => assert_eq!(open.pop(), Some('('), "{line}"),
                ']' => assert_eq!(open.pop(), Some('['), "{line}"),
                _ => {}
            }
        }
        assert!(open.is_empty(), "unbalanced: {line}");
        let indent = code.len() - code.trim_start().len();
        assert!(indent.is_multiple_of(4), "indentation: {line}");
        assert!(indent <= previous.0 + if previous.1 { 4 } else { 0 }, "unexpected indent: {line}");
        assert!(!previous.1 || indent == previous.0 + 4, "missing block: {line}");
        let t = code.trim();
        if let Some((_, rest)) = t.split_once(" and ").or_else(|| t.split_once(" or ")) {
            assert!(!rest.contains("ta."), "a calculation that \"and\" or \"or\" may skip: {line}");
        }
        previous = (indent, t.starts_with("if ") || t == "else" || t.ends_with("=>"));

        let found = names(&code);
        // Declarations: "x = ...", "[a, b] = ..." and "f(type a, type b) => ...".
        let function = t.contains("=>");
        let tuple = t.starts_with('[') && t.contains("] = ");
        let head = if function { t.split("=>").next() } else if tuple { t.split("] = ").next() } else { None };
        if let Some(h) = head {
            declared.extend(names(h).into_iter().map(|n| n.0));
        } else if let Some((left, _)) = t.split_once(" = ")
            && !left.contains('(')
        {
            declared.extend(names(left).pop().map(|n| n.0));
        }
        assert!(!declared.iter().any(|d| RESERVED.split(' ').any(|r| r == d)), "reserved name declared in: {line}");
        for (n, after) in found {
            let argument = after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>") && indent + n.len() < code.len() && code.contains('(');
            assert!(known.contains(n.as_str()) || declared.contains(&n) || argument, "unknown name {n} in: {line}");
        }
    }
}

#[test]
fn templates_and_random_strategies_pass_the_checks() {
    let mut r = Rng::new(5);
    let mut all = templates(0);
    all.extend((0..300).map(|_| random_spec(&mut r)));
    for s in all {
        let p = to_pine(&s, &gold());
        lint(&p.indicator);
        lint(&p.strategy);
        assert!(p.strategy.contains("process_orders_on_close=false") && p.strategy.contains("margin_long=0, margin_short=0") && p.indicator.contains("barstate.isconfirmed"));
        assert!(!p.indicator.contains("lookahead_on"));
        assert!(p.unsupported.is_empty() || p.indicator.contains("INCOMPLETE") && p.indicator.contains("label.new") && p.indicator.contains("send_alerts = input.bool(false"));
    }
}

#[test]
fn what_pine_cannot_do_is_listed() {
    let t = templates(0);
    let list = |i: usize| to_pine(&t[i], &gold()).unsupported;
    assert!(list(0).iter().any(|u| u.starts_with("Wave up")) && list(0).iter().any(|u| u.starts_with("Stop beyond the wave")));
    for x in &t[1..4] {
        assert_eq!(to_pine(x, &gold()).unsupported, Vec::<String>::new(), "{}", x.name);
    }
    assert!(list(4).iter().any(|u| u.contains("levels and their reactions")) && list(4).iter().any(|u| u.starts_with("Target at the next level")));
    let short_bars = spec(Tf::H1, Condition::Channel { tf: Tf::M5, length: 5 });
    let p = to_pine(&short_bars, &gold());
    assert!(p.unsupported[0].contains("shorter than the chart's") && p.indicator.contains("long_ok = false"));
}

#[test]
fn names_typed_by_people_cannot_break_out_of_the_script() {
    let mut s = templates(0).remove(1);
    s.name = "x\", overlay=false)\nalert(\"boo\") // \\".into();
    s.id = "a'\"\\b\n".into();
    let p = to_pine(&seal(s, 0), &gold());
    lint(&p.indicator);
    assert!(!p.indicator.lines().any(|l| l.starts_with("alert(\"boo")));
    assert!(serde_json::from_str::<serde_json::Value>(&p.alert_template).is_ok());
}

#[test]
fn alert_template_has_the_agreed_fields() {
    let t = &templates(0)[1];
    let p = to_pine(t, &gold());
    let v: serde_json::Value = serde_json::from_str(&p.alert_template).unwrap();
    for f in ["event_id", "strategy_id", "strategy_hash", "instrument", "direction", "bar_time", "price", "stop", "target", "secret"] {
        assert!(v.get(f).is_some(), "{f}");
        assert!(p.indicator.contains(&format!("\"{f}\":")), "{f} is missing from the script's message");
    }
    assert_eq!(v["strategy_hash"], t.hash.as_str());
    assert_eq!(v["secret"], "PASTE-YOUR-SECRET");
}

/// Writes scripts, bars and signals for the comparison against a Pine interpreter. Set `PINE_PARITY_DIR`.
#[test]
#[ignore = "only writes files for the manual comparison"]
fn write_parity_files() {
    let Ok(dir) = std::env::var("PINE_PARITY_DIR") else { return };
    let c = |id: &str, when: Condition| {
        let mut s = spec(Tf::M15, when);
        s.id = id.into();
        s.stop = StopRule::Swing { tf: Tf::M15, buffer_atr: 0.5 };
        seal(s, 0)
    };
    use Condition::*;
    let tf = Tf::M15;
    let mut all: Vec<StrategySpec> = templates(0).into_iter().skip(1).take(3).collect();
    all.push(c("bos", BreakOfStructure { tf, within_bars: 2 }));
    all.push(c("retrace", Retrace { tf, min_frac: 0.38, max_frac: 0.62 }));
    all.push(c("vwap", VwapSide {}));
    all.push(c("wick", Candle { tf, pattern: CandlePattern::RejectionWick }));
    all.push(c("engulfing", Candle { tf, pattern: CandlePattern::Engulfing }));
    all.push(c(
        "filters",
        All {
            rules: vec![
                rule("sma", MaSide { tf, kind: MaKind::Sma, length: 30 }),
                rule("rank", AtrRank { tf, min_pct: 40.0, max_pct: 90.0 }),
                rule("eff", Efficiency { tf, length: 10, min: 0.3 }),
                rule("inside", Not { rule: Box::new(rule("i", Candle { tf, pattern: CandlePattern::InsideBar })) }),
                rule("s", SessionIn { sessions: vec![SessionName::Asia, SessionName::NewYork, SessionName::LondonNewYork] }),
            ],
        },
    ));
    all.push(c("retrace-h1", Retrace { tf: Tf::H1, min_frac: 0.3, max_frac: 0.7 }));
    all.push(c("channel-h1", Channel { tf: Tf::H1, length: 12 }));
    all.push(c("bos-h1", BreakOfStructure { tf: Tf::H1, within_bars: 1 }));
    let bars = random_market(21, tf, 5_000);
    std::fs::write(format!("{dir}/bars.json"), serde_json::to_string(&bars).unwrap()).unwrap();
    for s in all {
        let p = to_pine(&s, &gold());
        let signals = run(&s, tf, &bars, &NewsIndex::default());
        std::fs::write(format!("{dir}/{}.pine", s.id), p.indicator).unwrap();
        std::fs::write(format!("{dir}/{}.strategy.pine", s.id), p.strategy).unwrap();
        std::fs::write(format!("{dir}/{}.json", s.id), serde_json::to_string(&signals).unwrap()).unwrap();
    }
}
