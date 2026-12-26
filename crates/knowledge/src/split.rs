//! Cuts a document into passages that can be cited: headings, paragraphs, timestamps or table rows.
use crate::text::floor_char;

/// Longest passage, in bytes of text.
pub const MAX: usize = 1_200;
/// Transcript lines are joined up to this length so that a passage holds a whole thought.
const CUE_TARGET: usize = 700;

pub type Piece = (String, String);

/// `(locator, text)` in reading order. Expects line ends already normalised to `\n`.
pub fn split(file_name: &str, text: &str) -> Vec<Piece> {
    let ext = file_name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default();
    let pieces = match ext.as_str() {
        "csv" | "tsv" => rows(text),
        "srt" | "vtt" => cues(text),
        _ if text.starts_with("WEBVTT") => cues(text),
        _ if is_timed(text) => timed(text),
        "md" | "markdown" => headings(text),
        "" | "txt" | "text" if text.lines().any(|l| heading(l).is_some()) => headings(text),
        _ => paragraphs(text),
    };
    // A subtitle file without a single timestamp still deserves to be read.
    if pieces.is_empty() { paragraphs(text) } else { pieces }
}

/// Cuts long text near sentence ends, else at spaces, else between characters.
fn cut(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while rest.len() > MAX {
        let window = &rest[..floor_char(rest, MAX)];
        let half = window.len() / 2;
        let at = ["\n\n", ". ", "\n", " "]
            .iter()
            .find_map(|s| window.rfind(s).map(|i| i + s.len()).filter(|i| *i > half))
            .unwrap_or(window.len());
        out.push(rest[..at].trim_end());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

fn push(out: &mut Vec<Piece>, locator: &str, text: &str) {
    let parts = cut(text);
    let many = parts.len() > 1;
    for (i, p) in parts.into_iter().enumerate() {
        out.push((if many { format!("{locator}, part {}", i + 1) } else { locator.to_string() }, p.to_string()));
    }
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let title = line.get(level..)?.strip_prefix(' ')?.trim().trim_end_matches('#').trim();
    ((1..=6).contains(&level) && !title.is_empty()).then_some((level, title))
}

fn headings(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut seen = std::collections::HashMap::<String, u32>::new();
    let mut locator = "Start".to_string();
    let mut body = String::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        // A `#` inside a code block is a comment, not a heading.
        if let Some((level, title)) = heading(line).filter(|_| !fenced) {
            push(&mut out, &locator, &body);
            body.clear();
            path.retain(|(l, _)| *l < level);
            path.push((level, title.to_string()));
            locator = path.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join(" > ");
            let n = seen.entry(locator.clone()).or_default();
            *n += 1;
            // Two sections with one name must still have different addresses.
            if *n > 1 {
                locator = format!("{locator} ({n})");
            }
            // The heading stays in the text, so a heading without a body is not lost.
        }
        body.push_str(line);
        body.push('\n');
    }
    push(&mut out, &locator, &body);
    out
}

fn paragraphs(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let pages: Vec<&str> = text.split('\u{c}').collect();
    for (p, page) in pages.iter().enumerate() {
        let mut n = 0;
        let mut body = String::new();
        for line in page.lines().chain([""]) {
            if !line.trim().is_empty() {
                body.push_str(line);
                body.push('\n');
            } else if !body.is_empty() {
                n += 1;
                let locator = if pages.len() > 1 { format!("Page {}, paragraph {n}", p + 1) } else { format!("Paragraph {n}") };
                push(&mut out, &locator, &body);
                body.clear();
            }
        }
    }
    out
}

/// Reads `1:02`, `00:12:31`, `00:12:31,500` or `00:12:31.500` at the start and returns seconds and the rest.
fn stamp(s: &str) -> Option<(u32, &str)> {
    let end = s.find(|c: char| !c.is_ascii_digit() && c != ':').unwrap_or(s.len());
    let parts: Vec<&str> = s[..end].split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || p.len() > 3) || parts[1..].iter().any(|p| p.len() != 2) {
        return None;
    }
    let mut total = 0u32;
    for (i, p) in parts.iter().enumerate() {
        let v: u32 = p.parse().ok()?;
        if i > 0 && v > 59 {
            return None;
        }
        total = total * 60 + v;
    }
    let mut rest = &s[end..];
    if let Some(r) = rest.strip_prefix([',', '.']) {
        let digits = r.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            rest = &r[digits..];
        }
    }
    Some((total, rest))
}

