//! Reads a specification pack from the trader's own disk. Names, links and notes found here stay in local storage.
use crate::redact::redact;
use crate::text::{sentences, shorten};
use traddy_domain::*;

/// What a specification pack contained. Nothing in it is executed or treated as an instruction.
#[derive(Debug, Default)]
pub struct Pack {
    pub sources: Vec<Source>,
    pub documents: Vec<DocumentImportParams>,
    /// Text of the news notes, for the news crate to parse.
    pub news_notes: Option<String>,
    pub policy_notes: Vec<String>,
    /// Items of a source list that name neither a link nor a missing original.
    pub unread: Vec<String>,
    pub ignored: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Sources,
    News,
    Policy,
    Other,
}

const NOT_FOUND: [&str; 5] = ["not located", "not found", "missing", "not available", "could not be found"];

pub fn read_pack(files: &[PackFile], now: Ms) -> Pack {
    let mut pack = Pack::default();
    let mut texts: Vec<(Role, &PackFile)> = Vec::new();
    for f in files {
        match refusal(f) {
            Some(why) => pack.ignored.push(format!("{} ({why})", f.name)),
            None => texts.push((role(f), f)),
        }
    }
    let authors = authors(&texts);
    for (role, f) in &texts {
        let content = f.content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        for line in content.lines() {
            if !read_line(line, *role == Role::Sources, &authors, now, &mut pack.sources) {
                pack.unread.push(redact(line.trim().trim_start_matches(['-', '*', ' '])).0);
            }
        }
        match role {
            Role::Sources => {}
            Role::News => {
                let all = pack.news_notes.get_or_insert_default();
                if !all.is_empty() {
                    all.push_str("\n\n");
                }
                all.push_str(&redact(&content).0);
            }
            Role::Policy => pack.policy_notes.push(redact(&content).0),
            Role::Other => pack.documents.push(DocumentImportParams {
                file_name: base(&f.name).into(),
                title: title(&content),
                content,
                namespace: "Specification".into(),
                source_id: None,
            }),
        }
    }
    pack
}

fn base(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn title(content: &str) -> Option<String> {
    content.lines().find_map(|l| l.strip_prefix("# ")).map(|t| shorten(t.trim(), 200)).filter(|t| !t.is_empty())
}

/// Why a file is not read, or nothing when it is text to read.
fn refusal(f: &PackFile) -> Option<&'static str> {
    let name = base(&f.name).to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |x| x.1);
    if name.starts_with('.') {
        return Some("hidden file");
    }
    match ext {
        "md" | "markdown" => {}
        "toml" | "json" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "env" | "lock" | "plist" => return Some("configuration, not read"),
        "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" | "py" | "js" | "ts" | "rb" | "rs" | "pl" | "pine" | "mq4" | "mq5" => return Some("script, never run"),
        _ => return Some("not a Markdown file"),
    }
    if f.content.contains('\0') {
        return Some("not text");
    }
    f.content.trim().is_empty().then_some("empty")
}

fn role(f: &PackFile) -> Role {
    let name = base(&f.name).to_ascii_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let has = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if has(&["manifest", "recovery", "sources"]) {
        return Role::Sources;
    }
    if has(&["news", "fundamentals"]) {
        return Role::News;
    }
    if has(&["broker", "funded", "firm", "firms", "policy", "policies"]) {
        return Role::Policy;
    }
    // A renamed file is still recognised by its first heading.
    let heading = title(&f.content).unwrap_or_default().to_lowercase();
    let says = |list: &[&str]| list.iter().any(|w| heading.contains(w));
    if says(&["source manifest", "source recovery", "source ledger", "source list"]) {
        Role::Sources
    } else if says(&["fundamental intelligence", "news intelligence", "news notes"]) {
        Role::News
    } else if says(&["funded account", "firm rules", "account policy"]) {
        Role::Policy
    } else {
        Role::Other
    }
}

