use super::news::{add_beliefs, clip};
use crate::params::*;
use crate::{App, Ctx};
use std::collections::BTreeSet;
use traddy_domain::*;
use traddy_knowledge::library as lib;
use traddy_signals::SignalConfig;

const SOURCE_KINDS: [&str; 7] = ["course", "manual", "workbook", "notes", "recording", "article", "other"];
/// Namespace of files in a pack that no author is named for.
const PACK_NAMESPACE: &str = "Specification";

// ---- sources and documents -------------------------------------------------------------------------------------

/// `library.sources`: Known sources, including missing ones.
pub fn sources(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<Source>> {
    let mut all: Vec<Source> = app.all("sources")?;
    all.sort_by(|a, b| (&a.namespace, a.title.to_lowercase(), &a.id).cmp(&(&b.namespace, b.title.to_lowercase(), &b.id)));
    Ok(all)
}

/// Whether the material is here follows from the documents, not from what somebody typed.
fn status_of(s: &Source, wanted: SourceStatus) -> SourceStatus {
    match (s.document_ids.is_empty(), wanted) {
        (false, _) => SourceStatus::Imported,
        (true, SourceStatus::Imported) if s.location.is_some() => SourceStatus::Located,
        (true, SourceStatus::Imported) => SourceStatus::Missing,
        (true, other) => other,
    }
}

/// `library.save_source`: Creates or changes a source.
pub fn save_source(app: &mut App, ctx: &Ctx, mut p: Source) -> ApiResult<Source> {
    for t in [&mut p.namespace, &mut p.title, &mut p.kind] {
        *t = t.trim().to_string();
    }
    p.location = p.location.map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
    if p.namespace.is_empty() || p.title.is_empty() {
        return Err(ApiError::invalid("A source needs a title and an author.").hint("The author keeps one person's teaching apart from another's."));
    }
    if p.title.chars().count() > 200 || p.namespace.chars().count() > 80 || p.note.len() > 5_000 || p.location.as_ref().is_some_and(|l| l.len() > 2_000) {
        return Err(ApiError::invalid("A text of this source is too long.").hint("Keep the title under 200 characters and the note under 5,000."));
    }
    if !SOURCE_KINDS.contains(&p.kind.as_str()) {
        return Err(ApiError::invalid(format!("\"{}\" is not a kind of source.", clip(&p.kind, 40))).hint(format!("Use one of: {}.", SOURCE_KINDS.join(", "))));
    }
    let old: Option<Source> = if p.id.is_empty() { None } else { Some(app.need("sources", "source", &p.id)?) };
    p.document_ids = old.as_ref().map(|o| o.document_ids.clone()).unwrap_or_default();
    if old.as_ref().is_some_and(|o| o.namespace != p.namespace && !o.document_ids.is_empty()) {
        return Err(ApiError::refused("This source already has documents, so it cannot move to another author.").hint("Delete its documents first, then import them under the other author."));
    }
    p.status = status_of(&p, p.status);
    p.updated_at = ctx.now;
    if let Some(o) = &old {
        if (Source { updated_at: o.updated_at, ..p.clone() }) == *o {
            return Ok(o.clone());
        }
    } else {
        p.id = app.new_id("source")?;
    }
    app.save("sources", &p.id, &p)?;
    app.audit(ctx, "data", &p.id, format!("{} a source in the library.", if old.is_some() { "Changed" } else { "Added" }), None)?;
    Ok(p)
}

/// `library.delete_source`: Deletes a source.
pub fn delete_source(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    app.need::<Source>("sources", "source", &p.id)?;
    let docs = app.all::<Document>("documents")?.iter().filter(|d| d.source_id.as_deref() == Some(p.id.as_str())).count();
    if docs > 0 {
        return Err(ApiError::refused(format!("{docs} imported documents belong to this source.")).hint("Delete them first."));
    }
    app.remove("sources", &p.id)?;
    app.audit(ctx, "data", &p.id, "Deleted a source from the library.", None)?;
    Ok(Empty {})
}

fn cites(card: &RuleCard, document: &str) -> bool {
    card.evidence.iter().any(|c| c.document_id.as_deref() == Some(document))
}

fn summary(d: &Document, cards: &[RuleCard]) -> DocumentSummary {
    DocumentSummary {
        id: d.id.clone(),
        source_id: d.source_id.clone(),
        namespace: d.namespace.clone(),
        title: d.title.clone(),
        file_name: d.file_name.clone(),
        sha256: d.sha256.clone(),
        bytes: d.bytes,
        imported_at: d.imported_at,
        passages: d.passages.len() as u32,
        cards: cards.iter().filter(|c| cites(c, &d.id)).count() as u32,
        redactions: d.redactions,
    }
}

/// `library.documents`: Imported documents.
pub fn documents(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<DocumentSummary>> {
    let cards: Vec<RuleCard> = app.all("cards")?;
    let mut all: Vec<DocumentSummary> = app.all::<Document>("documents")?.iter().map(|d| summary(d, &cards)).collect();
    all.sort_by(|a, b| (&a.namespace, a.title.to_lowercase(), &a.id).cmp(&(&b.namespace, b.title.to_lowercase(), &b.id)));
    Ok(all)
}

/// `library.document`: One document with its passages.
pub fn document(app: &mut App, _ctx: &Ctx, p: IdParams) -> ApiResult<Document> {
    app.need("documents", "document", &p.id)
}

/// Stores a document unless the same text by the same author is here already. Returns it and whether it is new.
fn add_document(app: &mut App, ctx: &Ctx, p: &DocumentImportParams, known: &mut Vec<(String, String, String)>) -> ApiResult<(Document, bool)> {
    let namespace = p.namespace.trim();
    let hash = sha256(p.content.as_bytes());
    if let Some((id, ..)) = known.iter().find(|(_, h, n)| *h == hash && n == namespace) {
        return Ok((app.need("documents", "document", id)?, false));
    }
    // Checked before an id is used up.
    let draft = lib::read_document(p, "doc", ctx.now)?;
    let id = app.new_id("doc")?;
    let d = Document {
        passages: draft.passages.into_iter().enumerate().map(|(i, x)| Passage { id: format!("{id}.{}", i + 1), ..x }).collect(),
        id: id.clone(),
        ..draft
    };
    app.save("documents", &id, &d)?;
    known.push((id, hash, namespace.into()));
    Ok((d, true))
}

fn known_documents(app: &App) -> ApiResult<Vec<(String, String, String)>> {
    Ok(app.all::<Document>("documents")?.into_iter().map(|d| (d.id, d.sha256, d.namespace)).collect())
}

/// `library.import`: Imports a text document.
pub fn import(app: &mut App, ctx: &Ctx, mut p: DocumentImportParams) -> ApiResult<DocumentSummary> {
    p.source_id = p.source_id.filter(|s| !s.is_empty());
    let source: Option<Source> = p.source_id.as_deref().map(|id| app.need("sources", "source", id)).transpose()?;
    if let Some(s) = source.as_ref().filter(|s| s.namespace != p.namespace.trim()) {
        return Err(ApiError::refused(format!("The source belongs to \"{}\", the document to \"{}\".", s.namespace, clip(p.namespace.trim(), 80)))
            .hint("Teachings of different authors are never mixed. Choose the same author, or another source."));
    }
    let mut known = known_documents(app)?;
    let (mut d, new) = add_document(app, ctx, &p, &mut known)?;
    if let Some(mut s) = source {
        if d.source_id.is_none() {
            d.source_id = Some(s.id.clone());
            app.save("documents", &d.id, &d)?;
        }
        if d.source_id.as_ref() == Some(&s.id) && !s.document_ids.contains(&d.id) {
            s.document_ids.push(d.id.clone());
            s.status = SourceStatus::Imported;
            s.updated_at = ctx.now;
            app.save("sources", &s.id, &s)?;
        }
    }
    if new {
        app.audit(ctx, "data", &d.id, format!("Imported a document with {} passages. {} possible secrets were blanked.", d.passages.len(), d.redactions), Some(format!("{{\"sha256\":\"{}\"}}", d.sha256)))?;
    }
    Ok(summary(&d, &app.all::<RuleCard>("cards")?))
}

/// `library.delete_document`: Deletes a document no card cites.
pub fn delete_document(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    let d: Document = app.need("documents", "document", &p.id)?;
    let citing: Vec<String> = app.all::<RuleCard>("cards")?.iter().filter(|c| cites(c, &d.id)).map(|c| format!("\"{}\"", c.title)).collect();
    if !citing.is_empty() {
        return Err(ApiError::refused(format!("This document is quoted by {}.", citing.join(", "))).hint("Remove those quotes first, or the rules would lose their evidence."));
    }
    app.remove("documents", &d.id)?;
    for mut s in app.all::<Source>("sources")?.into_iter().filter(|s| s.document_ids.contains(&d.id)) {
        s.document_ids.retain(|x| *x != d.id);
        s.status = status_of(&s, s.status);
        s.updated_at = ctx.now;
        app.save("sources", &s.id, &s)?;
    }
    app.audit(ctx, "data", &d.id, "Deleted a document from the library.", None)?;
    Ok(Empty {})
}

/// `library.search`: Searches passages.
pub fn search(app: &mut App, _ctx: &Ctx, p: SearchParams) -> ApiResult<Vec<SearchHit>> {
    if p.query.trim().is_empty() {
        return Err(ApiError::invalid("Enter something to search for."));
    }
    let limit = p.limit.unwrap_or(20).clamp(1, 100) as usize;
    Ok(lib::search(&app.all::<Document>("documents")?, &clip(&p.query, 500), p.namespace.as_deref(), limit))
}

// ---- rule cards ------------------------------------------------------------------------------------------------

/// `library.cards`: Rule cards.
pub fn cards(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<RuleCard>> {
    app.all("cards")
}

fn built_in(id: &str) -> Option<RuleCard> {
    SignalConfig::default_cards(0).into_iter().find(|c| c.id == id)
}

/// Stores a card and lets everything that follows from it take effect at once: the engine reads its numbers and
/// approvals from the cards, and memory knows a rule only while it is approved.
fn put_card(app: &mut App, ctx: &Ctx, card: &RuleCard) -> ApiResult<()> {
    app.save("cards", &card.id, card)?;
    app.cache.signals = None;
    let memory_id = rule_memory(&card.id);
    if card.status == CardStatus::Approved {
        app.remember(MemoryItem {
            id: memory_id,
            bank: Bank::ApprovedRules,
            text: format!("{}: {} {}", card.title, card.statement, card.interpretation),
            known_at: ctx.now,
            created_at: ctx.now,
            instrument_id: None,
            tf: None,
            market_session: None,
            regime: None,
            direction: None,
            rule: Some(format!("{}@{}", card.id, card.version)),
            source_ref: Some(card.id.clone()),
            confidence: 1.0,
            outcome_r: None,
            outcome_known_at: None,
            tags: vec!["rule".into(), card.namespace.clone()],
            status: Some("approved".into()),
        })?;
    } else {
        app.remove("memory", &memory_id)?;
        app.memory()?.remove(&memory_id);
    }
    Ok(())
}

fn rule_memory(card_id: &str) -> String {
    format!("rule-{card_id}")
}

/// A built-in card describes something the engine does, so its settings and their limits cannot be invented.
fn fit_built_in(card: &mut RuleCard, base: &RuleCard) -> ApiResult<()> {
    if card.status == CardStatus::Superseded {
        return Err(ApiError::refused("The wave engine needs this definition, so it cannot be retired.").hint("Edit it instead. It then goes back to review."));
    }
    let same_keys = card.params.len() == base.params.len() && base.params.iter().all(|b| card.params.iter().any(|p| p.key == b.key));
    if !same_keys {
        return Err(ApiError::invalid("The settings of a built-in rule cannot be added or removed.").hint("Change their values instead."));
    }
    let mut params = Vec::with_capacity(base.params.len());
    for b in &base.params {
        let Some(p) = card.params.iter().find(|p| p.key == b.key) else { continue };
        if !(p.value.is_finite() && p.value >= b.min && p.value <= b.max) {
            return Err(ApiError::invalid(format!("\"{}\" must be between {} and {} {}.", b.label, b.min, b.max, b.unit)));
        }
        if b.step >= 1.0 && p.value.fract() != 0.0 {
            return Err(ApiError::invalid(format!("\"{}\" must be a whole number.", b.label)));
        }
        params.push(CardParam { value: p.value, hypothesis: p.hypothesis, ..b.clone() });
    }
    card.params = params;
    card.gates_proposals = base.gates_proposals;
    card.tests = base.tests.clone();
    Ok(())
}

/// `library.save_card`: Creates or changes a card. An approved card goes back to review.
pub fn save_card(app: &mut App, ctx: &Ctx, mut p: RuleCard) -> ApiResult<RuleCard> {
    p.id = p.id.trim().to_string();
    let old: Option<RuleCard> = if p.id.is_empty() { None } else { Some(app.need("cards", "rule card", &p.id)?) };
    match built_in(&p.id) {
        Some(base) => fit_built_in(&mut p, &base)?,
        // The engine reads only its own cards. A card of the trader's cannot gate anything, so it must not say so.
        None => p.gates_proposals = false,
    }
    if old.is_none() {
        p.id = app.new_id("card")?;
    }
    for c in &p.evidence {
        if let Some(id) = c.document_id.as_deref().filter(|d| !d.is_empty()) {
            app.need::<Document>("documents", "document", id)?;
        }
    }
    let mut all: Vec<RuleCard> = app.all("cards")?;
    if let Some(id) = p.contradicts.iter().find(|id| !all.iter().any(|c| c.id == **id)) {
        return Err(ApiError::not_found("rule card", id));
    }
    let card = lib::save_card(old.as_ref(), p, ctx.now)?;
    if old.as_ref() == Some(&card) {
        return Ok(card);
    }
    // A contradiction is shown on both cards, and taking it back on one takes it back on the other.
    let dropped: Vec<String> = old.iter().flat_map(|o| &o.contradicts).filter(|id| !card.contradicts.contains(id)).cloned().collect();
    let stored = all.clone();
    for c in all.iter_mut().filter(|c| dropped.contains(&c.id)) {
        c.contradicts.retain(|x| *x != card.id);
    }
    all.retain(|c| c.id != card.id);
    all.push(card.clone());
    lib::mirror_contradictions(&mut all);
    for c in all.iter().filter(|c| c.id != card.id && !stored.contains(c)) {
        app.save("cards", &c.id, c)?;
    }
    put_card(app, ctx, &card)?;
    let end = match &old {
        Some(o) if o.status == CardStatus::Approved && card.status != CardStatus::Approved => " Its approval no longer applies and it is back in review.",
        _ => "",
    };
    let verb = if old.is_some() { "Changed" } else { "Created" };
    app.audit(ctx, "rule", &card.id, format!("{verb} the rule card \"{}\", now version {}.{end}", card.title, card.version), None)?;
    Ok(card)
}

fn person(app: &mut App) -> ApiResult<String> {
    let name = app.settings()?.reviewer_name.trim().to_string();
    Ok(if name.is_empty() { "Trader".into() } else { name })
}

/// `library.review`: Records a reviewer's verdict.
pub fn review(app: &mut App, ctx: &Ctx, mut p: CardReviewParams) -> ApiResult<RuleCard> {
    let mut card: RuleCard = app.need("cards", "rule card", &p.id)?;
    p.reviewer = clip(p.reviewer.trim(), 80);
    if p.reviewer.is_empty() {
        p.reviewer = person(app)?;
    }
    if p.note.len() > 5_000 {
        return Err(ApiError::invalid("The note is too long.").hint("Keep it under 5,000 characters."));
    }
    lib::review_card(&mut card, &p, ctx.now)?;
    put_card(app, ctx, &card)?;
    let word = match p.verdict {
        ReviewVerdict::Agree => "agrees",
        ReviewVerdict::Disagree => "disagrees",
        ReviewVerdict::Unsure => "is unsure",
    };
    // Names stay on the card and out of the log.
    app.audit(ctx, "rule", &card.id, format!("A reviewer {word} with version {} of the rule card \"{}\".", card.version, card.title), None)?;
    Ok(card)
}

/// `library.decide`: Approves or rejects a card.
pub fn decide(app: &mut App, ctx: &Ctx, mut p: CardDecisionParams) -> ApiResult<RuleCard> {
    let mut card: RuleCard = app.need("cards", "rule card", &p.id)?;
    p.note = p.note.trim().to_string();
    if p.approve && p.note.is_empty() {
        if card.reviews.is_empty() {
            return Err(ApiError::refused("This rule was not approved: nobody has reviewed it and no reason was given.")
                .hint("Record a review first, or write one sentence about why you approve it."));
        }
        let agree = card.reviews.iter().filter(|r| r.verdict == ReviewVerdict::Agree).count();
        p.note = format!("Approved on the recorded reviews ({agree} of {} agree).", card.reviews.len());
    }
    let by = person(app)?;
    lib::decide_card(&mut card, &p, &by, ctx.now)?;
    put_card(app, ctx, &card)?;
    let verb = if p.approve { "Approved" } else { "Rejected" };
    let data = serde_json::to_string(&serde_json::json!({ "version": card.version, "reviews": card.reviews.len() })).ok();
    app.audit(ctx, "rule", &card.id, format!("{verb} version {} of the rule card \"{}\".", card.version, card.title), data)?;
    Ok(card)
}

/// `library.delete_card`: Deletes a card the engine does not need.
pub fn delete_card(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    let card: RuleCard = app.need("cards", "rule card", &p.id)?;
    if built_in(&p.id).is_some() {
        return Err(ApiError::refused("The wave engine needs this definition, so it cannot be deleted.").hint("Reject it if you disagree. The engine then stops proposing."));
    }
    for mut c in app.all::<RuleCard>("cards")?.into_iter().filter(|c| c.contradicts.contains(&p.id)) {
        c.contradicts.retain(|x| *x != p.id);
        app.save("cards", &c.id, &c)?;
    }
    app.remove("cards", &p.id)?;
    app.cache.signals = None;
    app.remove("memory", &rule_memory(&p.id))?;
    app.memory()?.remove(&rule_memory(&p.id));
    app.audit(ctx, "rule", &p.id, format!("Deleted the rule card \"{}\".", card.title), None)?;
    Ok(Empty {})
}

/// `library.coverage`: What is covered and what is missing.
pub fn coverage(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Coverage> {
    Ok(lib::coverage(&app.all::<Source>("sources")?, &app.all::<Document>("documents")?, &app.all::<RuleCard>("cards")?))
}

// ---- specification pack ----------------------------------------------------------------------------------------

/// The author the news notes speak of most, among the authors the pack itself names.
fn notes_author(sources: &[Source], notes: &str) -> String {
    let names: BTreeSet<&str> = sources.iter().map(|s| s.namespace.as_str()).filter(|n| *n != "Author not stated").collect();
    let low = notes.to_lowercase();
    names
        .into_iter()
        .map(|n| (low.matches(&n.to_lowercase()).count(), n))
        .filter(|(k, _)| *k > 0)
        .max_by_key(|(k, _)| *k)
        .map_or_else(|| PACK_NAMESPACE.to_string(), |(_, n)| n.to_string())
}

/// Sections of a Markdown text as heading and body.
fn sections(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') {
            out.push((line.trim_start_matches('#').trim().to_string(), String::new()));
        } else if let Some((_, body)) = out.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    out
}

/// Adds what the pack says about a firm on file to that firm's notes. Numbers stay empty: the trader reads them
/// from the firm's own page and signs. Returns the firms changed and the firms that had this text already.
fn add_firm_notes(app: &mut App, ctx: &Ctx, texts: &[String]) -> ApiResult<(u32, u32)> {
    let (mut changed, mut same) = (0, 0);
    let found: Vec<(String, String)> = texts.iter().flat_map(|t| sections(t)).collect();
    for mut policy in app.all::<FirmPolicy>("policies")? {
        let firm = policy.firm.split_whitespace().next().unwrap_or_default().to_lowercase();
        if firm.len() < 3 {
            continue;
        }
        let mut new_text = false;
        let mut seen = false;
        for (heading, body) in &found {
            let named = heading.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == firm);
            let body = body.trim();
            if !named || body.is_empty() {
                continue;
            }
            seen = true;
            let text = clip(body, 4_000);
            if !policy.notes.contains(&text) && policy.notes.len() + text.len() < 19_000 {
                policy.notes = format!("{}\n\nFrom your own notes, not checked: {text}", policy.notes.trim()).trim().to_string();
                new_text = true;
            }
        }
        if new_text {
            // Through the usual path, so the version goes up and an earlier signature ends.
            super::accounts::save_policy(app, ctx, policy)?;
            changed += 1;
        } else {
            same += u32::from(seen);
        }
    }
    Ok((changed, same))
}

fn examples(lines: &[String]) -> String {
    lines.iter().take(5).map(|t| format!("\"{}\"", clip(t, 80))).collect::<Vec<_>>().join(", ")
}

/// `library.import_pack`: Loads a specification pack from the trader's disk.
pub fn import_pack(app: &mut App, ctx: &Ctx, p: PackParams) -> ApiResult<PackImport> {
    if p.files.is_empty() {
        return Err(ApiError::invalid("No file was chosen.").hint("Choose the Markdown files of the pack."));
    }
    if p.files.len() > 500 || p.files.iter().map(|f| f.content.len()).sum::<usize>() > 40_000_000 {
        return Err(ApiError::invalid("The pack is too large.").hint("Import at most 500 files and 40 MB at a time."));
    }
    let pack = lib::read_pack(&p.files, ctx.now);
    let mut out = PackImport { sources: 0, hypotheses: 0, documents: 0, policies: 0, notes: Vec::new(), ignored: pack.ignored.clone() };
    let told = |out: &mut PackImport, one: &str, many: &str, known: u32| match known {
        0 => {}
        1 => out.notes.push(format!("1 {one} was already here and stayed as it was.")),
        n => out.notes.push(format!("{n} {many} were already here and stayed as they were.")),
    };

    let mut known = 0;
    for s in &pack.sources {
        if app.store.get("sources", &s.id)?.is_some() {
            known += 1;
        } else {
            app.save("sources", &s.id, s)?;
            out.sources += 1;
        }
    }
    told(&mut out, "source", "sources", known);

    // News and firm notes are kept as documents too, so that everything in the pack can be searched and quoted.
    let author = pack.news_notes.as_deref().map(|n| notes_author(&pack.sources, n));
    let mut documents = pack.documents;
    if let (Some(text), Some(author)) = (&pack.news_notes, &author) {
        documents.push(DocumentImportParams { file_name: "news-notes.md".into(), content: text.clone(), namespace: author.clone(), title: Some("News notes".into()), source_id: None });
    }
    for (i, text) in pack.policy_notes.iter().enumerate() {
        documents.push(DocumentImportParams {
            file_name: format!("firm-notes-{}.md", i + 1),
            content: text.clone(),
            namespace: PACK_NAMESPACE.into(),
            title: Some("Notes on firm rules".into()),
            source_id: None,
        });
    }
    let mut here = known_documents(app)?;
    let mut known = 0;
    for d in &documents {
        match add_document(app, ctx, d, &mut here) {
            Ok((_, true)) => out.documents += 1,
            Ok((_, false)) => known += 1,
            Err(e) => out.ignored.push(format!("{} ({})", d.file_name, e.message)),
        }
    }
    told(&mut out, "document", "documents", known);

    if let (Some(text), Some(author)) = (&pack.news_notes, &author) {
        let (new, known, unread) = add_beliefs(app, text, author)?;
        out.hypotheses = new;
        told(&mut out, "belief about news", "beliefs about news", known);
        if !unread.is_empty() {
            let lines = if unread.len() == 1 { "1 line of the news notes states".into() } else { format!("{} lines of the news notes state", unread.len()) };
            out.notes.push(format!("{lines} no direction that could be read, for example {}.", examples(&unread)));
        }
    }

    let (changed, same) = add_firm_notes(app, ctx, &pack.policy_notes)?;
    out.policies = changed;
    told(&mut out, "firm note", "firm notes", same);
    if changed > 0 {
        out.notes.push("Firm notes were added without any number. Copy the limits from each firm's own page and sign them.".into());
    }
    match pack.sources.iter().filter(|s| s.status != SourceStatus::Imported).count() {
        0 => {}
        1 => out.notes.push("1 source is only named or linked. Export it yourself and import the text to use it.".into()),
        n => out.notes.push(format!("{n} sources are only named or linked. Export them yourself and import the text to use them.")),
    }
    if !pack.unread.is_empty() {
        let lines = if pack.unread.len() == 1 { "1 line of the source list names".into() } else { format!("{} lines of the source list name", pack.unread.len()) };
        out.notes.push(format!("{lines} neither a link nor a missing original, so no source was made, for example {}.", examples(&pack.unread)));
    }
    if out.sources + out.documents + out.hypotheses + out.policies > 0 {
        app.audit(
            ctx,
            "data",
            "library",
            format!("Loaded a specification pack: {} sources, {} documents, {} beliefs about news and notes on {} firms. {} files were skipped.", out.sources, out.documents, out.hypotheses, out.policies, out.ignored.len()),
            None,
        )?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::{App, Ctx, MemStore, NoServices, rpc};
    use traddy_domain::*;

    /// The engine's own settings, not only what the interface shows of them.
    #[test]
    fn approvals_and_numbers_reach_the_engine_settings() {
        let ctx = Ctx { now: 1_798_200_000_000, host: Host::Server, actor: Actor::Person };
        let mut app = App::open(Box::new(MemStore::default()), Box::new(NoServices), &ctx).unwrap();
        assert!(app.signal_config().unwrap().approved.is_empty());
        for id in app.signal_config().unwrap().unapproved(Some(Direction::Short)) {
            rpc::call(&mut app, &ctx, "library.decide", &format!(r#"{{"id":"{id}","approve":true,"note":"Checked."}}"#)).unwrap();
            assert!(app.signal_config().unwrap().approved.contains(&id));
        }
        assert!(app.signal_config().unwrap().unapproved(Some(Direction::Short)).is_empty());

        let cards: Vec<RuleCard> = serde_json::from_str(&rpc::call(&mut app, &ctx, "library.cards", "{}").unwrap()).unwrap();
        let mut c = cards.into_iter().find(|c| c.id == "icc.correction").unwrap();
        c.params[0].value = 0.35;
        rpc::call(&mut app, &ctx, "library.save_card", &serde_json::to_string(&c).unwrap()).unwrap();
        let now = app.signal_config().unwrap();
        assert_eq!((now.min_retrace_frac, now.unapproved(None)), (0.35, vec!["icc.correction".to_string()]));
    }
}
