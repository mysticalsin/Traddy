//! Links between authors, sources, documents, rules, strategies, experiments, events, beliefs and memory. What is
//! referred to but not here is drawn as missing instead of being left out.
use crate::text::{shorten, squash};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use traddy_domain::*;

/// What the graph is drawn from.
pub struct GraphInput<'a> {
    pub sources: &'a [Source],
    pub documents: &'a [Document],
    pub cards: &'a [RuleCard],
    pub strategies: &'a [StrategySpec],
    pub experiments: &'a [ExperimentSummary],
    pub events: &'a [EventName],
    pub memory: &'a [MemoryItem],
    pub beliefs: &'a [NewsHypothesis],
}

/// Node ids are `kind:id`, because a rule and a strategy may share an id.
#[derive(Default)]
struct Builder {
    nodes: BTreeMap<String, GraphNode>,
    links: BTreeSet<(String, String, String)>,
}

impl Builder {
    fn node(&mut self, kind: NodeKind, id: &str, label: &str, detail: String, missing: bool) -> String {
        let key = key(kind, id);
        let fresh = GraphNode { id: key.clone(), kind, label: shorten(&squash(label), 80), detail: shorten(&squash(&detail), 240), missing };
        match self.nodes.get_mut(&key) {
            // The real thing replaces a placeholder that a reference created earlier.
            Some(old) if old.missing && !missing => *old = fresh,
            Some(_) => {}
            None => {
                self.nodes.insert(key.clone(), fresh);
            }
        }
        key
    }
    /// A reference. Creates a missing node when nothing by that id is here.
    fn refer(&mut self, kind: NodeKind, id: &str) -> String {
        self.node(kind, id, id, format!("This {} is referred to but is not here.", word(kind)), true)
    }
    fn place(&mut self, kind: NodeKind, id: &str) -> String {
        self.node(kind, id, id, String::new(), false)
    }
    fn link(&mut self, from: &str, to: &str, label: &str) {
        if from != to {
            self.links.insert((from.into(), to.into(), label.into()));
        }
    }
}

fn word(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Instructor => "author",
        NodeKind::Source => "source",
        NodeKind::Document => "document",
        NodeKind::Rule => "rule",
        NodeKind::Strategy => "strategy",
        NodeKind::Experiment => "experiment",
        NodeKind::Instrument => "instrument",
        NodeKind::Event => "event",
        NodeKind::Memory => "memory",
        NodeKind::Trade => "trade",
        NodeKind::Hypothesis => "hypothesis",
    }
}

fn key(kind: NodeKind, id: &str) -> String {
    format!("{}:{id}", word(kind))
}

/// `rule@version` without the version.
fn plain(rule: &str) -> &str {
    rule.split_once('@').map_or(rule, |x| x.0)
}

fn cites(rule: &Rule, out: &mut Vec<String>) {
    out.extend(rule.cite.iter().filter(|c| !c.trim().is_empty()).cloned());
    match &rule.when {
        Condition::All { rules } | Condition::Any { rules } => rules.iter().for_each(|r| cites(r, out)),
        Condition::Not { rule } => cites(rule, out),
        _ => {}
    }
}

