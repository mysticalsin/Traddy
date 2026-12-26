//! Blanks credentials before imported text is stored. It errs towards blanking too much: a lost word in a note is
//! cheap, a stored password is not.
use crate::text::floor_char;

const BLANK: &str = "[removed]";

/// Always a credential when a value follows.
const STRONG: [&str; 16] = [
    "password", "passwort", "passwd", "passphrase", "pwd", "apikey", "apisecret", "secretkey", "accesskey", "privatekey",
    "clientsecret", "accesstoken", "authtoken", "refreshtoken", "bearertoken", "apitoken",
];
/// Ordinary words too, so the value must also look like a credential.
const WEAK: [&str; 7] = ["token", "secret", "key", "auth", "credential", "sessionid", "cookie"];
/// Names of URL parameters that carry access.
const URL_PARAMS: [&str; 17] = [
    "token", "key", "apikey", "sig", "signature", "secret", "password", "pass", "pwd", "auth", "session", "sessionid",
    "sid", "jwt", "credential", "authkey", "ticket",
];
/// Beginnings that well-known services give their keys, with the shortest believable length.
const PREFIXES: [(&str, usize); 14] = [
    ("sk-", 20), ("sk_live_", 16), ("sk_test_", 16), ("rk_live_", 16), ("ghp_", 20), ("gho_", 20), ("ghs_", 20),
    ("github_pat_", 20), ("glpat-", 16), ("xoxb-", 16), ("xoxp-", 16), ("AKIA", 20), ("AIza", 30), ("ya29.", 20),
];

/// The text without credentials, and how many were removed.
pub fn redact(text: &str) -> (String, u32) {
    let (text, mut n) = key_blocks(text);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, end) = match line.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (line, ""),
        };
        let mut body = body.to_string();
        n += named_values(&mut body);
        n += tokens(&mut body);
        out.push_str(&body);
        out.push_str(end);
    }
    (out, n)
}

fn key_blocks(text: &str) -> (String, u32) {
    let mut out = String::with_capacity(text.len());
    let (mut n, mut inside) = (0, false);
    for line in text.split_inclusive('\n') {
        if inside {
            let l = line.trim();
            // A block without its end line stops at the first line that cannot be key material.
            let material = !l.contains(' ') || l.contains(": ");
            if l.starts_with("-----END") {
                inside = false;
                continue;
            }
            if material {
                continue;
            }
            inside = false;
        }
        match line.find("-----BEGIN ").filter(|i| line[*i..].contains("PRIVATE KEY")) {
            Some(i) => {
                n += 1;
                out.push_str(&line[..i]);
                out.push_str("[removed private key]");
                match line.find("-----END ").filter(|e| *e > i) {
                    // The whole block on one line, for example inside JSON.
                    Some(e) => {
                        let tail = &line[e + 9..];
                        out.push_str(tail.find("-----").map_or("", |x| &tail[x + 5..]));
                    }
                    None => {
                        out.push('\n');
                        inside = true;
                    }
                }
            }
            None => out.push_str(line),
        }
    }
    (out, n)
}

#[derive(PartialEq)]
enum Name {
    Strong,
    Weak,
    No,
}

/// Decides whether the words right before a `=` or `:` name a credential.
fn name_before(head: &str) -> Name {
    let head = head.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '*' | ']'));
    let from = floor_char(head, head.len().saturating_sub(32));
    let tail = &head[from..];
    // `api key`, `api_key`, `API-KEY` and `apiKey` are the same name.
    let whole: String = tail.chars().filter(|c| !matches!(c, ' ' | '_' | '-' | '.')).flat_map(char::to_lowercase).collect();
    let whole = whole.strip_suffix('s').filter(|w| !w.ends_with('s')).unwrap_or(&whole);
    if whole.ends_with("authorization") || STRONG.iter().any(|s| whole.ends_with(s)) {
        return Name::Strong;
    }
    let word: String = tail.chars().rev().take_while(|c| c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect::<String>().to_lowercase();
    if WEAK.contains(&word.trim_end_matches('s')) || whole.ends_with("sessionid") { Name::Weak } else { Name::No }
}

fn looks_secret(v: &str, min: usize) -> bool {
    v.len() >= min && !v.contains(' ') && (v.len() >= 24 || (v.bytes().any(|b| b.is_ascii_digit()) && v.bytes().any(|b| b.is_ascii_alphabetic())))
}

