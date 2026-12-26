//! Turns a trader's sentence into a strategy without guessing. Every word is either used, harmless filler, or
//! handed back in `not_understood`. A half-understood condition is worse than none, so a clause whose logic
//! is unclear is handed back whole.
mod phrases;
mod tokens;

use crate::eval::mirror_level;
use crate::templates::NO_MANAGEMENT;
use crate::{describe, seal, validate};
use phrases::{Found, Setting};
use tokens::{Clause, Kind, Token};
use traddy_domain::*;

/// Words that carry no condition by themselves. Anything that could change the meaning is not in here.
const FILLER: [&str; 58] = [
    "the", "a", "an", "is", "are", "be", "of", "its", "at", "when", "whenever", "if", "only", "on", "in", "and", "with", "also", "then", "price",
    "please", "i", "want", "to", "me", "we", "use", "using", "trade", "trades", "trading", "enter", "entry", "for", "while", "must", "should", "it",
    "chart", "timeframe", "signal", "strategy", "setup", "that", "this", "has", "have", "there", "during", "within", "provided", "but", "&", "bar",
    "candle", "session", "after", "take",
];
const NEGATIONS: [&str; 13] =
    ["not", "no", "never", "don't", "dont", "unless", "avoid", "except", "without", "isn't", "outside", "skip", "doesn't"];
/// Exits by condition do not exist in a strategy, so these clauses cannot be used at all.
const EXITS: [&str; 5] = ["exit", "exits", "cover", "leave", "reverse"];

struct Draft {
    when: Condition,
    up: Option<bool>,
    phrase: String,
    negate: bool,
    assumed: Option<&'static str>,
    /// Drafts that share a number are alternatives to each other.
    any: Option<usize>,
    tf: Option<Tf>,
}

#[derive(Default)]
struct Reader {
    drafts: Vec<Draft>,
    settings: Vec<(Setting, String, Option<Tf>)>,
    not_understood: Vec<String>,
    side: Option<SideFilter>,
    /// A bar length that stood alone, such as "On the 1 hour," applies to the next clause.
    carried: Option<Tf>,
}

fn word(t: &Token) -> &str {
    match &t.kind {
        Kind::Word(w) => w,
        _ => "",
    }
}

impl Reader {
    fn clause(&mut self, text: &str, c: &Clause) {
        let slice = |from: usize, to: usize| text[c[from].from..c[to - 1].to].trim().to_string();
        let mut used = vec![false; c.len()];
        let mut found: Vec<(usize, usize, Found)> = Vec::new();
        let mut lengths: Vec<(usize, Tf, bool)> = Vec::new();
        let mut i = 0;
        while i < c.len() {
            let n = if let Some((n, f)) = phrases::read(&c[i..]) {
                found.push((i, i + n, f));
                n
            } else if let Some((n, tf, tied)) = phrases::bar_length(&c[i..]) {
                lengths.push((i, tf, tied));
                n
            } else {
                i += 1;
                continue;
            };
            used[i..i + n].fill(true);
            i += n;
        }
        let left = |list: &[&str]| c.iter().zip(&used).any(|(t, u)| !u && list.contains(&word(t)));
        let conditions = found.iter().filter(|f| matches!(f.2, Found::Rule { .. })).count();
        let sides: Vec<SideFilter> = found
            .iter()
            .filter_map(|f| if let Found::Set(Setting::Side(s)) = f.2 { Some(s) } else { None })
            .collect();
        let negate = left(&NEGATIONS);
        let either = left(&["or"]);
        let split = c.iter().zip(&used).any(|(t, u)| !u && word(t) == "and");
        // Reasons to hand the clause back instead of guessing what it meant.
        let other_side = sides.iter().any(|s| self.side.is_some_and(|mine| mine != *s)) || sides.windows(2).any(|w| w[0] != w[1]);
        let unclear_not = negate && conditions != 1;
        let unclear_or = either && (conditions < 2 || split || negate);
        if left(&EXITS) || other_side || unclear_not || unclear_or {
            self.not_understood.push(slice(0, c.len()));
            return;
        }
        let group = either.then_some(self.drafts.len());
        let starts: Vec<usize> = found.iter().map(|f| f.0).collect();
        for (from, to, f) in found {
            // "... on the 1 hour" belongs to the phrase before it, "the 15 minute closes ..." to the one after.
            let next = starts.iter().copied().find(|s| *s > from).unwrap_or(c.len());
            let after = lengths.iter().find(|l| l.2 && l.0 >= to && l.0 < next).map(|l| l.1);
            let before = lengths.iter().rev().find(|l| l.0 < from).map(|l| l.1);
            let tf = after.or(before).or(self.carried);
            let phrase = slice(from, to);
            match f {
                Found::Rule { when, up, assumed } => self.drafts.push(Draft { when, up, phrase, negate, assumed, any: group, tf }),
                Found::Set(Setting::Side(s)) => {
                    self.side = Some(s);
                    self.settings.push((Setting::Side(s), phrase, None));
                }
                Found::Set(s) => self.settings.push((s, phrase, tf)),
                Found::Window(n) => {
                    let d = self.drafts.last_mut();
                    if let Some(d) = d
                        && let Condition::BreakOfStructure { within_bars, .. } | Condition::LevelReaction { within_bars, .. } = &mut d.when
                    {
                        *within_bars = n;
                        d.assumed = None;
                    } else {
                        self.not_understood.push(phrase);
                    }
                }
            }
        }
        self.carried = if starts.is_empty() { lengths.last().map(|l| l.1).or(self.carried) } else { None };
        // Negations and "or" now live in the rules built above.
        for (t, u) in c.iter().zip(used.iter_mut()) {
            *u |= (negate && NEGATIONS.contains(&word(t))) || (either && word(t) == "or");
        }
        let mut i = 0;
        while i < c.len() {
            let from = i;
            while i < c.len() && !used[i] {
                i += 1;
            }
            let dull = |t: &Token| FILLER.contains(&word(t));
            if let Some(a) = (from..i).find(|k| !dull(&c[*k])) {
                let b = (a..i).rfind(|k| !dull(&c[*k])).unwrap_or(a);
                self.not_understood.push(slice(a, b + 1));
            }
            i = i.max(from + 1);
        }
    }
}

