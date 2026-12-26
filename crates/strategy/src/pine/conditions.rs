//! Turns rules into Pine expressions, and keeps track of what each bar length has to calculate.
use crate::{describe, walk};
use std::collections::{BTreeMap, BTreeSet};
use traddy_domain::*;

/// Two expressions: one that is true when the rule certainly holds and one that is true when it certainly does
/// not. While an indicator is still `na` every comparison is false, so both are, exactly like "unknown" in the
/// Rust interpreter. `not` therefore swaps them instead of negating.
#[derive(Clone)]
pub struct Pair {
    pub yes: String,
    pub no: String,
}

fn pair(yes: String, no: String) -> Pair {
    Pair { yes, no }
}

#[derive(Default)]
struct Block {
    lines: Vec<String>,
    /// Values handed to the chart, with the name each has there.
    exports: Vec<(String, String)>,
    known: BTreeMap<String, String>,
    structure: bool,
}

pub struct Builder {
    pub base: Tf,
    pub inputs: Vec<String>,
    /// Library functions in use.
    pub uses: BTreeSet<&'static str>,
    pub rules: Vec<String>,
    pub unsupported: Vec<String>,
    blocks: BTreeMap<Tf, Block>,
    counter: u32,
}

impl Builder {
    pub fn new(base: Tf) -> Self {
        Self { base, inputs: vec![], uses: BTreeSet::from(["f_down"]), rules: vec![], unsupported: vec![], blocks: BTreeMap::new(), counter: 0 }
    }

    pub fn float(&mut self, label: &str, value: f64) -> String {
        self.input(format!("input.float({}, {}, minval=0)", float(value), quote(label)))
    }
    fn input(&mut self, call: String) -> String {
        let name = format!("i{}", self.inputs.len() + 1);
        self.inputs.push(format!("{name} = {call}"));
        name
    }

    /// A value calculated on bars of `tf`, as a name that can be used on the chart. Only ever the value of a
    /// closed bar.
    pub fn value(&mut self, tf: Tf, expr: &str) -> String {
        let base = self.base;
        let block = self.blocks.entry(tf).or_default();
        if let Some(name) = block.known.get(expr) {
            return name.clone();
        }
        self.counter += 1;
        let name = format!("v{}", self.counter);
        if tf == base {
            block.lines.push(format!("{name} = {expr}"));
        } else {
            block.lines.push(format!("x{} = {expr}", self.counter));
            block.exports.push((format!("x{}", self.counter), name.clone()));
        }
        block.known.insert(expr.into(), name.clone());
        name
    }

    /// One of the results of `f_structure` on a bar length.
    pub fn structure(&mut self, tf: Tf, part: &str) -> String {
        self.uses.insert("f_structure");
        let block = self.blocks.entry(tf).or_default();
        let s = format!("s{}", tf.minutes());
        if !block.structure {
            block.structure = true;
            block.lines.push(format!(
                "[{s}_hi, {s}_lo, {s}_up_age, {s}_down_age, {s}_up_from, {s}_up_to, {s}_down_from, {s}_down_to] = f_structure(swing_left, swing_right)"
            ));
        }
        self.value(tf, &format!("{s}_{part}"))
    }

    pub fn needs_structure(&self) -> bool {
        self.uses.contains("f_structure")
    }

    /// The code that calculates everything asked for so far.
    pub fn blocks(&self) -> String {
        let mut out = String::new();
        for (tf, b) in &self.blocks {
            if *tf == self.base {
                out += &format!("// {} (this chart)\n{}\n\n", tf.label(), b.lines.join("\n"));
                continue;
            }
            let m = tf.minutes();
            let locals: Vec<String> = b.exports.iter().flat_map(|(x, _)| [x.clone(), format!("{x}[1]")]).collect();
            let names: Vec<String> = b.exports.iter().flat_map(|(_, v)| [format!("{v}_now"), format!("{v}_before")]).collect();
            out += &format!(
                "// {}: a bar still forming on this length is never used. Until it closes, the one before it counts.\nf_bars_{m}() =>\n    {}\n    int bar_end = time_close\n    [{}, bar_end]\n",
                tf.label(),
                b.lines.join("\n    "),
                locals.join(", ")
            );
            let period = if *tf == Tf::D1 { "1D".to_string() } else { m.to_string() };
            out += &format!(
                "[{}, end_{m}] = request.security(syminfo.tickerid, \"{period}\", f_bars_{m}(), gaps=barmerge.gaps_off, lookahead=barmerge.lookahead_off)\nclosed_{m} = end_{m} <= time_close\n",
                names.join(", ")
            );
            for (_, v) in &b.exports {
                out += &format!("{v} = closed_{m} ? {v}_now : {v}_before\n");
            }
            out.push('\n');
        }
        out
    }

