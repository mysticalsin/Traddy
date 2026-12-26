use super::news::clip;
use crate::params::*;
use crate::{App, Ctx};
use std::collections::HashSet;
use traddy_domain::*;
use traddy_knowledge::memory::{GraphInput, graph as draw};

/// `memory.recall`: Searches memory as of an instant.
pub fn recall(app: &mut App, ctx: &Ctx, mut p: RecallParams) -> ApiResult<RecallResult> {
    p.query = clip(&p.query, 1_000);
    // Nothing can be known later than now, whatever is asked.
    p.as_of = Some(p.as_of.map_or(ctx.now, |t| t.min(ctx.now)));
    // The same question gives the same id. Reading must not change what is stored.
    let id = format!("recall-{}", &hash_json(&(&p, ctx.now))[..16]);
    let veiled = super::journal::veiled(app)?;
    let mut out = app.memory()?.recall(&p, &id, ctx.now);
    out.hits.retain(|h| !from(&h.item, &veiled));
    Ok(out)
}

/// Whether an item was written from one of these trades.
fn from(i: &MemoryItem, trades: &HashSet<String>) -> bool {
    i.source_ref.as_ref().is_some_and(|r| trades.contains(r))
}

/// `memory.retain`: Stores an observation or an idea. Never a rule.
pub fn retain(app: &mut App, ctx: &Ctx, p: RetainParams) -> ApiResult<MemoryItem> {
    let text = p.text.trim();
    if text.is_empty() || text.chars().count() > 5_000 {
        return Err(ApiError::invalid("The text must have between 1 and 5,000 characters."));
    }
    let tool = ctx.actor == Actor::Tool;
    if p.bank == Bank::PaperTrades {
        return Err(ApiError::refused("Experience comes from trades only. Nobody can write it by hand.").hint("Store an observation or a hypothesis instead."));
    }
    // Observations and ideas. Rules, course evidence and rejected setups have a source a tool cannot vouch for.
    if tool && !matches!(p.bank, Bank::WaveExamples | Bank::Counterexamples | Bank::ModelErrors | Bank::Hypotheses) {
        return Err(ApiError::refused("A tool may store observations and hypotheses only.").hint("Use the bank wave_examples, counterexamples, model_errors or hypotheses."));
    }
    let known_at = p.known_at.unwrap_or(ctx.now);
    if known_at > ctx.now {
        return Err(ApiError::invalid("This would only be known in the future.").hint("Leave the time empty to use now."));
    }
    // A tool writes at the present. Dating a note back would let what happened later reach an earlier decision.
    if tool && known_at != ctx.now {
        return Err(ApiError::refused("A tool cannot date a note back.").hint("Leave the time empty. The note counts from now."));
    }
    let instrument_id = p.instrument_id.filter(|i| !i.is_empty());
    if let Some(i) = &instrument_id {
        app.instrument(i)?;
    }
    let mut tags: Vec<String> = Vec::new();
    for t in p.tags.unwrap_or_default().into_iter().take(20) {
        let t = clip(t.trim(), 60);
        // These prefixes carry the bookkeeping of the engine's own hypotheses.
        if !t.is_empty() && !tags.contains(&t) && !["group:", "cases:", "written by"].iter().any(|x| t.starts_with(x)) {
            tags.push(t);
        }
    }
    tags.push(if tool { "written by a tool" } else { "written by hand" }.into());
    let item = MemoryItem {
        id: app.new_id("note")?,
        bank: p.bank,
        text: text.into(),
        known_at,
        created_at: ctx.now,
        instrument_id,
        tf: None,
        market_session: None,
        regime: None,
        direction: None,
        rule: None,
        source_ref: p.source_ref.map(|s| clip(s.trim(), 200)).filter(|s| !s.is_empty()),
        confidence: if tool { 0.3 } else { 0.5 },
        outcome_r: None,
        outcome_known_at: None,
        tags,
        status: (p.bank == Bank::Hypotheses).then(|| "open".into()),
    };
    app.remember(item.clone())?;
    app.audit(ctx, "memory", &item.id, format!("Stored a note among the {}.", bank_name(p.bank)), None)?;
    Ok(item)
}

fn bank_name(b: Bank) -> &'static str {
    match b {
        Bank::CourseEvidence => "course evidence",
        Bank::ApprovedRules => "approved rules",
        Bank::WaveExamples => "wave examples",
        Bank::Counterexamples => "counterexamples",
        Bank::PaperTrades => "paper trades",
        Bank::RejectedSetups => "rejected setups",
        Bank::ModelErrors => "model errors",
        Bank::Hypotheses => "hypotheses",
    }
}

/// `memory.list`: Items, newest first.
pub fn list(app: &mut App, _ctx: &Ctx, p: MemoryListParams) -> ApiResult<Vec<MemoryItem>> {
    let veiled = super::journal::veiled(app)?;
    let mut all: Vec<&MemoryItem> = app.memory()?.items().iter().filter(|i| p.bank.is_none_or(|b| b == i.bank) && !from(i, &veiled)).collect();
    all.sort_by(|a, b| (b.known_at, b.created_at, &b.id).cmp(&(a.known_at, a.created_at, &a.id)));
    Ok(all.into_iter().take(p.limit.unwrap_or(200).min(5_000) as usize).cloned().collect())
}

