//! Reads short notes about which way an event moves a market. Whatever the note does not say stays empty.
use crate::title;
use std::collections::HashSet;
use traddy_domain::*;
use traddy_market::registry;

/// What a note calls an event result: better or worse than expected.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Word {
    Sense(bool),
    Move(PriceMove),
    Inverse,
    Not,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Sides {
    better: Option<PriceMove>,
    worse: Option<PriceMove>,
}

/// Only a name that means exactly one instrument counts. "Gold" could be spot, a future or a fund.
fn instrument(all: &[Instrument], heading: &str) -> Option<String> {
    let found = registry::resolve(all, heading);
    if found.status == "ok" { found.matches.into_iter().next().map(|i| i.id) } else { None }
}

/// A heading is a Markdown heading, or a short line that is nothing but an instrument name.
fn heading<'a>(all: &[Instrument], line: &'a str) -> Option<&'a str> {
    let t = line.trim();
    let bare = t.trim_start_matches('#');
    if bare.len() < t.len() {
        return Some(bare.trim());
    }
    let plain = t.trim_matches(|c| matches!(c, '*' | '_' | ':' | ' '));
    instrument(all, plain).map(|_| plain)
}

/// "Jobless claims: good news bearish" stands on its own, even without a dash in front.
fn is_statement(line: &str) -> bool {
    line.split_once(": ").is_some_and(|(name, rest)| meanings(name).is_empty() && !names_nothing(name) && words(name).len() <= 8 && !meanings(rest).is_empty())
}

fn is_bullet(line: &str) -> bool {
    ["- ", "* ", "+ ", "\u{2022}"].iter().any(|b| line.trim_start().starts_with(b))
}

/// Splits running text at sentence ends, but not after an abbreviation such as "U.S.".
fn sentences(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let word: String = chars[..i].iter().rev().take_while(|c| !c.is_whitespace()).collect();
        let ends = *c == '.' && chars.get(i + 1).is_none_or(|n| n.is_whitespace()) && !word.contains('.') && !(word.chars().count() == 1 && word.chars().all(char::is_alphabetic));
        if *c == ';' || ends { out.push(String::new()) } else if let Some(s) = out.last_mut() { s.push(*c) }
    }
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| s.chars().any(char::is_alphanumeric)).collect()
}

/// Words with their byte position. `=` is kept, everything else that is not a letter or digit separates.
fn words(s: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (i, c) in s.char_indices() {
        if c == '=' {
            out.push((i, "=".into()));
            open = false;
        } else if c.is_alphanumeric() || c == '\'' {
            if !open {
                out.push((i, String::new()));
            }
            if let Some(w) = out.last_mut() {
                w.1.extend(c.to_lowercase());
            }
            open = true;
        } else {
            open = false;
        }
    }
    out
}

/// The words that carry meaning, with their positions. "good for X" is a direction, "good news" a result.
fn meanings(s: &str) -> Vec<(usize, Word)> {
    let w = words(s);
    let mut out = Vec::new();
    for (i, (at, word)) in w.iter().enumerate() {
        let next = w.get(i + 1).map(|x| x.1.as_str());
        let m = match word.as_str() {
            "good" if next == Some("for") => Word::Move(PriceMove::Up),
            "bad" if next == Some("for") => Word::Move(PriceMove::Down),
            "good" | "green" | "better" | "positive" => Word::Sense(true),
            "bad" | "red" | "worse" | "negative" => Word::Sense(false),
            "bullish" | "up" | "rises" | "rise" => Word::Move(PriceMove::Up),
            "bearish" | "down" | "falls" | "fall" => Word::Move(PriceMove::Down),
            "inverse" | "inversely" | "inverted" => Word::Inverse,
            "not" | "never" | "no" | "don't" | "doesn't" | "can't" | "unless" => Word::Not,
            _ => continue,
        };
        out.push((*at, m));
    }
    out
}

