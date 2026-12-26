//! What the library holds per author and, more usefully, what it does not.
use crate::cards::is_exact;
use crate::text::{folded, squash};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use traddy_domain::*;

/// The quoted words really stand in the document the citation names.
fn verified(c: &Citation, documents: &HashMap<&str, &Document>) -> bool {
    let Some(d) = c.document_id.as_deref().and_then(|id| documents.get(id)).filter(|_| is_exact(c)) else { return false };
    let quote = folded(&squash(&c.quote));
    d.passages.iter().filter(|p| c.passage_id.as_ref().is_none_or(|id| *id == p.id)).any(|p| folded(&squash(&p.text)).contains(&quote))
}

pub fn coverage(sources: &[Source], documents: &[Document], cards: &[RuleCard]) -> Coverage {
    let by_id: HashMap<&str, &Document> = documents.iter().map(|d| (d.id.as_str(), d)).collect();
    let names: BTreeSet<&str> = sources
        .iter()
        .map(|s| s.namespace.as_str())
        .chain(documents.iter().map(|d| d.namespace.as_str()))
        .chain(cards.iter().map(|c| c.namespace.as_str()))
        .collect();
    let title: BTreeMap<&str, &RuleCard> = cards.iter().map(|c| (c.id.as_str(), c)).collect();
    // Unordered pairs, whichever card names the other.
    let pairs: BTreeSet<(&str, &str)> = cards
        .iter()
        .flat_map(|c| c.contradicts.iter().map(move |o| (c.id.as_str(), o.as_str())))
        .filter(|(a, b)| a != b && title.contains_key(b))
        .map(|(a, b)| if a < b { (a, b) } else { (b, a) })
        .collect();
    let quoted: HashSet<&str> = cards.iter().filter(|c| c.status != CardStatus::Superseded).flat_map(|c| &c.evidence).filter_map(|e| e.document_id.as_deref()).collect();
    let mut rows = Vec::new();
    let mut gaps = Vec::new();
    for ns in names {
        let mine: Vec<&Source> = sources.iter().filter(|s| s.namespace == ns).collect();
        let mut imported = 0;
        for s in &mine {
            let has = documents.iter().any(|d| d.source_id.as_deref() == Some(&s.id)) || s.document_ids.iter().any(|d| by_id.contains_key(d.as_str()));
            imported += u32::from(has);
            if !has {
                gaps.push(match s.status {
                    SourceStatus::Missing => format!("{ns}: \"{}\" is missing.", s.title),
                    SourceStatus::Located => format!("{ns}: \"{}\" has a known place but has not been imported.", s.title),
                    SourceStatus::Imported => format!("{ns}: \"{}\" is marked as imported but no document is here.", s.title),
                });
            }
        }
        let docs = documents.iter().filter(|d| d.namespace == ns).count() as u32;
        let own: Vec<&RuleCard> = cards.iter().filter(|c| c.namespace == ns && c.status != CardStatus::Superseded).collect();
        let approved: Vec<&&RuleCard> = own.iter().filter(|c| c.status == CardStatus::Approved).collect();
        let mut cited = 0;
        for c in &approved {
            if c.evidence.iter().any(|e| verified(e, &by_id)) {
                cited += 1;
            } else {
                gaps.push(format!("{ns}: the approved rule \"{}\" has no quote that can be found in an imported document.", c.title));
            }
        }
        for c in own.iter().filter(|c| c.gates_proposals && c.status != CardStatus::Approved) {
            gaps.push(format!("{ns}: \"{}\" is needed before paper proposals and is not approved.", c.title));
        }
        if docs > 0 && own.is_empty() && !documents.iter().any(|d| d.namespace == ns && quoted.contains(d.id.as_str())) {
            gaps.push(format!("{ns}: documents are here but no rule card has been written from them."));
        }
        rows.push(CoverageRow {
            namespace: ns.into(),
            sources: mine.len() as u32,
            imported,
            missing: mine.len() as u32 - imported,
            documents: docs,
            cards: own.len() as u32,
            approved: approved.len() as u32,
            cited_pct: (!approved.is_empty()).then_some(cited as f64 * 100.0 / approved.len() as f64),
            contradictions: pairs.iter().filter(|(a, b)| [a, b].iter().any(|x| title[**x].namespace == ns)).count() as u32,
        });
    }
    for (a, b) in &pairs {
        gaps.push(format!("\"{}\" ({}) and \"{}\" ({}) contradict each other.", title[a].title, title[a].namespace, title[b].title, title[b].namespace));
    }
    if sources.is_empty() {
        gaps.push("No sources are listed, so nothing can be called complete.".into());
    }
    Coverage { rows, complete: gaps.is_empty(), gaps }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::tests::{card, cite};

    pub fn source(id: &str, status: SourceStatus) -> Source {
        Source { id: id.into(), namespace: "Harbour School".into(), title: format!("Course {id}"), kind: "course".into(), status, location: None, document_ids: vec![], note: String::new(), updated_at: 0 }
    }

    fn document(id: &str, source: &str, text: &str) -> Document {
        Document { id: id.into(), source_id: Some(source.into()), namespace: "Harbour School".into(), title: id.into(), file_name: id.into(), sha256: String::new(), bytes: 0, imported_at: 0, passages: vec![Passage { id: "p".into(), locator: "Entry".into(), text: text.into() }], redactions: 0, warnings: vec![] }
    }

    #[test]
    fn empty_library_is_never_complete() {
        let c = coverage(&[], &[], &[]);
        assert!(!c.complete && c.rows.is_empty() && c.gaps.len() == 1);
    }

    #[test]
    fn gaps_name_the_missing_source_the_false_quote_and_the_contradiction() {
        let sources = [source("a", SourceStatus::Imported), source("b", SourceStatus::Missing), source("c", SourceStatus::Imported)];
        let docs = [document("d1", "a", "The body\ncloses beyond the shelf.")];
        let (mut good, mut bad) = (card("good"), card("bad"));
        for (c, quote) in [(&mut good, "body closes beyond"), (&mut bad, "words nobody wrote")] {
            c.status = CardStatus::Approved;
            c.evidence.push(cite("d1", quote));
        }
        bad.contradicts.push("good".into());
        let c = coverage(&sources, &docs, &[good.clone(), bad]);
        let r = &c.rows[0];
        assert_eq!((r.sources, r.imported, r.missing, r.cited_pct, r.contradictions), (3, 1, 2, Some(50.0), 1));
        assert!(!c.complete);
        for part in ["\"Course b\" is missing", "\"Course c\" is marked", "\"Rule bad\" has no quote", "contradict each other"] {
            assert!(c.gaps.iter().any(|g| g.contains(part)), "{part}: {:?}", c.gaps);
        }
        assert!(coverage(&sources[..1], &docs, &[good]).complete);
    }
}