/// `memory.reflect`: Turns outcomes into open hypotheses.
pub fn reflect(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<Vec<MemoryItem>> {
    let new = app.memory()?.reflect(ctx.now, ctx.now);
    for i in &new {
        app.remember(i.clone())?;
    }
    if !new.is_empty() {
        app.audit(ctx, "memory", "hypotheses", format!("Looked over past results and wrote down {} open questions.", new.len()), None)?;
    }
    Ok(new)
}

/// `memory.decide`: Marks a hypothesis approved or rejected.
pub fn decide(app: &mut App, ctx: &Ctx, p: DecideParams) -> ApiResult<MemoryItem> {
    let mut item: MemoryItem = app.need("memory", "memory item", &p.id)?;
    if item.bank != Bank::Hypotheses {
        return Err(ApiError::refused("Only a hypothesis can be approved or rejected."));
    }
    let note = p.note.trim();
    if note.is_empty() || note.chars().count() > 2_000 {
        return Err(ApiError::invalid("The decision needs a reason of at most 2,000 characters.").hint("Write one sentence about why, so it can be checked later."));
    }
    let to = if p.approve { "approved" } else { "rejected" };
    if item.status.as_deref() == Some(to) {
        return Err(ApiError::refused(format!("This hypothesis is already {to}.")));
    }
    item.status = Some(to.into());
    app.remember(item.clone())?;
    let end = if p.approve { " It stays an idea: only a rule card can change what the engine does." } else { "" };
    let data = serde_json::to_string(&serde_json::json!({ "reason": note })).ok();
    app.audit(ctx, "memory", &item.id, format!("Marked a hypothesis as {to}.{end}"), data)?;
    Ok(item)
}

/// `memory.delete`: Forgets one item or one bank.
pub fn delete(app: &mut App, ctx: &Ctx, p: MemoryDeleteParams) -> ApiResult<MemoryStats> {
    let (ids, summary) = match (p.id.filter(|i| !i.is_empty()), p.bank) {
        (Some(id), None) => {
            app.need::<MemoryItem>("memory", "memory item", &id)?;
            (vec![id], "Forgot one item.".to_string())
        }
        (None, Some(b)) => {
            let ids: Vec<String> = app.memory()?.items().iter().filter(|i| i.bank == b).map(|i| i.id.clone()).collect();
            let text = format!("Forgot all {} items among the {}.", ids.len(), bank_name(b));
            (ids, text)
        }
        _ => return Err(ApiError::invalid("Choose either one item or one bank to forget.")),
    };
    for id in &ids {
        app.remove("memory", id)?;
    }
    if ids.len() > 1 {
        // Cheaper to read the rest again than to take many items out one by one.
        app.cache.memory = None;
    } else {
        for id in &ids {
            app.memory()?.remove(id);
        }
    }
    let subject = match &ids[..] {
        [one] => one.clone(),
        _ => "memory".into(),
    };
    app.audit(ctx, "memory", &subject, summary, None)?;
    Ok(app.memory()?.stats())
}

/// `memory.stats`: Size of each bank and state of the index.
pub fn stats(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<MemoryStats> {
    Ok(app.memory()?.stats())
}

/// `memory.rebuild`: Rebuilds the search index.
pub fn rebuild(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<MemoryStats> {
    app.cache.memory = None;
    let stats = app.memory()?.stats();
    app.audit(ctx, "memory", "memory", format!("Rebuilt the search index over {} items.", stats.total), None)?;
    Ok(stats)
}

/// `memory.export`: Every item as JSON lines.
pub fn export(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<TextFile> {
    let mut all: Vec<MemoryItem> = app.all("memory")?;
    all.sort_by(|a, b| (a.known_at, &a.id).cmp(&(b.known_at, &b.id)));
    let mut content = String::new();
    for i in &all {
        content.push_str(&serde_json::to_string(i).map_err(|e| ApiError::internal(format!("A memory item could not be written: {e}.")))?);
        content.push('\n');
    }
    Ok(TextFile { name: "traddy-memory.jsonl".into(), mime: "application/x-ndjson".into(), content })
}

/// `memory.graph`: How sources, rules, trades and ideas connect.
pub fn graph(app: &mut App, ctx: &Ctx, p: GraphParams) -> ApiResult<Graph> {
    let experiments = super::research::list(app, ctx, Empty {})?;
    let events = traddy_news::names(&app.news()?);
    let (sources, documents, cards, beliefs) = (app.all("sources")?, app.all("documents")?, app.all("cards")?, app.all("beliefs")?);
    let strategies: Vec<StrategySpec> = app.all("strategies")?;
    let memory = app.memory()?.items();
    let input = GraphInput {
        sources: &sources,
        documents: &documents,
        cards: &cards,
        strategies: &strategies,
        experiments: &experiments,
        events: &events,
        memory,
        beliefs: &beliefs,
    };
    Ok(draw(&input, p.focus.as_deref(), p.limit.unwrap_or(150).clamp(1, 2_000) as usize))
}
