//! Splits a sentence into words, numbers and clauses, remembering where each came from.
use traddy_domain::Tf;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Word(String),
    Num(f64),
    /// `%` or `:`.
    Sign(char),
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: Kind,
    /// Byte range in the original text.
    pub from: usize,
    pub to: usize,
}

/// Tokens between two punctuation marks. A clause is the largest unit one phrase can span.
pub type Clause = Vec<Token>;

/// Words that begin a new thought even without punctuation before them.
const OPENERS: [&str; 5] = ["unless", "but", "except", "provided", "sell"];

pub fn clauses(text: &str) -> Vec<Clause> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|c| c.1);
    let end = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let digit = |i: usize| at(i).is_some_and(|c| c.is_ascii_digit());
    let letter = |c: char| c.is_alphabetic() || c == '\'' || c == '\u{2019}';
    let mut out: Vec<Clause> = vec![Vec::new()];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let from = i;
        let before_is_free = i == 0 || at(i - 1).is_some_and(|p| p.is_whitespace() || p == '(');
        if digit(i) || (c == '.' && digit(i + 1) && before_is_free) || (c == '-' && before_is_free && digit(i + 1)) {
            i += 1;
            while digit(i) || (at(i) == Some('.') && digit(i + 1) && !text[chars[from].0..end(i)].contains('.')) {
                i += 1;
            }
            // A number too long to be one is infinite here and fails validation later.
            let n = text[chars[from].0..end(i)].parse().unwrap_or(f64::NAN);
            push(&mut out, Kind::Num(n), chars[from].0, end(i));
            // "30-70" is a range.
            if at(i) == Some('-') && digit(i + 1) {
                push(&mut out, Kind::Word("to".into()), end(i), end(i + 1));
                i += 1;
            }
        } else if letter(c) {
            while at(i).is_some_and(letter) {
                i += 1;
            }
            let word = text[chars[from].0..end(i)].to_lowercase().replace('\u{2019}', "'");
            if OPENERS.contains(&word.as_str()) && !joins_sides(out.last()) {
                out.push(Vec::new());
            }
            let kind = number_word(&word).map_or(Kind::Word(word), Kind::Num);
            push(&mut out, kind, chars[from].0, end(i));
        } else {
            match c {
                '%' | ':' => push(&mut out, Kind::Sign(c), chars[i].0, end(i + 1)),
                ',' | ';' | '.' | '\n' | '!' | '?' => out.push(Vec::new()),
                '>' | '<' | '=' | '&' | '|' | '+' | '$' | '/' => push(&mut out, Kind::Word(c.to_string()), chars[i].0, end(i + 1)),
                _ => {}
            }
            i += 1;
        }
    }
    out.retain(|c| !c.is_empty());
    out
}

/// "buy and sell when" is one phrase; "buy when this and sell when that" is two.
fn joins_sides(clause: Option<&Clause>) -> bool {
    let word = |back: usize| match clause.and_then(|c| c.len().checked_sub(back).and_then(|i| c.get(i))).map(|t| &t.kind) {
        Some(Kind::Word(w)) => w.as_str(),
        _ => "",
    };
    ["and", "or", "&", "/"].contains(&word(1)) && ["buy", "long", "longs"].contains(&word(2))
}

fn push(out: &mut [Clause], kind: Kind, from: usize, to: usize) {
    if let Some(c) = out.last_mut() {
        c.push(Token { kind, from, to });
    }
}

fn number_word(w: &str) -> Option<f64> {
    Some(match w {
        "one" => 1.0,
        "two" => 2.0,
        "three" => 3.0,
        "four" => 4.0,
        "five" => 5.0,
        "ten" => 10.0,
        "fifteen" => 15.0,
        "twenty" => 20.0,
        "thirty" => 30.0,
        "fifty" => 50.0,
        _ => return None,
    })
}

/// What a pattern matched.
#[derive(Debug, Clone, Default)]
pub struct Hit {
    /// Tokens used.
    pub len: usize,
    pub nums: Vec<f64>,
    words: Vec<String>,
}

impl Hit {
    pub fn has(&self, options: &str) -> bool {
        options.split('|').any(|o| self.words.iter().any(|w| w == o))
    }
}

const SKIP: [&str; 9] = ["the", "a", "an", "is", "are", "be", "of", "its", "at"];

/// Matches a pattern at the start of `tokens`. Elements are separated by spaces: `#` is a number, `a|b` is a
/// choice, and a leading `?` makes an element optional. Small words between elements are passed over.
pub fn hit(tokens: &[Token], pattern: &str) -> Option<Hit> {
    let mut h = Hit::default();
    let mut i = 0;
    for element in pattern.split(' ') {
        let (optional, choice) = element.strip_prefix('?').map_or((false, element), |e| (true, e));
        let mut j = i;
        loop {
            let ok = match tokens.get(j).map(|t| &t.kind) {
                Some(Kind::Num(_)) => choice == "#",
                Some(Kind::Word(w)) => choice.split('|').any(|c| c == w),
                Some(Kind::Sign(s)) => choice.split('|').any(|c| c.chars().eq([*s])),
                None => false,
            };
            if ok {
                match &tokens[j].kind {
                    Kind::Num(n) => h.nums.push(*n),
                    Kind::Word(w) => h.words.push(w.clone()),
                    Kind::Sign(_) => {}
                }
                i = j + 1;
                break;
            }
            let small = matches!(tokens.get(j).map(|t| &t.kind), Some(Kind::Word(w)) if SKIP.contains(&w.as_str()));
            if small && i > 0 {
                j += 1;
            } else if optional {
                break;
            } else {
                return None;
            }
        }
    }
    h.len = i;
    (i > 0).then_some(h)
}

/// A bar length in any common spelling, and how many tokens it took.
pub fn timeframe(tokens: &[Token]) -> Option<(usize, Tf)> {
    const M: &str = "m|min|mins|minute|minutes";
    const H: &str = "h|hr|hrs|hour|hours";
    let minutes = |n: f64, unit: f64| Tf::ALL.into_iter().find(|t| t.minutes() as f64 == n * unit);
    let n = |h: &Hit| h.nums.first().copied().unwrap_or(f64::NAN);
    for (pattern, unit) in [
        (format!("# {M}"), 1.0),
        (format!("# {H}"), 60.0),
        ("# d|day".into(), 1440.0),
        ("m #".into(), 1.0),
        ("h #".into(), 60.0),
        ("d #".into(), 1440.0),
    ] {
        if let Some(h) = hit(tokens, &pattern) {
            return Some((h.len, minutes(n(&h), unit)?));
        }
    }
    hit(tokens, "hourly").map(|h| (h.len, Tf::H1)).or_else(|| hit(tokens, "daily").map(|h| (h.len, Tf::D1)))
}