fn named_values(line: &mut String) -> u32 {
    let (mut n, mut at) = (0, 0);
    while let Some(i) = line[at..].find([':', '=']).map(|i| i + at) {
        at = i + 1;
        let name = name_before(&line[..i]);
        if name == Name::No || line[i..].starts_with("://") {
            continue;
        }
        let rest = &line[i + 1..];
        let skip = rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '`' | '=' | '>' | ':')).len();
        let from = i + 1 + skip;
        let value = &line[from..];
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (from, to) = match quote {
            Some(q) => (from + 1, value[1..].find(q).map_or(line.len(), |e| from + 1 + e)),
            None => {
                let key_starts_line = !line[..i].trim_start_matches(['-', '*', '>', '"', '`', ' ', '\t']).contains([',', ';', '&', '?', '{', '(']) && words(&line[..i]) <= 4;
                let word_end = value.find(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '&' | '"' | '\'' | ')' | '}' | '`')).map_or(line.len(), |e| from + e);
                // "password: two words" on its own line is one value.
                (from, if name == Name::Strong && key_starts_line { line.trim_end().len().max(word_end) } else { word_end })
            }
        };
        let found = &line[from..to];
        let secret = match name {
            Name::Strong => !found.trim().is_empty(),
            _ => looks_secret(found, if line.as_bytes()[i] == b'=' { 6 } else { 8 }),
        };
        if secret && !found.contains(BLANK) && !found.starts_with("http") {
            line.replace_range(from..to, BLANK);
            n += 1;
            at = from + BLANK.len();
        }
    }
    n
}

fn words(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Credentials recognisable without a name in front: URLs with access in them, known key formats, bearer tokens.
fn tokens(line: &mut String) -> u32 {
    let mut n = 0;
    let mut out = String::with_capacity(line.len());
    let mut after_bearer = false;
    for piece in line.split_inclusive(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '(' | ')' | ',' | '|')) {
        let word = piece.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '(' | ')' | ',' | '|'));
        let end = &piece[word.len()..];
        if word.contains("://") {
            let (w, k) = url(word);
            out.push_str(&w);
            n += k;
        } else if !word.contains(BLANK) && ((after_bearer && looks_secret(word, 12)) || known_format(word)) {
            out.push_str(BLANK);
            n += 1;
        } else {
            out.push_str(word);
        }
        out.push_str(end);
        after_bearer = word.eq_ignore_ascii_case("bearer") || word.to_ascii_lowercase().ends_with(":bearer");
    }
    if n > 0 {
        *line = out;
    }
    n
}

fn known_format(word: &str) -> bool {
    let w = word.trim_start_matches(['=', ':', '[', '{']);
    PREFIXES.iter().any(|(p, min)| {
        // The key may follow a name, as in `value=PREFIX...`.
        w.match_indices(p).any(|(i, _)| {
            let own = i == 0 || !w.as_bytes()[i - 1].is_ascii_alphanumeric();
            let len = w[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).count();
            own && len >= *min && w[i + p.len()..].bytes().any(|b| b.is_ascii_digit())
        })
    }) || (w.starts_with("eyJ") && w.len() > 40 && w.matches('.').count() == 2)
}

/// Blanks the password in `user:password@host`, sensitive parameters, and the secret part of webhook addresses.
fn url(word: &str) -> (String, u32) {
    let Some(start) = word.find("://").map(|i| i + 3) else { return (word.into(), 0) };
    let mut n = 0;
    let mut out = word[..start].to_string();
    let mut rest = &word[start..];
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if let Some(at) = rest[..host_end].rfind('@') {
        out.push_str(BLANK);
        rest = &rest[at..];
        n += 1;
    }
    let q = rest.find(['?', '#']).unwrap_or(rest.len());
    let (path, query) = rest.split_at(q);
    let mut hook = false;
    for (i, seg) in path.split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        let bot = seg.strip_prefix("bot").is_some_and(|t| t.contains(':') && t.len() > 20);
        if (hook && looks_secret(seg, 16)) || bot {
            out.push_str(BLANK);
            n += 1;
        } else {
            out.push_str(seg);
        }
        hook |= matches!(seg, "webhooks" | "webhook" | "services" | "hooks") || (i == 0 && seg.starts_with("hooks."));
    }
    let mut start = 0;
    let marks: Vec<usize> = query.match_indices(['?', '#', '&', ';']).map(|m| m.0).chain([query.len()]).collect();
    for m in marks {
        let part = &query[start..m];
        let (sep, pair) = part.split_at(part.len().min(usize::from(start < m && !part.is_empty() && part.starts_with(['?', '#', '&', ';']))));
        out.push_str(sep);
        match pair.split_once('=') {
            Some((k, v)) if !v.is_empty() && v != BLANK && url_param(k) => {
                out.push_str(k);
                out.push('=');
                out.push_str(BLANK);
                n += 1;
            }
            _ => out.push_str(pair),
        }
        start = m;
    }
    (out, n)
}