fn clock(s: u32) -> String {
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Joins neighbouring lines until a passage is long enough to make sense alone.
fn join(cues: Vec<(u32, Option<u32>, String)>) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut open: Option<(u32, u32, String)> = None;
    let flush = |out: &mut Vec<Piece>, open: &mut Option<(u32, u32, String)>| {
        if let Some((a, b, t)) = open.take() {
            push(out, &if b > a { format!("{} to {}", clock(a), clock(b)) } else { clock(a) }, &t);
        }
    };
    for (from, to, text) in cues {
        if text.trim().is_empty() {
            continue;
        }
        // A clock that jumps back starts a new recording, never the same passage.
        if open.as_ref().is_some_and(|(_, b, t)| t.len() + text.len() > CUE_TARGET || from < *b) {
            flush(&mut out, &mut open);
        }
        let end = to.unwrap_or(from).max(from);
        match &mut open {
            Some((_, b, t)) => {
                *b = end;
                t.push('\n');
                t.push_str(text.trim());
            }
            None => open = Some((from, end, text.trim().to_string())),
        }
    }
    flush(&mut out, &mut open);
    out
}

fn cues(text: &str) -> Vec<Piece> {
    let mut list: Vec<(u32, Option<u32>, String)> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if let Some((a, b)) = line.split_once("-->")
            && let Some((from, _)) = stamp(a.trim())
        {
            list.push((from, stamp(b.trim()).map(|x| x.0), String::new()));
            continue;
        }
        // The counter line right above a time line is not speech.
        let counter = line.trim().bytes().all(|b| b.is_ascii_digit()) && lines.get(i + 1).is_some_and(|n| n.contains("-->"));
        if let Some(last) = list.last_mut().filter(|_| !counter && !line.trim().is_empty()) {
            if !last.2.is_empty() {
                last.2.push('\n');
            }
            last.2.push_str(&without_tags(line.trim()));
        }
    }
    // Subtitle cues overlap by design; only a real jump back starts a new passage.
    let mut latest = 0;
    for c in &mut list {
        if c.0 < latest && latest - c.0 < 10 {
            c.0 = latest;
        }
        latest = c.1.unwrap_or(c.0).max(c.0);
    }
    join(list)
}

/// Drops `<v Speaker>` and `<i>` style marks from subtitles.
fn without_tags(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('<') {
        match rest[a..].find('>') {
            Some(b) => {
                out.push_str(&rest[..a]);
                rest = &rest[a + b + 1..];
            }
            None => break,
        }
    }
    out + rest
}

fn timed_line(line: &str) -> Option<(u32, &str)> {
    let l = line.trim_start();
    let inner = l.strip_prefix(['[', '(']);
    let (t, rest) = stamp(inner.unwrap_or(l))?;
    match inner {
        Some(_) => Some((t, rest.strip_prefix([']', ')'])?)),
        None => (rest.is_empty() || rest.starts_with([' ', '\t', '-'])).then_some((t, rest)),
    }
}

/// A transcript has a timestamp on at least two lines and on at least a quarter of them.
fn is_timed(text: &str) -> bool {
    let (mut stamps, mut lines) = (0, 0);
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        lines += 1;
        stamps += usize::from(timed_line(l).is_some());
    }
    stamps >= 2 && stamps * 4 >= lines
}

fn timed(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut intro = String::new();
    let mut list: Vec<(u32, Option<u32>, String)> = Vec::new();
    for line in text.lines() {
        match (timed_line(line), list.last_mut()) {
            (Some((t, rest)), _) => list.push((t, None, rest.trim_start_matches([' ', '\t', '-']).to_string())),
            (None, Some(last)) => {
                last.2.push('\n');
                last.2.push_str(line);
            }
            (None, None) => {
                intro.push_str(line);
                intro.push('\n');
            }
        }
    }
    push(&mut out, "Start", &intro);
    out.extend(join(list));
    out
}

