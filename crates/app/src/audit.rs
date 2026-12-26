//! The tamper-evident log: each entry carries the hash of the one before it.
use crate::{App, Ctx};
use traddy_domain::*;

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// What is known about the log. Entries written here extend a chain that was checked in full when the store was
/// opened, so asking for its state costs nothing.
#[derive(Clone)]
pub(crate) struct Chain {
    seq: u32,
    hash: String,
    pub entries: u32,
    /// The first problem found, when there is one.
    pub broken: Option<AuditCheck>,
}

impl Default for Chain {
    fn default() -> Self {
        Self { seq: 0, hash: GENESIS.into(), entries: 0, broken: None }
    }
}

impl Chain {
    pub fn head(&self) -> &str {
        &self.hash
    }
}

/// Number and hash of the newest entry, kept outside the log so that cutting off its end is noticed too.
type Head = (u32, String);

fn digest(e: &AuditEvent) -> String {
    let actor = match e.actor {
        Actor::Person => "person",
        Actor::Tool => "tool",
    };
    // Length-prefixed fields, so no two different entries can give the same text.
    let mut text = String::new();
    for part in [&e.seq.to_string(), &e.at.to_string(), actor, &e.kind, &e.subject, &e.summary, e.data.as_deref().unwrap_or("-"), &e.prev_hash] {
        text.push_str(&format!("{}:{part}|", part.len()));
    }
    sha256(text.as_bytes())
}

/// Reads and checks the whole log. Everything written afterwards builds on what is found here.
pub(crate) fn load(app: &mut App) -> ApiResult<()> {
    check(app).map(|_| ())
}

pub(crate) fn check(app: &mut App) -> ApiResult<AuditCheck> {
    let events = app.store.audit()?;
    let head: Option<Head> = app.load("state", "audit_head")?;
    let mut result = verify(&events);
    let last = events.last();
    if result.ok
        && let Some((seq, hash)) = head
        && last.is_none_or(|e| e.seq != seq || e.hash != hash)
    {
        result.ok = false;
        result.broken_at = Some(last.map_or(1, |e| e.seq + 1));
        result.message = format!("Entry {seq} was the newest one written, but the log now ends at entry {}. Entries were removed or replaced.", last.map_or(0, |e| e.seq));
    }
    app.chain = Chain {
        seq: last.map_or(0, |e| e.seq),
        hash: last.map_or(GENESIS.into(), |e| e.hash.clone()),
        entries: events.len() as u32,
        broken: (!result.ok).then(|| result.clone()),
    };
    Ok(result)
}

pub(crate) fn append(app: &mut App, ctx: &Ctx, kind: &str, subject: &str, summary: String, data: Option<String>) -> ApiResult<()> {
    let (seq, prev_hash) = (app.chain.seq.saturating_add(1), app.chain.hash.clone());
    let mut e = AuditEvent { seq, at: ctx.now, actor: ctx.actor, kind: kind.into(), subject: subject.into(), summary, data, prev_hash, hash: String::new() };
    e.hash = digest(&e);
    app.store.append_audit(&e)?;
    // A log that was cut short stays reported as broken: a new head must not cover up the loss.
    if app.chain.broken.is_none() {
        app.save("state", "audit_head", &(e.seq, &e.hash))?;
    }
    app.chain.seq = e.seq;
    app.chain.hash = e.hash;
    app.chain.entries += 1;
    Ok(())
}

pub(crate) fn verify(events: &[AuditEvent]) -> AuditCheck {
    let mut prev = GENESIS.to_string();
    for (i, e) in events.iter().enumerate() {
        if e.seq != i as u32 + 1 || e.prev_hash != prev || digest(e) != e.hash {
            return AuditCheck { ok: false, checked: i as u32, broken_at: Some(e.seq), message: format!("Entry {} does not fit the one before it. The log was changed after it was written.", e.seq) };
        }
        prev = e.hash.clone();
    }
    AuditCheck { ok: true, checked: events.len() as u32, broken_at: None, message: format!("All {} entries are intact.", events.len()) }
}

/// One page of the log, newest first. `total` counts every entry that matches, on any page.
pub(crate) fn page(app: &App, kind: Option<&str>, text: Option<&str>, before_seq: Option<u32>, limit: usize) -> ApiResult<AuditPage> {
    let events = app.store.audit()?;
    let mut kinds: Vec<String> = events.iter().map(|e| e.kind.clone()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let text = text.map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty());
    let kind = kind.map(str::trim).filter(|k| !k.is_empty());
    let hit = |e: &AuditEvent| {
        kind.is_none_or(|k| e.kind == k)
            && text.as_ref().is_none_or(|t| {
                [&e.kind, &e.subject, &e.summary].into_iter().chain(e.data.as_ref()).any(|field| field.to_lowercase().contains(t))
            })
    };
    let mut total = 0;
    let mut out = Vec::new();
    for e in events.into_iter().rev().filter(hit) {
        total += 1;
        if out.len() < limit && before_seq.is_none_or(|b| e.seq < b) {
            out.push(e);
        }
    }
    Ok(AuditPage { events: out, total, kinds })
}