fn url_param(name: &str) -> bool {
    let k: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    URL_PARAMS.contains(&k.as_str()) || ["token", "signature", "credential", "secret", "apikey", "password"].iter().any(|s| k.ends_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Built at run time so that scanners do not mistake the tests for leaked keys.
    fn fake(prefix: &str) -> String {
        format!("{prefix}{}", "a1B2".repeat(9))
    }

    #[test]
    fn named_credentials_are_blanked_in_every_common_form() {
        for (text, gone) in [
            ("password=hunter2", "hunter2"),
            ("Password: correct horse battery", "horse"),
            ("- **Password:** hunter2", "hunter2"),
            ("{\"api_key\": \"abc\", \"n\": 1}", "abc\""),
            ("export API_KEY='x y z'", "x y z"),
            ("My API key: zz9", "zz9"),
            ("apiKey => qqq", "qqq"),
            ("token=abc123", "abc123"),
            ("secret: a9b8c7d6", "a9b8c7d6"),
            ("Authorization: Bearer abc.def", "abc.def"),
            ("login with user=me password=hunter2 then wait", "hunter2"),
        ] {
            let (out, n) = redact(text);
            assert!(n >= 1 && !out.contains(gone), "{text} -> {out}");
        }
        let (out, _) = redact("{\"api_key\": \"abc\", \"n\": 1}");
        assert_eq!(out, "{\"api_key\": \"[removed]\", \"n\": 1}");
    }

    #[test]
    fn teaching_text_is_left_alone() {
        for t in [
            "The secret: patience and a plan.",
            "Key: wait for the close",
            "Key level: 2412.50 was tested",
            "max_tokens: 4096",
            "https://docs.example.com/document/d/1aB2cD3eF4gH5iJ6kL7mN8oP9qR/edit?usp=sharing",
            "risk-reward: 1.5, entry=2410",
            "",
        ] {
            assert_eq!(redact(t), (t.to_string(), 0));
        }
    }

    #[test]
    fn urls_lose_their_access_and_keep_the_rest() {
        let (out, n) = redact("see https://x.example/a?id=7&access_token=abc&z=1#sig=9 now");
        assert_eq!((out.as_str(), n), ("see https://x.example/a?id=7&access_token=[removed]&z=1#sig=[removed] now", 2));
        assert_eq!(redact("https://me:pw@host.example/x").0, "https://[removed]@host.example/x");
        let hook = format!("https://hooks.example.com/services/{}", fake("T"));
        assert_eq!(redact(&hook), ("https://hooks.example.com/services/[removed]".into(), 1));
    }

    #[test]
    fn key_blocks_and_known_formats_go() {
        let block = format!("before\n-----BEGIN RSA {} KEY-----\nMIIabc\ndef=\n-----END RSA {} KEY-----\nafter", "PRIVATE", "PRIVATE");
        assert_eq!(redact(&block), ("before\n[removed private key]\nafter".into(), 1));
        let open = format!("-----BEGIN {} KEY-----\nMIIabc\nNow the lesson goes on.", "PRIVATE");
        assert_eq!(redact(&open), ("[removed private key]\nNow the lesson goes on.".into(), 1));
        for p in ["ghp_", "sk-", "AKIA", "xoxb-"] {
            let (out, n) = redact(&format!("use {} here", fake(p)));
            assert_eq!((out.as_str(), n), ("use [removed] here", 1));
        }
    }

    #[test]
    fn odd_input_never_panics() {
        for t in ["=", ":::", "password=", "password:\"", "é=é", "://", "https://", "https://?&=&#", "password='é", "\u{0}token=\u{0}"] {
            let _ = redact(t);
        }
    }
}