/// Pairs results with directions. Anything that does not pair cleanly gives nothing.
fn sides(m: &[(usize, Word)]) -> Option<Sides> {
    let mut out = Sides::default();
    let list: Vec<Word> = m.iter().map(|x| x.1).filter(|w| *w != Word::Inverse).collect();
    let inverse = list.len() < m.len();
    if list.contains(&Word::Not) || list.len() % 2 == 1 {
        return None;
    }
    for pair in list.chunks(2) {
        let (good, way) = match pair {
            [Word::Sense(g), Word::Move(w)] | [Word::Move(w), Word::Sense(g)] if matches!(list[0], Word::Sense(_)) == matches!(pair[0], Word::Sense(_)) => (*g, *w),
            _ => return None,
        };
        let slot = if good { &mut out.better } else { &mut out.worse };
        if slot.is_some_and(|s| s != way) {
            return None;
        }
        *slot = Some(way);
    }
    if inverse {
        // An inverse market falls on good news and rises on bad news; a note saying otherwise contradicts itself.
        let full = Sides { better: Some(PriceMove::Down), worse: Some(PriceMove::Up) };
        if out.better.is_some_and(|b| Some(b) != full.better) || out.worse.is_some_and(|w| Some(w) != full.worse) {
            return None;
        }
        return Some(full);
    }
    (!list.is_empty()).then_some(out)
}

/// "Red = bad news" explains a colour. Returns true when the clause is only that.
fn is_legend(clause: &str, m: &[(usize, Word)]) -> bool {
    let explains = words(clause).iter().any(|(_, w)| matches!(w.as_str(), "=" | "means" | "is"));
    explains && matches!(m, [(_, Word::Sense(a)), (_, Word::Sense(b))] if a == b)
}

/// Removes emphasis and counts trailing asterisks, the author's own mark for importance.
fn weight(name: &str) -> (String, u8) {
    let t = name.replace('\\', "");
    let t = t.trim();
    let lead = t.chars().take_while(|c| *c == '*').count();
    let trail = t.chars().rev().take_while(|c| *c == '*' || *c == ' ').filter(|c| *c == '*').count();
    let clean = t.trim_matches(|c| matches!(c, '*' | ' ' | '_')).to_string();
    (clean, trail.saturating_sub(lead).min(4) as u8)
}

/// Text that names no event: only a currency, the word news, or filler.
fn names_nothing(s: &str) -> bool {
    words(s).iter().all(|(_, w)| matches!(w.as_str(), "usd" | "us" | "jpy" | "eur" | "news" | "all" | "the" | "for" | "data" | "any" | "when" | "if"))
}

fn event_name(s: &str) -> String {
    let t = s.trim().trim_matches(|c: char| matches!(c, '(' | ':' | ',' | '-' | '\u{2013}') || c.is_whitespace());
    // The currency is implied by the calendar; titles there do not repeat it.
    t.strip_prefix("USD ").or(t.strip_prefix("JPY ")).unwrap_or(t).trim().to_string()
}

