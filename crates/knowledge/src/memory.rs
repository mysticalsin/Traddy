//! Memory in separate banks. Recall never returns anything that was not yet knowable at the asked instant.
//!
//! The caller owes one thing: a result belongs in `outcome_r` with its `outcome_known_at`, not in `text`. Words
//! cannot be hidden selectively.
use crate::text::{K1, bm25, idf, query_terms, terms};
use crate::vector::{DIMS, Vector, cosine, embed};
use std::collections::HashMap;
use traddy_domain::*;

pub use crate::graph::{GraphInput, graph};

const INDEX_VERSION: &str = "bm25+char3-5hash256-v1";
/// Below this, similarity between short texts is mostly hash collisions.
const VECTOR_FLOOR: f64 = 0.2;
/// Days after which an item counts half as fresh.
const HALF_LIFE_DAYS: f64 = 90.0;
const BANKS: [Bank; 8] = [
    Bank::CourseEvidence,
    Bank::ApprovedRules,
    Bank::WaveExamples,
    Bank::Counterexamples,
    Bank::PaperTrades,
    Bank::RejectedSetups,
    Bank::ModelErrors,
    Bank::Hypotheses,
];

#[derive(Debug, Clone)]
struct Entry {
    /// Term number and count, sorted by term number.
    terms: Vec<(u32, u32)>,
    len: u32,
    vector: Box<Vector>,
}

/// Searchable memory. Rebuilt from the stored items when the application starts.
#[derive(Debug, Clone, Default)]
pub struct Memory {
    items: Vec<MemoryItem>,
    index: Vec<Entry>,
    vocabulary: HashMap<String, u32>,
    by_id: HashMap<String, usize>,
}

/// Tags that give a result away. They are neither searchable nor returned while the result is hidden.
fn tells_outcome(tag: &str) -> bool {
    let t = tag.trim().to_lowercase();
    ["win", "won", "winner", "loss", "lost", "loser", "stopped", "stopped_out", "target_hit", "breakeven"].contains(&t.as_str())
        || t.starts_with("outcome")
        || t.starts_with("result")
}

fn hides_outcome(item: &MemoryItem, as_of: Ms) -> bool {
    match (item.outcome_r, item.outcome_known_at) {
        (None, None) => false,
        // A result without a date cannot be proven old enough, so it stays hidden.
        (Some(_), None) => true,
        (_, Some(t)) => t > as_of,
    }
}

impl Memory {
    /// Keeps the last item when an id appears more than once.
    pub fn new(items: Vec<MemoryItem>) -> Self {
        let mut m = Self::default();
        for i in items {
            m.retain(i);
        }
        m
    }

    /// Adds an item, or replaces the one with the same id (for example when its result becomes known).
    pub fn retain(&mut self, mut item: MemoryItem) {
        // A value that is not a number would poison every average it enters.
        item.confidence = if item.confidence.is_finite() { item.confidence.clamp(0.0, 1.0) } else { 0.0 };
        item.outcome_r = item.outcome_r.filter(|r| r.is_finite());
        let mut text = item.text.clone();
        for t in item.tags.iter().filter(|t| !tells_outcome(t)) {
            text.push(' ');
            text.push_str(t);
        }
        let mut counts: Vec<(u32, u32)> = Vec::new();
        let words = terms(&text);
        let len = words.len() as u32;
        for w in words {
            let next = self.vocabulary.len() as u32;
            let id = *self.vocabulary.entry(w).or_insert(next);
            counts.push((id, 1));
        }
        counts.sort_unstable();
        counts.dedup_by(|b, a| {
            let same = a.0 == b.0;
            if same {
                a.1 += b.1;
            }
            same
        });
        let entry = Entry { terms: counts, len, vector: Box::new(embed(&text)) };
        match self.by_id.get(&item.id) {
            Some(&i) => {
                self.items[i] = item;
                self.index[i] = entry;
            }
            None => {
                self.by_id.insert(item.id.clone(), self.items.len());
                self.items.push(item);
                self.index.push(entry);
            }
        }
    }

