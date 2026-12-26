//! Words, their ranking and safe cutting. Shared by the library search and by memory.

pub const K1: f64 = 1.2;
pub const B: f64 = 0.75;

/// Latin letters without their accents, so "Résumé" and "resume" find each other.
fn fold(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        _ => c,
    }
}

pub fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(fold).collect()
}

fn stem(mut w: String) -> String {
    // Plurals only. Anything cleverer merges words that mean different things.
    if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
        w.pop();
    }
    w
}

/// Lower-case words with their byte range in the original text.
pub fn words(text: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((stem(folded(&text[s..i])), s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((stem(folded(&text[s..])), s, text.len()));
    }
    out
}

pub fn terms(text: &str) -> Vec<String> {
    words(text).into_iter().map(|w| w.0).collect()
}

/// Query words, each once, in order. Very common words are dropped unless nothing else is left.
pub fn query_terms(query: &str) -> Vec<String> {
    const COMMON: [&str; 26] = [
        "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "i", "in", "is", "it", "of", "on", "or", "that",
        "the", "this", "to", "was", "what", "when", "with", "how",
    ];
    let mut all: Vec<String> = Vec::new();
    for t in terms(query) {
        if !all.contains(&t) && all.len() < 32 {
            all.push(t);
        }
    }
    let kept: Vec<String> = all.iter().filter(|t| !COMMON.contains(&t.as_str())).cloned().collect();
    if kept.is_empty() { all } else { kept }
}

pub fn idf(docs: usize, containing: usize) -> f64 {
    traddy_domain::math::ln(1.0 + (docs as f64 - containing as f64 + 0.5) / (containing as f64 + 0.5))
}

pub fn bm25(tf: f64, idf: f64, len: f64, avg_len: f64) -> f64 {
    if tf <= 0.0 {
        return 0.0;
    }
    let ratio = if avg_len > 0.0 { len / avg_len } else { 1.0 };
    idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * ratio))
}

/// The largest char boundary at or below `i`.
pub fn floor_char(text: &str, i: usize) -> usize {
    let mut i = i.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// At most `max` characters, with an ellipsis when something was cut.
pub fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        None => text.to_string(),
        Some((i, _)) => format!("{}...", text[..i].trim_end()),
    }
}

/// One line with single spaces, so quotes match across line breaks.
pub fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sentences, roughly: cut at line ends and after . ! ? followed by a space.
pub fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        let end = bytes[i] == b'\n'
            || (matches!(bytes[i], b'.' | b'!' | b'?') && bytes.get(i + 1).is_none_or(|c| c.is_ascii_whitespace()));
        if end {
            out.push(text[start..=i].trim());
            start = i + 1;
        }
    }
    out.push(text[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_fold_case_accents_and_plurals_and_keep_ranges() {
        let t = "Les Niveaux déjà testés: Retests";
        let w = words(t);
        assert_eq!(w.last().map(|x| x.0.as_str()), Some("retest"));
        assert_eq!(w[2].0, "deja");
        assert_eq!(&t[w[2].1..w[2].2], "déjà");
        assert!(terms("").is_empty() && terms("--- !!").is_empty());
    }

    #[test]
    fn common_words_are_dropped_only_when_others_remain() {
        assert_eq!(query_terms("what is the retest"), vec!["retest"]);
        assert_eq!(query_terms("the"), vec!["the"]);
    }

    #[test]
    fn shorten_is_safe_on_multibyte_text() {
        assert_eq!(shorten("éééé", 2), "éé...");
        assert_eq!(floor_char("é", 1), 0);
    }
}