    /// Values fetched from other bar lengths, to respect the platform's limit.
    pub fn most_exports(&self) -> usize {
        self.blocks.values().map(|b| b.exports.len() * 2 + 1).max().unwrap_or(0)
    }

    /// Long and short version of a rule, or nothing when Pine cannot express it. `inverted` rules sit under a
    /// `not` and need their "certainly not" side written out too.
    pub fn rule(&mut self, r: &Rule, inverted: bool) -> Option<[Pair; 2]> {
        match &r.when {
            Condition::All { rules } | Condition::Any { rules } => {
                let all = matches!(r.when, Condition::All { .. });
                let parts: Vec<[Pair; 2]> = rules.iter().filter_map(|c| self.rule(c, inverted)).collect();
                if parts.is_empty() {
                    return None;
                }
                let (yes, no) = if all { (" and ", " or ") } else { (" or ", " and ") };
                let join = |side: usize| {
                    let list = |f: &dyn Fn(&Pair) -> String, sep: &str| {
                        let items: Vec<String> = parts.iter().map(|p| f(&p[side])).collect();
                        if items.len() == 1 { items[0].clone() } else { format!("({})", items.join(sep)) }
                    };
                    pair(list(&|p| p.yes.clone(), yes), list(&|p| p.no.clone(), no))
                };
                Some([join(0), join(1)])
            }
            Condition::Not { rule } => {
                let [l, s] = self.rule(rule, true)?;
                Some([pair(l.no, l.yes), pair(s.no, s.yes)])
            }
            leaf => self.leaf(leaf, inverted),
        }
    }

    fn leaf(&mut self, c: &Condition, inverted: bool) -> Option<[Pair; 2]> {
        let what = describe::describe(c);
        if let Some(tf) = walk::tf_of(c)
            && tf < self.base
        {
            self.unsupported.push(format!("{what} (Pine cannot reliably read bars shorter than the chart's)"));
            return None;
        }
        let made = [Direction::Long, Direction::Short].map(|d| self.expression(c, d));
        let [Ok(long), Ok(short)] = made else {
            let why = made.into_iter().find_map(Result::err).unwrap_or_default();
            self.unsupported.push(format!("{what} ({why})"));
            return None;
        };
        self.counter += 1;
        let n = self.counter;
        self.rules.push(format!("// {}", one_line(&what)));
        let mut named = |p: Pair, side: &str| {
            self.rules.push(format!("r{n}_{side} = {}", p.yes));
            if inverted {
                self.rules.push(format!("r{n}_{side}_not = {}", p.no));
            }
            pair(format!("r{n}_{side}"), format!("r{n}_{side}_not"))
        };
        Some([named(long, "long"), named(short, "short")])
    }