    /// Lexical (BM25) and vector (hashed character n-grams) scores, blended with freshness and context matches.
    ///
    /// Word statistics come only from items that were knowable at `as_of`: how rare a word becomes later would
    /// otherwise leak into today's ranking.
    pub fn recall(&self, params: &RecallParams, retrieval_id: &str, now: Ms) -> RecallResult {
        let as_of = params.as_of.unwrap_or(now);
        let words = query_terms(&params.query);
        let query: Vec<Option<u32>> = words.iter().map(|w| self.vocabulary.get(w).copied()).collect();
        let qv = embed(&params.query);
        let wanted = |b: Bank| params.banks.as_ref().is_none_or(|l| l.contains(&b));
        let counts = |i: usize| -> Vec<u32> {
            query.iter().map(|q| q.and_then(|q| self.index[i].terms.binary_search_by_key(&q, |t| t.0).ok().map(|k| self.index[i].terms[k].1)).unwrap_or(0)).collect()
        };
        let mut known: Vec<(usize, Vec<u32>)> = Vec::new();
        let (mut withheld_future, mut total_len) = (0, 0u64);
        let mut df = vec![0usize; query.len()];
        for (i, item) in self.items.iter().enumerate().filter(|(_, m)| wanted(m.bank)) {
            let tf = counts(i);
            if item.known_at > as_of {
                // Only the count leaves this function.
                let matches = words.is_empty() || tf.iter().any(|f| *f > 0) || cosine(&qv, &self.index[i].vector) >= VECTOR_FLOOR;
                withheld_future += u32::from(matches);
                continue;
            }
            total_len += self.index[i].len as u64;
            for (d, f) in df.iter_mut().zip(&tf) {
                *d += usize::from(*f > 0);
            }
            known.push((i, tf));
        }
        let avg = total_len as f64 / known.len().max(1) as f64;
        let weights: Vec<f64> = df.iter().map(|d| idf(known.len(), *d)).collect();
        let best: f64 = weights.iter().sum::<f64>() * (K1 + 1.0);
        let mut scored: Vec<(f64, f64, f64, f64, usize)> = Vec::new();
        for (i, tf) in &known {
            let (item, e) = (&self.items[*i], &self.index[*i]);
            let raw: f64 = tf.iter().zip(&weights).map(|(f, w)| bm25(*f as f64, *w, e.len as f64, avg)).sum();
            let lexical = if best > 0.0 { raw / best } else { 0.0 };
            let vector = cosine(&qv, &e.vector).clamp(0.0, 1.0);
            if !words.is_empty() && lexical <= 0.0 && vector < VECTOR_FLOOR {
                continue;
            }
            let age_days = as_of.saturating_sub(item.known_at) as f64 / DAY as f64;
            let freshness = math::pow(0.5, age_days / HALF_LIFE_DAYS);
            let (asked, matched) = context(params, item).iter().flatten().fold((0, 0), |(a, m), (hit, _)| (a + 1, m + i32::from(*hit)));
            let ctx = if asked > 0 { matched as f64 / asked as f64 } else { 0.0 };
            scored.push((0.45 * lexical + 0.30 * vector + 0.10 * freshness + 0.15 * ctx, lexical, vector, freshness, *i));
        }
        scored.sort_by(|a, b| {
            let (x, y) = (&self.items[a.4], &self.items[b.4]);
            b.0.total_cmp(&a.0).then(y.known_at.cmp(&x.known_at)).then_with(|| x.id.cmp(&y.id))
        });
        scored.truncate(params.limit.unwrap_or(10).min(100) as usize);
        let hits = scored
            .into_iter()
            .map(|(score, lexical, vector, freshness, i)| {
                let mut item = self.items[i].clone();
                let outcome_hidden = hides_outcome(&item, as_of);
                if outcome_hidden {
                    item.outcome_r = None;
                    item.outcome_known_at = None;
                    item.tags.retain(|t| !tells_outcome(t));
                }
                let tf = counts(i);
                let shared: Vec<&str> = words.iter().zip(&tf).filter(|(_, f)| **f > 0).map(|(w, _)| w.as_str()).take(6).collect();
                let mut why = Vec::new();
                if !shared.is_empty() {
                    why.push(format!("shares the words {}", shared.join(", ")));
                }
                if vector >= VECTOR_FLOOR {
                    why.push(format!("similar wording ({vector:.2})"));
                }
                why.extend(context(params, &item).iter().flatten().filter(|c| c.0).map(|c| c.1.to_string()));
                if why.is_empty() {
                    why.push("among the most recent".into());
                }
                RecallHit { item, score, lexical, vector, freshness, why: why.join("; "), outcome_hidden }
            })
            .collect();
        RecallResult { retrieval_id: retrieval_id.into(), as_of, hits, withheld_future, searched: known.len() as u32 }
    }