fn build(input: &GraphInput) -> Builder {
    let mut b = Builder::default();
    for s in input.sources {
        let who = b.place(NodeKind::Instructor, &s.namespace);
        // The location is private and stays out of the picture.
        let detail = match s.status {
            SourceStatus::Imported => format!("{}. Imported.", s.kind),
            SourceStatus::Located => format!("{}. Its place is known, its contents are not here.", s.kind),
            SourceStatus::Missing => format!("{}. Missing.", s.kind),
        };
        let me = b.node(NodeKind::Source, &s.id, &s.title, detail, s.status != SourceStatus::Imported);
        b.link(&who, &me, "wrote");
        for d in &s.document_ids {
            let d = b.refer(NodeKind::Document, d);
            b.link(&me, &d, "contains");
        }
    }
    for d in input.documents {
        let me = b.node(NodeKind::Document, &d.id, &d.title, format!("{} passages.", d.passages.len()), false);
        let parent = match &d.source_id {
            Some(s) => b.refer(NodeKind::Source, s),
            None => b.place(NodeKind::Instructor, &d.namespace),
        };
        b.link(&parent, &me, "contains");
    }
    for c in input.cards {
        let who = b.place(NodeKind::Instructor, &c.namespace);
        let me = b.node(NodeKind::Rule, &c.id, &c.title, c.statement.clone(), false);
        b.link(&who, &me, "teaches");
        for d in c.evidence.iter().filter_map(|e| e.document_id.as_deref()) {
            let d = b.refer(NodeKind::Document, d);
            b.link(&d, &me, "supports");
        }
        for o in &c.contradicts {
            let o = b.refer(NodeKind::Rule, o);
            b.link(&me, &o, "contradicts");
            b.link(&o, &me, "contradicts");
        }
    }
    for s in input.strategies {
        let me = b.node(NodeKind::Strategy, &s.id, &s.name, format!("Version {}. {}", s.version, s.description), false);
        let mut used = Vec::new();
        cites(&s.entry_when, &mut used);
        for r in &used {
            let r = b.refer(NodeKind::Rule, plain(r));
            b.link(&r, &me, "used by");
        }
        if let Some(p) = &s.parent {
            let p = b.refer(NodeKind::Strategy, p);
            b.link(&p, &me, "became");
        }
    }
    for e in input.experiments {
        let result = e.expectancy_r.as_ref().map_or("No result yet.".into(), |x| format!("{:+.2} R per trade ({:+.2} to {:+.2}), {} trades.", x.value, x.low, x.high, e.n));
        let me = b.node(NodeKind::Experiment, &e.id, &e.name, format!("{:?} data. {result}", e.provenance), false);
        let market = b.place(NodeKind::Instrument, &e.instrument_id);
        b.link(&me, &market, "ran on");
        // The hash is exact; a name only helps when the strategy was edited since.
        let tested = input.strategies.iter().find(|s| s.hash == e.strategy_hash).or_else(|| input.strategies.iter().find(|s| s.name == e.strategy_name));
        let s = match tested {
            Some(s) => key(NodeKind::Strategy, &s.id),
            None => b.refer(NodeKind::Strategy, &e.strategy_name),
        };
        b.link(&s, &me, "tested in");
    }
    for e in input.events {
        b.node(NodeKind::Event, &format!("{} {}", e.currency, e.title), &e.title, format!("{}, {} releases.", e.currency, e.n), false);
    }
    for h in input.beliefs {
        let me = b.node(NodeKind::Hypothesis, &h.id, &h.event, h.original.clone(), false);
        let who = b.place(NodeKind::Instructor, &h.namespace);
        b.link(&who, &me, "believes");
        let market = b.place(NodeKind::Instrument, &h.instrument_id);
        b.link(&me, &market, "about");
        let wanted = h.event.trim().to_lowercase();
        for e in input.events.iter().filter(|e| !wanted.is_empty() && e.title.to_lowercase().contains(&wanted)) {
            b.link(&key(NodeKind::Event, &format!("{} {}", e.currency, e.title)), &me, "discussed by");
        }
    }
    let known: HashMap<String, String> = b.nodes.keys().filter_map(|k| k.split_once(':').map(|x| (x.1.to_string(), k.clone()))).collect();
    for m in input.memory {
        let kind = match m.bank {
            Bank::Hypotheses => NodeKind::Hypothesis,
            Bank::PaperTrades => NodeKind::Trade,
            _ => NodeKind::Memory,
        };
        let me = b.node(kind, &m.id, &m.text, m.text.clone(), false);
        if let Some(r) = &m.rule {
            let r = b.refer(NodeKind::Rule, plain(r));
            b.link(&r, &me, "applied in");
        }
        if let Some(i) = &m.instrument_id {
            let i = b.place(NodeKind::Instrument, i);
            b.link(&me, &i, "about");
        }
        // References to things the graph does not hold, such as single orders, are not gaps.
        if let Some(from) = m.source_ref.as_ref().and_then(|s| known.get(s)) {
            b.link(from, &me, "remembered as");
        }
    }
    b
}