/// Row groups, each with the header line so that a passage explains itself.
fn rows(text: &str) -> Vec<Piece> {
    // A quoted cell may contain line breaks, so rows end only outside quotes.
    let mut records: Vec<&str> = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => {
                records.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    records.push(&text[start..]);
    let numbered: Vec<(usize, &str)> = records.into_iter().enumerate().map(|(i, r)| (i + 1, r)).filter(|r| !r.1.trim().is_empty()).collect();
    let Some(((_, header), data)) = numbered.split_first() else { return Vec::new() };
    let mut out = Vec::new();
    if data.is_empty() {
        push(&mut out, "Header", header);
        return out;
    }
    // A header longer than half a passage is not repeated.
    let header = if header.len() > MAX / 2 { "" } else { header };
    let mut group: Option<(usize, usize, String)> = None;
    let name = |a: usize, b: usize| if a == b { format!("Row {a}") } else { format!("Rows {a} to {b}") };
    for (n, row) in data {
        if let Some((a, b, t)) = group.take_if(|g| g.2.len() + row.len() + 1 > MAX) {
            push(&mut out, &name(a, b), &t);
        }
        let g = group.get_or_insert_with(|| (*n, *n, header.to_string()));
        g.1 = *n;
        g.2.push('\n');
        g.2.push_str(row);
    }
    if let Some((a, b, t)) = group {
        push(&mut out, &name(a, b), &t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locators(p: &[Piece]) -> Vec<&str> {
        p.iter().map(|x| x.0.as_str()).collect()
    }

    #[test]
    fn markdown_uses_the_heading_path_and_skips_code() {
        let p = split("a.md", "intro\n# Levels\none\n## Retest\ntwo\n```\n# not a heading\n```\n# Levels\nthree");
        assert_eq!(locators(&p), ["Start", "Levels", "Levels > Retest", "Levels (2)"]);
        assert!(p[2].1.contains("# not a heading"));
    }

    #[test]
    fn plain_text_is_cut_by_paragraph_and_page() {
        assert_eq!(locators(&split("a.txt", "one\nstill one\n\n\ntwo")), ["Paragraph 1", "Paragraph 2"]);
        assert_eq!(locators(&split("a.txt", "one\u{c}two")), ["Page 1, paragraph 1", "Page 2, paragraph 1"]);
        assert!(split("a.txt", " \n\n ").is_empty());
    }

    #[test]
    fn long_text_never_exceeds_the_limit_and_nothing_is_lost() {
        let long = "Price came back to the level. ".repeat(200);
        let p = split("a.txt", &long);
        assert!(p.len() > 4 && p.iter().all(|x| x.1.len() <= MAX));
        assert_eq!(p.iter().map(|x| x.1.split_whitespace().count()).sum::<usize>(), long.split_whitespace().count());
        assert_eq!(p[1].0, "Paragraph 1, part 2");
        let solid = "é".repeat(5_000);
        assert_eq!(split("a.txt", &solid).iter().map(|x| x.1.chars().count()).sum::<usize>(), 5_000);
    }

    #[test]
    fn subtitles_keep_their_times() {
        let srt = "1\n00:00:01,000 --> 00:00:04,000\nWait for the close.\n\n2\n00:00:04,000 --> 00:00:09,500\n<i>Then</i> the retest.\n";
        let p = split("lesson.srt", srt);
        assert_eq!(p, vec![("00:00:01 to 00:00:09".to_string(), "Wait for the close.\nThen the retest.".to_string())]);
        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.000\nHello";
        assert_eq!(split("x.txt", vtt), vec![("00:00:01 to 00:00:02".to_string(), "Hello".to_string())]);
        let far = format!("1\n00:00:01,000 --> 00:00:04,000\n{}\n\n2\n01:02:03,000 --> 01:02:04,000\nend", "word ".repeat(150));
        assert_eq!(split("a.srt", &far)[1].0, "01:02:03 to 01:02:04");
    }

    #[test]
    fn bracketed_transcripts_are_recognised() {
        let body = "word ".repeat(140);
        let t = format!("Lesson four\n[00:12:31] {body}\n[00:13:05] The body closes beyond.\nIt holds.");
        let p = split("lesson.txt", &t);
        assert_eq!(locators(&p), ["Start", "00:12:31", "00:13:05"]);
        assert_eq!(p[2].1, "The body closes beyond.\nIt holds.");
        // One clock time in prose is not a transcript.
        assert_eq!(locators(&split("a.txt", "[09:30] is the open.\n\nMore\n\ntext")), ["Paragraph 1", "Paragraph 2", "Paragraph 3"]);
        assert_eq!(stamp("99:99"), None);
    }

    #[test]
    fn tables_repeat_their_header_and_respect_quotes() {
        let mut csv = "event,note\n\"CPI\",\"two\nlines\"\n".to_string();
        for i in 0..200 {
            csv += &format!("row{i},value\n");
        }
        let p = split("a.csv", &csv);
        assert!(p.len() > 1 && p.iter().all(|x| x.1.starts_with("event,note") && x.1.len() <= MAX));
        assert!(p[0].0.starts_with("Rows 2 to") && p[0].1.contains("two\nlines"));
        assert_eq!(p.iter().map(|x| x.1.matches("row").count()).sum::<usize>(), 200);
        assert_eq!(locators(&split("a.csv", "a,b")), ["Header"]);
    }
}