/// Author names as the pack itself lists them, in sentences like "Keep A, B and C namespaces separate" or, in a
/// source list, "Compare A, B and C". Longest first, so a full name wins over a part of it.
fn authors(texts: &[(Role, &PackFile)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (role, f) in texts {
        for s in sentences(&f.content) {
            let low = s.to_lowercase();
            if !(low.contains("namespace") || (*role == Role::Sources && low.starts_with("compare "))) {
                continue;
            }
            // The list runs from the first word after the verb until ordinary lower-case text begins.
            let mut names: Vec<String> = vec![String::new()];
            for w in s.split_whitespace().skip(1) {
                let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
                if w == "and" || w == "&" {
                    names.push(String::new());
                    continue;
                }
                if !bare.starts_with(char::is_uppercase) {
                    break;
                }
                if let Some(last) = names.last_mut() {
                    if !last.is_empty() {
                        last.push(' ');
                    }
                    last.push_str(bare);
                }
                if w.ends_with([',', ';']) {
                    names.push(String::new());
                }
            }
            names.retain(|n| !n.is_empty());
            if names.len() >= 2 {
                for n in names {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    out
}

fn author_of(text: &str, authors: &[String]) -> String {
    let words = crate::text::terms(text);
    authors
        .iter()
        .find(|a| {
            let name = crate::text::terms(a);
            !name.is_empty() && words.windows(name.len()).any(|w| w == name)
        })
        .cloned()
        .unwrap_or_else(|| "Author not stated".into())
}

fn is_google(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or_default().split(['/', '?', '#']).next().unwrap_or_default();
    host == "drive.google.com" || host == "docs.google.com"
}

/// A line of a source list becomes one source per link, or a missing source when it says the original was not
/// found. Elsewhere only document-store links count, because other links there are references, not lessons.
/// False for an item of a source list that says neither.
fn read_line(line: &str, is_list: bool, authors: &[String], now: Ms, out: &mut Vec<Source>) -> bool {
    let text = line.trim();
    let bullet = text.starts_with(['-', '*']);
    let body = text.trim_start_matches(['-', '*', ' ', '\t']);
    let mut links = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("https://").or_else(|| rest.find("http://")) {
        let end = rest[i..].find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '|')).map_or(rest.len(), |e| i + e);
        links.push(rest[i..end].trim_end_matches(['.', ',', ';']));
        rest = &rest[end..];
    }
    let before = links.first().and_then(|l| body.find(l)).map_or("", |i| &body[..i]);
    let tail = links.last().and_then(|l| body.rfind(l).map(|i| &body[i + l.len()..])).unwrap_or_default();
    let label = before.trim_matches(|c: char| matches!(c, ':' | '[' | ']' | '(' | '*' | '-') || c.is_whitespace());
    let label = if label.is_empty() { "Untitled source" } else { label };
    for (i, link) in links.iter().filter(|l| is_list || is_google(l)).enumerate() {
        let name = if i == 0 { shorten(label, 120) } else { format!("{} ({})", shorten(label, 110), i + 1) };
        let note = tail.trim_matches(|c: char| matches!(c, '(' | ')' | '.' | ']') || c.is_whitespace());
        add(out, authors, now, &name, Some(redact(link).0), note);
    }
    if !(links.is_empty() && is_list && bullet) {
        return true;
    }
    let mut read = false;
    let absent = |s: &str| NOT_FOUND.iter().find_map(|w| s.to_lowercase().find(w));
    match body.split_once(':') {
        Some((name, about)) if name.len() <= 80 => {
            if absent(about).is_some() {
                read = true;
                add(out, authors, now, name.trim(), None, about.trim());
            }
        }
        _ => {
            for clause in sentences(body).into_iter().flat_map(|s| s.split(';')) {
                // Lower-casing can shift byte positions in rare alphabets, hence the checked slice.
                if let Some(name) = absent(clause).and_then(|i| clause.get(..i)).map(str::trim).filter(|n| (3..=80).contains(&n.len())) {
                    read = true;
                    add(out, authors, now, name, None, clause.trim());
                }
            }
        }
    }
    read
}

fn add(out: &mut Vec<Source>, authors: &[String], now: Ms, title: &str, location: Option<String>, note: &str) {
    // The same file linked as "edit" and "view" is one source.
    let key = match &location {
        Some(l) => l.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').trim_end_matches("/edit").trim_end_matches("/view").to_string(),
        None => title.to_lowercase(),
    };
    let id = format!("src-{}", &sha256(key.as_bytes())[..12]);
    if out.iter().any(|s| s.id == id) {
        return;
    }
    let (t, l) = (title.to_lowercase(), location.as_deref().unwrap_or_default());
    let kind = if t.contains("workbook") || t.contains("calendar") || l.contains("/spreadsheets/") {
        "workbook"
    } else if t.contains("manual") || t.contains("guide") {
        "manual"
    } else if t.contains("recording") || t.contains("video") {
        "recording"
    } else if t.contains("notes") {
        "notes"
    } else if t.contains("course") || note.to_lowercase().contains("course") {
        "course"
    } else {
        "other"
    };
    out.push(Source {
        id,
        namespace: author_of(title, authors),
        title: title.into(),
        kind: kind.into(),
        status: if location.is_some() { SourceStatus::Located } else { SourceStatus::Missing },
        location,
        document_ids: vec![],
        note: shorten(note, 400),
        updated_at: now,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, content: &str) -> PackFile {
        PackFile { name: name.into(), content: content.into() }
    }

    fn invented() -> Vec<PackFile> {
        vec![
            file("pack/LESSON_MANIFEST.md", "# Source list\n- Harbour folder: https://drive.google.com/drive/folders/abc?key=xyz (two files, not downloaded)\n- Harbour folder again: https://drive.google.com/drive/folders/abc/\n- Tide: original course not located.\n- Old Pier / members: https://members.example.com/login (needs a sign-in)\n- See the list above. Harbour recordings not located; ask the owner.\n- Tide workbook, on the old laptop\n\nCompare Harbour, Tide and Old Pier without mixing them."),
            file("pack/NEWS_NOTES.md", "# Notes\n## US30\nJobs: good is up"),
            file("pack/FUNDED_RULES.md", "# Rules\nAsk the firm. password: hunter2"),
            file("pack/README.md", "# Read me\nSee https://docs.google.com/document/d/zzz/edit and https://example.com/other"),
            file("pack/setup.sh", "rm -rf /"),
            file("pack/config.toml", "a = 1"),
            file("pack/logo.png", "\u{0}\u{1}"),
            file("pack/EMPTY.md", " "),
        ]
    }

    #[test]
    fn a_pack_is_sorted_into_its_parts() {
        let p = read_pack(&invented(), 7);
        let find = |t: &str| p.sources.iter().find(|s| s.title == t).unwrap_or_else(|| panic!("{t}: {:?}", p.sources));
        let folder = find("Harbour folder");
        assert_eq!((folder.namespace.as_str(), folder.status), ("Harbour", SourceStatus::Located));
        assert_eq!(folder.location.as_deref(), Some("https://drive.google.com/drive/folders/abc?key=[removed]"));
        assert_eq!((find("Tide").status, find("Tide").location.clone()), (SourceStatus::Missing, None));
        assert_eq!(find("Old Pier / members").namespace, "Old Pier");
        assert_eq!(find("Harbour recordings").status, SourceStatus::Missing);
        // One from the read-me; the duplicate folder and the ordinary link are not sources.
        assert_eq!(p.sources.len(), 5, "{:?}", p.sources);
        assert_eq!(p.unread, ["Tide workbook, on the old laptop"], "told, never dropped");
        assert!(p.news_notes.as_deref().unwrap().contains("US30"));
        assert_eq!(p.policy_notes.len(), 1);
        assert!(!p.policy_notes[0].contains("hunter2"));
        assert_eq!(p.documents.iter().map(|d| (d.file_name.as_str(), d.namespace.as_str(), d.title.as_deref())).collect::<Vec<_>>(), [("README.md", "Specification", Some("Read me"))]);
        assert_eq!(p.ignored.len(), 4);
        assert!(p.ignored.iter().any(|i| i.contains("setup.sh (script, never run)")));
    }

    #[test]
    fn a_renamed_file_is_known_by_its_heading_and_ids_are_stable() {
        let mut f = invented();
        f[0].name = "x.md".into();
        let (a, b) = (read_pack(&f, 7), read_pack(&invented(), 9));
        assert_eq!(a.sources.iter().map(|s| &s.id).collect::<Vec<_>>(), b.sources.iter().map(|s| &s.id).collect::<Vec<_>>());
        assert!(read_pack(&[], 0).sources.is_empty());
    }

    /// Counts only, against a real pack: `TRADDY_PACK=/path cargo test -p traddy-knowledge real_pack -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a pack on this computer"]
    fn real_pack() {
        let Ok(dir) = std::env::var("TRADDY_PACK") else { return };
        let mut files: Vec<PackFile> = std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().is_file()).map(|e| file(&e.file_name().to_string_lossy(), &String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()))).collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let p = read_pack(&files, 0);
        let missing = p.sources.iter().filter(|s| s.status == SourceStatus::Missing).count();
        let unnamed = p.sources.iter().filter(|s| s.namespace == "Author not stated").count();
        println!("items of source lists that say neither: {}", p.unread.len());
        println!("files {} sources {} missing {missing} without author {unnamed} documents {} news {} policies {} ignored {}", files.len(), p.sources.len(), p.documents.len(), p.news_notes.is_some(), p.policy_notes.len(), p.ignored.len());
        let docs: Vec<Document> = p.documents.iter().map(|d| crate::library::read_document(d, &d.file_name, 0).unwrap()).collect();
        println!("passages {} redactions {} warnings {}", docs.iter().map(|d| d.passages.len()).sum::<usize>(), docs.iter().map(|d| d.redactions).sum::<u32>(), docs.iter().map(|d| d.warnings.len()).sum::<usize>());
    }
}