/// Nodes around `focus` (or everything) up to `limit`, most connected first.
///
/// `focus` is a node id, or the plain id of the thing itself. An unknown one gives an empty graph.
pub fn graph(input: &GraphInput, focus: Option<&str>, limit: usize) -> Graph {
    let b = build(input);
    let mut near: HashMap<&str, Vec<&str>> = HashMap::new();
    for (from, to, _) in &b.links {
        near.entry(from).or_default().push(to);
        near.entry(to).or_default().push(from);
    }
    let mut distance: BTreeMap<&str, u32> = BTreeMap::new();
    match focus.map(str::trim).filter(|f| !f.is_empty()) {
        None => distance.extend(b.nodes.keys().map(|k| (k.as_str(), 0))),
        Some(f) => {
            let start = b.nodes.keys().find(|k| *k == f).or_else(|| b.nodes.keys().find(|k| k.split_once(':').is_some_and(|x| x.1 == f)));
            let mut edge: Vec<&str> = start.map(String::as_str).into_iter().collect();
            for step in 0..=2 {
                edge.retain(|k| !distance.contains_key(k));
                distance.extend(edge.iter().map(|k| (*k, step)));
                edge = edge.iter().flat_map(|k| near.get(k).into_iter().flatten().copied()).collect();
            }
        }
    }
    let degree = |k: &str| near.get(k).map_or(0, |v| v.iter().collect::<BTreeSet<_>>().len());
    let mut order: Vec<(u32, std::cmp::Reverse<usize>, &str)> = distance.iter().map(|(k, d)| (*d, std::cmp::Reverse(degree(k)), *k)).collect();
    order.sort();
    let truncated = order.len() > limit;
    order.truncate(limit);
    let kept: BTreeSet<&str> = order.iter().map(|o| o.2).collect();
    Graph {
        nodes: order.iter().map(|o| b.nodes[o.2].clone()).collect(),
        links: b
            .links
            .iter()
            .filter(|(f, t, _)| kept.contains(f.as_str()) && kept.contains(t.as_str()))
            .map(|(from, to, label)| GraphLink { from: from.clone(), to: to.clone(), label: label.clone() })
            .collect(),
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::tests::{card, cite};
    use crate::memory::tests::item;

    fn empty<'a>() -> GraphInput<'a> {
        GraphInput { sources: &[], documents: &[], cards: &[], strategies: &[], experiments: &[], events: &[], memory: &[], beliefs: &[] }
    }

    fn source(id: &str, status: SourceStatus) -> Source {
        Source { id: id.into(), namespace: "Harbour School".into(), title: id.into(), kind: "course".into(), status, location: Some("https://private.example/x".into()), document_ids: vec![], note: String::new(), updated_at: 0 }
    }

    #[test]
    fn gaps_are_drawn_and_private_places_are_not() {
        let sources = [source("s1", SourceStatus::Imported), source("s2", SourceStatus::Missing), source("s3", SourceStatus::Located)];
        let mut c = card("r1");
        c.evidence.push(cite("doc-gone", "x"));
        let cards = [c];
        let g = graph(&GraphInput { sources: &sources, cards: &cards, ..empty() }, None, 100);
        let missing: Vec<&str> = g.nodes.iter().filter(|n| n.missing).map(|n| n.id.as_str()).collect();
        assert_eq!(missing, ["document:doc-gone", "source:s2", "source:s3"]);
        assert!(!serde_json::to_string(&g).unwrap().contains("private.example"));
        assert_eq!(g.nodes[0].id, "author:Harbour School", "most connected first");
    }

    #[test]
    fn focus_walks_exactly_two_steps() {
        let sources = [source("s1", SourceStatus::Imported)];
        let (mut a, mut b, mut c) = (card("a"), card("b"), card("c"));
        for (i, x) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
            x.namespace = format!("author {i}");
        }
        a.contradicts.push("b".into());
        b.contradicts.push("c".into());
        c.contradicts.push("d".into());
        let cards = [a, b, c];
        let input = GraphInput { sources: &sources, cards: &cards, ..empty() };
        let g = graph(&input, Some("a"), 100);
        let ids: Vec<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids[0], "rule:a");
        assert!(ids.contains(&"rule:c") && !ids.contains(&"rule:d") && !ids.contains(&"source:s1"), "{ids:?}");
        assert!(graph(&input, Some("nobody"), 100).nodes.is_empty());
        let cut = graph(&input, Some("rule:a"), 2);
        assert!(cut.truncated && cut.nodes.len() == 2 && cut.links.iter().all(|l| cut.nodes.iter().any(|n| n.id == l.from) && cut.nodes.iter().any(|n| n.id == l.to)));
        assert!(graph(&input, None, 0).nodes.is_empty());
    }

    #[test]
    fn input_order_does_not_matter_and_memory_links_up() {
        let mut m = [item("m1", "held", 1), item("m2", "failed", 1)];
        m[0].rule = Some("a@3".into());
        m[1].source_ref = Some("a".into());
        let cards = [card("a")];
        let one = graph(&GraphInput { cards: &cards, memory: &m, ..empty() }, None, 50);
        m.reverse();
        let two = graph(&GraphInput { cards: &cards, memory: &m, ..empty() }, None, 50);
        assert_eq!(one, two);
        assert!(one.links.iter().any(|l| l.from == "rule:a" && l.to == "memory:m1"));
        assert!(one.links.iter().any(|l| l.from == "rule:a" && l.to == "memory:m2" && l.label == "remembered as"));
    }
}