    /// Turns outcomes into hypotheses with counts and intervals. Never changes a rule.
    pub fn reflect(&self, as_of: Ms, now: Ms) -> Vec<MemoryItem> {
        crate::reflect::reflect(&self.items, as_of, now)
    }

    pub fn items(&self) -> &[MemoryItem] {
        &self.items
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let Some(i) = self.by_id.remove(id) else { return false };
        self.items.remove(i);
        self.index.remove(i);
        for v in self.by_id.values_mut().filter(|v| **v > i) {
            *v -= 1;
        }
        true
    }

    pub fn stats(&self) -> MemoryStats {
        let banks = BANKS
            .iter()
            .map(|b| {
                let times = || self.items.iter().filter(|i| i.bank == *b).map(|i| i.known_at);
                BankStats { bank: *b, items: times().count() as u32, oldest: times().min(), newest: times().max() }
            })
            .collect();
        MemoryStats {
            banks,
            total: self.items.len() as u32,
            index_dimensions: DIMS as u32,
            index_version: INDEX_VERSION.into(),
            open_hypotheses: self.items.iter().filter(|i| i.bank == Bank::Hypotheses && i.status.as_deref().is_none_or(|s| s == "open")).count() as u32,
        }
    }
}

/// For each context question that was asked: whether the item matches, and how to say it.
fn context(p: &RecallParams, i: &MemoryItem) -> [Option<(bool, &'static str)>; 4] {
    [
        p.instrument_id.as_ref().map(|x| (i.instrument_id.as_ref() == Some(x), "same instrument")),
        p.market_session.map(|x| (i.market_session == Some(x), "same session")),
        p.regime.map(|x| (i.regime == Some(x), "same volatility regime")),
        p.direction.map(|x| (i.direction == Some(x), "same direction")),
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn item(id: &str, text: &str, known_at: Ms) -> MemoryItem {
        MemoryItem {
            id: id.into(),
            bank: Bank::WaveExamples,
            text: text.into(),
            known_at,
            created_at: known_at,
            instrument_id: Some("xau".into()),
            tf: None,
            market_session: Some(SessionName::London),
            regime: Some(VolRegime::Normal),
            direction: Some(Direction::Long),
            rule: Some("wave@1".into()),
            source_ref: None,
            confidence: 1.0,
            outcome_r: None,
            outcome_known_at: None,
            tags: vec![],
            status: None,
        }
    }

    pub fn ask(query: &str, as_of: Ms) -> RecallParams {
        RecallParams { query: query.into(), banks: None, as_of: Some(as_of), instrument_id: None, market_session: None, regime: None, direction: None, limit: None }
    }

    #[test]
    fn nothing_from_the_future_comes_back_and_it_is_counted() {
        let m = Memory::new(vec![item("old", "shelf retest held", 100), item("edge", "shelf retest held", 200), item("new", "shelf retest held", 201)]);
        let r = m.recall(&ask("shelf retest", 200), "r", 999);
        assert_eq!((r.hits.len(), r.withheld_future, r.searched, r.as_of), (2, 1, 2, 200));
        assert!(r.hits.iter().all(|h| h.item.known_at <= 200));
        assert_eq!(m.recall(&ask("shelf", 50), "r", 999).hits.len(), 0);
    }

    #[test]
    fn a_later_result_is_stripped_with_its_tags_and_never_searchable() {
        let mut a = item("a", "shelf retest", 100);
        (a.outcome_r, a.outcome_known_at, a.tags) = (Some(2.0), Some(300), vec!["win".into(), "gold".into()]);
        let mut undated = item("b", "shelf retest", 100);
        undated.outcome_r = Some(-1.0);
        let m = Memory::new(vec![a, undated]);
        let r = m.recall(&ask("shelf", 299), "r", 999);
        for h in &r.hits {
            assert!(h.outcome_hidden && h.item.outcome_r.is_none() && h.item.outcome_known_at.is_none());
            assert!(!h.item.tags.iter().any(|t| t == "win"));
        }
        assert!(m.recall(&ask("win", 299), "r", 999).hits.iter().all(|h| h.lexical == 0.0));
        let r = m.recall(&ask("shelf", 300), "r", 999);
        let a = r.hits.iter().find(|h| h.item.id == "a").unwrap();
        assert!(!a.outcome_hidden && a.item.outcome_r == Some(2.0));
    }

    #[test]
    fn future_items_do_not_change_todays_scores() {
        let past = vec![item("a", "shelf retest in london", 1), item("b", "chop near the shelf", 2), item("c", "retest failed", 3)];
        let mut all = past.clone();
        all.extend((0..50).map(|i| item(&format!("f{i}"), "retest retest shelf words words words", 1_000 + i)));
        let (a, b) = (Memory::new(past).recall(&ask("shelf retest", 10), "r", 9), Memory::new(all).recall(&ask("shelf retest", 10), "r", 9));
        assert_eq!(a.hits, b.hits);
        assert_eq!(b.withheld_future, 50);
    }

    #[test]
    fn context_freshness_and_spelling_all_count() {
        let mut other = item("other", "shelf retest", 100);
        other.instrument_id = Some("us30".into());
        let m = Memory::new(vec![other, item("same", "shelf retest", 100), item("fresh", "shelf retest", 100 + 80 * DAY)]);
        let mut q = ask("shelf retest", 100 + 90 * DAY);
        assert_eq!(m.recall(&q, "r", 0).hits[0].item.id, "fresh");
        q.instrument_id = Some("us30".into());
        let r = m.recall(&q, "r", 0);
        assert_eq!(r.hits[0].item.id, "other");
        assert!(r.hits[0].why.contains("same instrument") && r.hits[0].why.contains("shelf"));
        let r = m.recall(&ask("retesting shelve", 100), "r", 0);
        assert!(!r.hits.is_empty() && r.hits[0].lexical == 0.0 && r.hits[0].vector >= VECTOR_FLOOR);
    }

    #[test]
    fn banks_limits_empty_queries_and_strange_values() {
        let mut idea = item("idea", "shelf", 1);
        idea.bank = Bank::Hypotheses;
        idea.confidence = f64::NAN;
        idea.outcome_r = Some(f64::INFINITY);
        let m = Memory::new(vec![idea, item("x", "shelf", i64::MIN), item("y", "shelf", 5)]);
        assert_eq!(m.items()[0].confidence, 0.0);
        let mut q = ask("shelf", i64::MAX);
        q.banks = Some(vec![Bank::WaveExamples]);
        let r = m.recall(&q, "r", 0);
        assert!(r.hits.iter().all(|h| h.item.bank == Bank::WaveExamples && h.score.is_finite()) && r.hits.len() == 2);
        q.limit = Some(0);
        assert!(m.recall(&q, "r", 0).hits.is_empty());
        assert_eq!(m.recall(&ask("", 10), "r", 0).hits.len(), 3);
        assert_eq!(Memory::default().recall(&ask("shelf", 10), "r", 0).searched, 0);
    }

    #[test]
    fn replace_and_remove_keep_the_index_in_step() {
        let mut m = Memory::new(vec![item("a", "alpha", 1), item("b", "bravo", 1), item("c", "charlie", 1)]);
        m.retain(item("b", "delta", 1));
        assert!(m.remove("a") && !m.remove("a"));
        assert_eq!(m.recall(&ask("delta", 5), "r", 0).hits[0].item.id, "b");
        assert_eq!(m.recall(&ask("charlie", 5), "r", 0).hits[0].item.id, "c");
        assert!(m.recall(&ask("bravo", 5), "r", 0).hits.is_empty());
        let s = m.stats();
        assert_eq!((s.total, s.banks.len(), s.index_dimensions), (2, 8, 256));
    }

    /// `cargo test --release -p traddy-knowledge speed -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement; run it in release"]
    fn speed_with_twenty_thousand_items() {
        let mut rng = Rng::new(3);
        let words: Vec<String> = (0..3_000).map(|_| (0..4 + rng.below(6)).map(|_| (b'a' + rng.below(26) as u8) as char).collect()).collect();
        let items = (0..20_000).map(|i| item(&format!("i{i}"), &(0..30).map(|_| words[(rng.f64().powi(3) * 3_000.0) as usize].as_str()).collect::<Vec<_>>().join(" "), i)).collect();
        let t = std::time::Instant::now();
        let m = Memory::new(items);
        println!("index built in {:?}", t.elapsed());
        let mut ms: Vec<f64> = (0..50)
            .map(|k| {
                let q = (0..8).map(|j| words[(k * 7 + j * 13) % 400].as_str()).collect::<Vec<_>>().join(" ");
                let t = std::time::Instant::now();
                assert!(!m.recall(&ask(&q, 15_000), "r", 0).hits.is_empty());
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        println!("recall p50 {:.2} ms, p95 {:.2} ms, worst {:.2} ms", ms[25], ms[47], ms[49]);
        assert!(cfg!(debug_assertions) || ms[47] < 30.0);
    }
}