pub fn parse(text: &str, namespace: &str) -> (Vec<NewsHypothesis>, Vec<String>) {
    let mut out: Vec<NewsHypothesis> = Vec::new();
    let mut unread: Vec<String> = Vec::new();
    let mut ids = HashSet::new();
    let all = registry::built_in();
    let mut market: Option<String> = None;
    let mut default: Option<(Sides, String)> = None;

    // Wrapped lines belong together; bullets, blank lines, headings and full statements start something new.
    let mut blocks: Vec<(bool, String)> = Vec::new();
    let mut joined = false;
    let mut said_all = false;
    for line in text.lines() {
        if let Some(h) = heading(&all, line) {
            blocks.push((true, h.to_string()));
            joined = false;
        } else if line.trim().is_empty() {
            joined = false;
        } else if joined && !is_bullet(line) && !said_all && !is_statement(line) {
            if let Some(b) = blocks.last_mut() {
                b.1.push(' ');
                b.1.push_str(line.trim());
            }
        } else {
            let t = line.trim();
            let t = if is_bullet(line) { t.chars().skip(1).collect::<String>() } else { t.to_string() };
            said_all = !is_bullet(line) && sides(&meanings(t.trim())).is_some_and(|s| s.better.is_some() && s.worse.is_some());
            blocks.push((false, t.trim().to_string()));
            joined = true;
        }
    }

    for (is_heading, block) in blocks {
        if is_heading {
            market = instrument(&all, &block);
            default = None;
            continue;
        }
        let Some(id) = &market else {
            unread.push(block);
            continue;
        };
        for clause in sentences(&block) {
            let m = meanings(&clause);
            if is_legend(&clause, &m) {
                // The usual reading, green for good, is the one used everywhere here. The opposite never pairs.
                continue;
            }
            let colon = clause.find(": ").or_else(|| clause.strip_suffix(':').map(str::len));
            let phrase = m.first().map(|x| x.0).unwrap_or(clause.len());
            let bracket = clause.find('(').unwrap_or(clause.len());
            let names = &clause[..colon.unwrap_or(clause.len()).min(phrase).min(bracket)];
            let stated = sides(&m);
            if names_nothing(names) {
                match stated {
                    // Red and green are often written as two clauses; the second completes the first.
                    Some(s) => {
                        let (mut d, mut said) = default.take().unwrap_or_default();
                        d.better = s.better.or(d.better);
                        d.worse = s.worse.or(d.worse);
                        said = if said.is_empty() { clause.clone() } else { format!("{said}; {clause}") };
                        default = Some((d, said));
                    }
                    None => unread.push(clause.clone()),
                }
                continue;
            }
            for raw in names.split(',') {
                let (clean, stars) = weight(raw);
                // Asterisks may also follow the phrase: "Claims (inverse) **".
                let stars = stars.max(weight(&clause).1);
                let event = event_name(&clean);
                let count = title::key(&event).split(' ').filter(|w| !w.is_empty()).count();
                if count == 0 || count > 8 || !event.chars().any(char::is_alphabetic) {
                    unread.push(if raw.trim().is_empty() { clause.clone() } else { raw.trim().to_string() });
                    continue;
                }
                // Words about direction that cannot be read must not be replaced by the section's default.
                let (s, original) = match (&default, m.is_empty()) {
                    (Some((d, said)), true) => (*d, format!("{clause} [{said}]")),
                    _ => (stated.unwrap_or_default(), clause.clone()),
                };
                let hash = sha256(format!("{namespace}|{id}|{}|{original}", title::key(&event)).as_bytes());
                let hid = format!("belief_{}", &hash[..16]);
                if !ids.insert(hid.clone()) {
                    continue;
                }
                out.push(NewsHypothesis {
                    id: hid,
                    instrument_id: id.clone(),
                    event,
                    if_better: s.better,
                    if_worse: s.worse,
                    weight: stars,
                    namespace: namespace.into(),
                    original,
                    verdict: HypothesisVerdict::NotTested,
                    evidence: None,
                });
            }
        }
    }
    (out, unread)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PriceMove::{Down, Up};

    /// Invented events in the layout such notes use.
    const NOTES: &str = "# Example notes\nSome introduction.\n\n\
        ## US30\nWidget Orders; Harbor Statement *; Chair Example Speaks ****. Teapot Prices m/m, Teapot Prices y/y: \
        a bad surprise sends US30 up (inverse). Lantern Balance (Green = Bullish); Kite Index; U.S. Ferry Report **.\n\n\
        ## USD/JPY\nGreen means a better number. USD Lantern Balance green bearish/red bullish; USD Ferry PMI red bearish/green bullish. \
        Teapot Prices m/m, Core Teapot Prices m/m: bad news bearish, good news bullish.\n\n\
        ## XAU/USD\nHarbor Notes; Better USD news good for XAU; worse USD news bad for XAU. Example Speech; Kite Index ***; Ferry PMI red bullish; Last Item *.\n\n\
        ## Other matters\nTest everything; trust nothing.\n";

    fn find<'a>(b: &'a [NewsHypothesis], id: &str, event: &str) -> &'a NewsHypothesis {
        b.iter().find(|h| h.instrument_id == id && h.event == event).unwrap_or_else(|| panic!("{id} {event}"))
    }

    #[test]
    fn reads_the_layout() {
        let (b, unread) = parse(NOTES, "Example");
        let sides = |id: &str, e: &str| {
            let h = find(&b, id, e);
            (h.if_better, h.if_worse, h.weight)
        };
        assert_eq!(b.len(), 17);
        assert_eq!(sides("US30", "Widget Orders"), (None, None, 0));
        assert_eq!(sides("US30", "Harbor Statement"), (None, None, 1));
        assert_eq!(sides("US30", "Chair Example Speaks"), (None, None, 4));
        assert_eq!(sides("US30", "Teapot Prices y/y"), (Some(Down), Some(Up), 0));
        assert_eq!(sides("US30", "Lantern Balance"), (Some(Up), None, 0), "the other side was not stated");
        assert_eq!(sides("US30", "U.S. Ferry Report"), (None, None, 2));
        assert_eq!(sides("USDJPY", "Lantern Balance"), (Some(Down), Some(Up), 0));
        assert_eq!(sides("USDJPY", "Ferry PMI"), (Some(Up), Some(Down), 0));
        assert_eq!(sides("USDJPY", "Core Teapot Prices m/m"), (Some(Up), Some(Down), 0));
        assert_eq!(sides("XAUUSD", "Harbor Notes"), (None, None, 0), "a default speaks for the items below it only");
        assert_eq!(sides("XAUUSD", "Example Speech"), (Some(Up), Some(Down), 0));
        assert_eq!(sides("XAUUSD", "Kite Index"), (Some(Up), Some(Down), 3));
        assert_eq!(sides("XAUUSD", "Ferry PMI"), (None, Some(Up), 0), "an item's own words replace the default");
        assert_eq!(sides("XAUUSD", "Last Item"), (Some(Up), Some(Down), 1), "a mark before the full stop counts");
        assert_eq!(unread, ["Some introduction.", "Test everything; trust nothing."]);
        assert!(b.iter().all(|h| h.namespace == "Example" && h.verdict == HypothesisVerdict::NotTested));
        assert!(find(&b, "XAUUSD", "Kite Index").original.contains("good for XAU"));
        assert_eq!(b.iter().map(|h| &h.id).collect::<HashSet<_>>().len(), b.len());
    }

    #[test]
    fn unclear_words_leave_both_sides_empty() {
        for s in ["Kite Index bullish", "Kite Index not bullish on good news", "Kite Index good news bullish, good news bearish",
            "Kite Index good and bad news bullish", "Kite Index: green bullish (inverse)", "Kite Index bullish/bearish"] {
            let (b, _) = parse(&format!("## US30\n{s}"), "Example");
            assert_eq!((b[0].if_better, b[0].if_worse, b[0].original.as_str()), (None, None, s), "{s}");
        }
        let (b, _) = parse("US30:\n- Kite Index: bullish on good news, bearish on bad news\n* Ferry **\n", "Example");
        assert_eq!((b[0].if_better, b[0].if_worse), (Some(Up), Some(Down)));
        assert_eq!((b[1].event.as_str(), b[1].weight), ("Ferry", 2));
    }

    #[test]
    fn a_list_without_dashes_is_read_line_by_line() {
        let text = "## US30\nKite Index: good news bearish, bad news bullish\nFerry PMI: good news bullish, bad news bearish\nLantern Balance\nHarbor Notes: good news\nbullish, bad news bearish\n";
        let (b, u) = parse(text, "Example");
        let sides = |e: &str| (find(&b, "US30", e).if_better, find(&b, "US30", e).if_worse);
        assert_eq!((b.len(), u.len()), (4, 0), "{b:?}");
        assert_eq!((sides("Kite Index"), sides("Ferry PMI")), ((Some(Down), Some(Up)), (Some(Up), Some(Down))));
        assert_eq!((sides("Lantern Balance"), sides("Harbor Notes")), ((None, None), (Some(Up), Some(Down))), "a wrapped line still belongs to its start");
    }

    #[test]
    fn nothing_is_lost_and_nothing_panics() {
        assert_eq!(parse("", "x"), (vec![], vec![]));
        let (b, u) = parse("Kite Index bullish", "x");
        assert!(b.is_empty() && u.len() == 1, "no heading, no instrument");
        let (b, u) = parse("## Gold\nKite Index good news bullish", "x");
        assert!(b.is_empty() && u.len() == 1, "gold names several instruments, so none is chosen");
        let long = "## US30\none two three four five six seven eight nine ten";
        assert_eq!(parse(long, "x").1.len(), 1);
        for s in ["## US30\n;;;***.: ,,", "## US30\n:", "## US30\n\u{e9}\u{e9}: \u{e9} good news up", "#", "## \u{1f600}\n(((", "## US30\ngood", "## US30\n(green = bullish)"] {
            parse(s, "x");
        }
    }
}