    fn expression(&mut self, c: &Condition, dir: Direction) -> Result<Pair, String> {
        let long = dir == Direction::Long;
        // Comparison operators that mean "beyond" and "not beyond" for this side.
        let (beyond, not_beyond) = if long { (">", "<=") } else { ("<", ">=") };
        let side = |a: &str, b: &str| pair(format!("{a} {beyond} {b}"), format!("{a} {not_beyond} {b}"));
        let average = |kind: MaKind, length: &str| match kind {
            MaKind::Ema => format!("ta.ema(close, {length})"),
            MaKind::Sma => format!("ta.sma(close, {length})"),
        };
        Ok(match c {
            Condition::All { .. } | Condition::Any { .. } | Condition::Not { .. } => return Err("nested group".into()),
            Condition::Wave { .. } => return Err("the wave engine follows several swings on two bar lengths at once and is not reproduced in Pine".into()),
            Condition::LevelReaction { .. } => return Err("levels and their reactions are not reproduced in Pine".into()),
            Condition::NewsClear { .. } => return Err("Pine has no access to an economic calendar".into()),
            Condition::BreakOfStructure { tf, within_bars } => {
                let n = self.named_int("Break of structure: bars back", *within_bars, *tf);
                let age = self.structure(*tf, if long { "up_age" } else { "down_age" });
                pair(format!("{age} < {n}"), format!("{age} >= {n}"))
            }
            Condition::Retrace { tf, min_frac, max_frac } => {
                let min = self.named_float("Smallest share given back", *min_frac, *tf);
                let max = self.named_float("Largest share given back", *max_frac, *tf);
                let (from, to) = if long { ("up_from", "up_to") } else { ("down_from", "down_to") };
                let (from, to) = (self.structure(*tf, from), self.structure(*tf, to));
                let close = self.value(*tf, "close");
                let (size, back) = if long {
                    (format!("({to} - {from})"), format!("({to} - {close})"))
                } else {
                    (format!("({from} - {to})"), format!("({close} - {to})"))
                };
                pair(
                    format!("{size} > 0 and {back} >= {min} * {size} and {back} <= {max} * {size}"),
                    format!("{size} <= 0 or {back} < {min} * {size} or {back} > {max} * {size}"),
                )
            }
            Condition::MaSide { tf, kind, length } => {
                let n = self.named_int("Average length", *length, *tf);
                let (close, ma) = (self.value(*tf, "close"), self.value(*tf, &average(*kind, &n)));
                side(&close, &ma)
            }
            Condition::MaCross { tf, kind, fast, slow } => {
                let f = average(*kind, &self.named_int("Fast average length", *fast, *tf));
                let s = average(*kind, &self.named_int("Slow average length", *slow, *tf));
                let (f1, s1) = (self.value(*tf, &f), self.value(*tf, &s));
                let (f0, s0) = (self.value(*tf, &format!("{f}[1]")), self.value(*tf, &format!("{s}[1]")));
                let (now, was) = (side(&f1, &s1), side(&f0, &s0));
                pair(
                    format!("{} and {}", now.yes, was.no),
                    format!("not na({f0}) and not na({s0}) and ({} or {})", now.no, was.yes),
                )
            }
            Condition::Rsi { tf, length, is, value } => {
                let n = self.named_int("RSI length", *length, *tf);
                let level = self.named_float("RSI value for longs", *value, *tf);
                let rsi = self.value(*tf, &format!("ta.rsi(close, {n})"));
                let level = if long { level } else { format!("100 - {level}") };
                if (*is == Cmp::Above) == long {
                    pair(format!("{rsi} > {level}"), format!("{rsi} <= {level}"))
                } else {
                    pair(format!("{rsi} < {level}"), format!("{rsi} >= {level}"))
                }
            }
            Condition::Channel { tf, length } => {
                let n = self.named_int("Channel length", *length, *tf);
                let edge = if long { format!("ta.highest(high, {n})[1]") } else { format!("ta.lowest(low, {n})[1]") };
                let (close, edge) = (self.value(*tf, "close"), self.value(*tf, &edge));
                side(&close, &edge)
            }
            Condition::VwapSide {} => {
                self.uses.insert("f_vwap");
                let v = self.value(self.base, "f_vwap()");
                side("close", &v)
            }
            Condition::AtrRank { tf, min_pct, max_pct } => {
                let min = self.named_float("Lowest volatility rank", *min_pct, *tf);
                let max = self.named_float("Highest volatility rank", *max_pct, *tf);
                let rank = self.value(*tf, "ta.percentrank(ta.atr(14), 100)");
                pair(format!("{rank} >= {min} and {rank} <= {max}"), format!("{rank} < {min} or {rank} > {max}"))
            }
            Condition::Efficiency { tf, length, min } => {
                self.uses.insert("f_efficiency");
                let n = self.named_int("Efficiency length", *length, *tf);
                let min = self.named_float("Smallest efficiency", *min, *tf);
                let e = self.value(*tf, &format!("f_efficiency({n})"));
                pair(format!("{e} >= {min}"), format!("{e} < {min}"))
            }
            Condition::SessionIn { sessions } => {
                self.uses.insert("f_session");
                // The close of the bar, which is when the trade would be placed.
                let now = self.value(self.base, "f_session(time_close)");
                let is: Vec<String> = sessions.iter().map(|s| format!("{now} == {}", session_code(*s))).collect();
                let not: Vec<String> = sessions.iter().map(|s| format!("{now} != {}", session_code(*s))).collect();
                pair(is.join(" or "), not.join(" and "))
            }
            Condition::Candle { tf, pattern } => {
                let test = match (pattern, long) {
                    (CandlePattern::StrongBody, true) => "close > open and (close - open) * 10 >= (high - low) * 6",
                    (CandlePattern::StrongBody, false) => "close < open and (open - close) * 10 >= (high - low) * 6",
                    (CandlePattern::RejectionWick, true) => {
                        "math.min(open, close) > low and (math.min(open, close) - low) * 2 >= high - low and math.min(open, close) - low >= math.abs(close - open) * 2"
                    }
                    (CandlePattern::RejectionWick, false) => {
                        "high > math.max(open, close) and (high - math.max(open, close)) * 2 >= high - low and high - math.max(open, close) >= math.abs(close - open) * 2"
                    }
                    (CandlePattern::Engulfing, true) => {
                        "close > open and close[1] < open[1] and close >= open[1] and open <= close[1] and close - open > open[1] - close[1]"
                    }
                    (CandlePattern::Engulfing, false) => {
                        "close < open and close[1] > open[1] and close <= open[1] and open >= close[1] and open - close > close[1] - open[1]"
                    }
                    (CandlePattern::InsideBar, _) => "high <= high[1] and low >= low[1]",
                };
                let needs_previous = matches!(pattern, CandlePattern::Engulfing | CandlePattern::InsideBar);
                let test = if needs_previous { format!("na(close[1]) ? na : {test} ? 1 : 0") } else { format!("{test} ? 1 : 0") };
                let v = self.value(*tf, &test);
                pair(format!("{v} == 1"), format!("{v} == 0"))
            }
        })
    }