pub fn from_text(text: &str, now: Ms) -> TextStrategy {
    let mut r = Reader::default();
    for c in tokens::clauses(text) {
        r.clause(text, &c);
    }
    let mut issues = Vec::new();
    let mut understood = Vec::new();
    let mut assume = |at: &str, message: String| issues.push(SpecIssue { level: IssueLevel::Warning, at: at.into(), message: format!("Assumed: {message}") });

    let side = r.side.unwrap_or_else(|| {
        let ups: Vec<bool> = r.drafts.iter().filter(|d| !d.negate).filter_map(|d| d.up).collect();
        let s = if !ups.is_empty() && ups.iter().all(|u| !u) { SideFilter::Short } else { SideFilter::Long };
        assume("side", format!("{} only, because the text does not say which side.", if s == SideFilter::Short { "short" } else { "long" }));
        s
    });
    // Rules are checked when the shortest bar named in the text closes.
    let named = r.drafts.iter().filter(|d| crate::walk::tf_of(&d.when).is_some()).filter_map(|d| d.tf).min();
    let wave = r.drafts.iter().any(|d| matches!(d.when, Condition::Wave { .. }));
    let base_tf = named.or(r.carried).unwrap_or_else(|| {
        let tf = if wave { Tf::M5 } else { Tf::M15 };
        assume("base_tf", format!("{} bars, because the text names no bar length.", tf.label()));
        tf
    });

    let mut rules: Vec<Rule> = Vec::new();
    let mut last_group = None;
    for (n, d) in r.drafts.into_iter().enumerate() {
        let mut when = d.when;
        set_tf(&mut when, d.tf.unwrap_or(base_tf));
        let short = side == SideFilter::Short;
        // Strategies store the long form. What the trader wrote for a short is turned around here.
        if short {
            match &mut when {
                Condition::Rsi { is, value, .. } => {
                    *is = if *is == Cmp::Below { Cmp::Above } else { Cmp::Below };
                    *value = 100.0 - *value;
                }
                Condition::LevelReaction { kinds, .. } => kinds.iter_mut().for_each(|k| *k = mirror_level(*k)),
                _ => {}
            }
        }
        let mut negate = d.negate;
        if d.up.is_some_and(|up| up == short) {
            // Being on the other side of an average is simply "not". An event in the other direction, such as
            // a close below a swing low in a long strategy, has no equivalent.
            if matches!(when, Condition::MaSide { .. } | Condition::VwapSide {}) {
                negate = !negate;
            } else {
                r.not_understood.push(d.phrase);
                continue;
            }
        }
        if let Some(a) = d.assumed {
            assume(&format!("r{}", n + 1), a.into());
        }
        let id = format!("r{}", n + 1);
        let mut rule = Rule { id: id.clone(), when, cite: None, note: Some(d.phrase.clone()) };
        if negate {
            rule = Rule { id: format!("{id}-not"), when: Condition::Not { rule: Box::new(rule) }, cite: None, note: None };
        }
        let dir = if short { Direction::Short } else { Direction::Long };
        understood.push(format!("\"{}\" became: {}", d.phrase, describe::describe_for(&rule.when, dir)));
        match (d.any, rules.last_mut()) {
            (Some(g), Some(Rule { when: Condition::Any { rules }, .. })) if last_group == Some(g) => rules.push(rule),
            (Some(g), _) => {
                last_group = Some(g);
                rules.push(Rule { id: format!("any{g}"), when: Condition::Any { rules: vec![rule] }, cite: None, note: None });
            }
            (None, _) => rules.push(rule),
        }
    }
    if rules.is_empty() {
        issues.push(SpecIssue {
            level: IssueLevel::Error,
            at: "entry_when".into(),
            message: "No entry condition was understood. Say when to enter, for example \"when the 15 minute closes above the last swing high\".".into(),
        });
    }

    let (mut entry, mut stop, mut target, mut risk) = (None, None, None, None);
    let mut management = NO_MANAGEMENT;
    for (s, phrase, tf) in r.settings {
        let tf = tf.unwrap_or(base_tf);
        let (fresh, became) = match s {
            Setting::Side(s) => (true, format!("{s:?} trades").to_lowercase()),
            Setting::Entry(e) => {
                let text = format!("enter {}", describe::entry(&e));
                (entry.replace(e).is_none(), text)
            }
            Setting::Stop(mut x) => {
                if let StopRule::Atr { tf: t, .. } | StopRule::Swing { tf: t, .. } = &mut x {
                    *t = tf;
                }
                let text = format!("stop {}", describe::stop(&x));
                (stop.replace(x).is_none(), text)
            }
            Setting::Target(x) => {
                let text = format!("target {}", describe::target(&x));
                (target.replace(x).is_none(), text)
            }
            Setting::Risk(x) => (risk.replace(x).is_none(), format!("risk {}% per trade", describe::num(x))),
            Setting::Breakeven(x) => (management.breakeven_at_r.replace(x).is_none(), format!("stop to breakeven at {}R", describe::num(x))),
            Setting::Trail(x) => (management.trail_atr.replace(x).is_none(), format!("trailing stop {} ATR", describe::num(x))),
            Setting::TimeStop(n) => (management.time_stop_bars.replace(n).is_none(), format!("close after {n} bars")),
            Setting::MaxTrades(n) => (management.max_trades_per_day.replace(n).is_none(), format!("at most {n} trades a day")),
        };
        if !fresh {
            issues.push(SpecIssue {
                level: IssueLevel::Warning,
                at: phrase.clone(),
                message: format!("This setting is given twice. The last one is used: {became}."),
            });
        }
        understood.push(format!("\"{phrase}\" became: {became}"));
    }
    let mut assume = |at: &str, message: &str| issues.push(SpecIssue { level: IssueLevel::Warning, at: at.into(), message: format!("Assumed: {message}") });
    if entry.is_none() {
        assume("entry", "enter at the next bar's open.");
    }
    let stop = stop.unwrap_or_else(|| {
        assume("stop", "a stop of 1.5 ATR, because the text gives none.");
        StopRule::Atr { tf: base_tf, multiple: 1.5 }
    });
    let target = target.unwrap_or_else(|| {
        assume("target", "a target of 2R, because the text gives none.");
        TargetRule::RMultiple { r: 2.0 }
    });
    let risk_pct = risk.unwrap_or_else(|| {
        assume("risk_pct", "0.5% risk per trade, because the text gives none.");
        0.5
    });
    if let StopRule::Swing { .. } | StopRule::WaveCorrection { .. } = stop {
        assume("stop", "a buffer of 0.1 ATR beyond the stop's price.");
    }
    if let Some(EntryRule::Limit { .. } | EntryRule::Stop { .. }) = entry {
        assume("entry", "the entry order is cancelled after 4 bars.");
    }

    let first_line = text.trim().lines().next().unwrap_or("");
    let short: String = first_line.chars().take(48).collect();
    let name = match (short.is_empty(), short.len() < first_line.len()) {
        (true, _) => "Strategy from text".to_string(),
        (_, true) => format!("{}...", short.trim_end()),
        _ => short,
    };
    let spec = seal::seal(
        StrategySpec {
            id: format!("text-{}", &sha256(text.as_bytes())[..12]),
            name,
            version: 1,
            status: StrategyStatus::Draft,
            description: text.trim().into(),
            side,
            base_tf,
            entry_when: Rule { id: "all".into(), when: Condition::All { rules }, cite: None, note: None },
            entry: entry.unwrap_or(EntryRule::Market {}),
            stop,
            target,
            management,
            risk_pct,
            notes: String::new(),
            parent: None,
            created_at: now,
            updated_at: now,
            hash: String::new(),
        },
        now,
    );
    issues.extend(validate::validate(&spec));
    TextStrategy { spec, understood, not_understood: r.not_understood, issues }
}

fn set_tf(c: &mut Condition, to: Tf) {
    use Condition::*;
    if let BreakOfStructure { tf, .. }
    | Retrace { tf, .. }
    | MaSide { tf, .. }
    | MaCross { tf, .. }
    | Rsi { tf, .. }
    | Channel { tf, .. }
    | AtrRank { tf, .. }
    | Efficiency { tf, .. }
    | Candle { tf, .. } = c
    {
        *tf = to;
    }
}