    /// One input per number, shared by the long and the short version of the same rule.
    fn named_int(&mut self, label: &str, value: u32, tf: Tf) -> String {
        let label = format!("{label}, {}", tf.label());
        self.shared(&format!("input.int({value}, {}, minval=1)", quote(&label)))
    }
    fn named_float(&mut self, label: &str, value: f64, tf: Tf) -> String {
        let label = format!("{label}, {}", tf.label());
        self.shared(&format!("input.float({}, {}, minval=0)", float(value), quote(&label)))
    }
    fn shared(&mut self, call: &str) -> String {
        if let Some(i) = self.inputs.iter().position(|l| l.ends_with(&format!(" = {call}"))) {
            return format!("i{}", i + 1);
        }
        self.input(call.into())
    }
}

fn session_code(s: SessionName) -> u32 {
    match s {
        SessionName::Closed => 0,
        SessionName::Asia => 1,
        SessionName::London => 2,
        SessionName::NewYork => 3,
        SessionName::LondonNewYork => 4,
        SessionName::OffHours => 5,
    }
}

/// Always with a decimal point, so Pine reads it as a float.
pub fn float(x: f64) -> String {
    let s = format!("{x}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// A Pine string literal. Names come from people, so quotes and line breaks must not end the string.
pub fn quote(s: &str) -> String {
    format!("\"{}\"", one_line(s).replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || c == '\u{2028}' || c == '\u{2029}' { ' ' } else { c }).collect::<String>().trim().to_string()
}
