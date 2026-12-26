//! Everything in one text file, and back.
//!
//! The file is JSON a person can open. Its `content` is hashed byte for byte, so a file that was cut short or
//! edited is refused before anything is touched.
use crate::{App, Ctx, audit, base64, desk, seed, status};
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::fmt::Write;
use traddy_domain::*;

pub(crate) const FORMAT: u32 = 1;
const KIND: &str = "traddy-backup";

#[derive(serde::Deserialize)]
struct File<'a> {
    kind: String,
    format: u32,
    version: String,
    created_at: Ms,
    sha256: String,
    #[serde(borrow)]
    content: &'a RawValue,
}

#[derive(serde::Deserialize)]
struct Content<'a> {
    #[serde(borrow)]
    documents: BTreeMap<String, BTreeMap<String, &'a RawValue>>,
    blobs: BTreeMap<String, String>,
    audit: Vec<AuditEvent>,
}

fn quoted(s: &str) -> ApiResult<String> {
    serde_json::to_string(s).map_err(|e| ApiError::internal(format!("The backup could not be written: {e}.")))
}

/// Parts of `a.b.c` as numbers, so that 0.10.0 is newer than 0.9.0.
fn numbers(version: &str) -> Vec<u32> {
    version.split(['.', '-', '+']).map_while(|p| p.parse().ok()).collect()
}

pub(crate) fn create(app: &mut App, ctx: &Ctx) -> ApiResult<Backup> {
    let mut items = 0;
    let mut content = String::from("{\"documents\":{");
    for (i, collection) in app.store.collections()?.iter().enumerate() {
        let _ = write!(content, "{}{}:{{", if i > 0 { "," } else { "" }, quoted(collection)?);
        for (k, (id, json)) in app.store.list(collection)?.iter().enumerate() {
            let _ = write!(content, "{}{}:{json}", if k > 0 { "," } else { "" }, quoted(id)?);
            items += 1;
        }
        content.push('}');
    }
    content.push_str("},\"blobs\":{");
    for (i, key) in app.store.blob_keys()?.iter().enumerate() {
        let bytes = app.store.get_blob(key)?.unwrap_or_default();
        let _ = write!(content, "{}{}:\"{}\"", if i > 0 { "," } else { "" }, quoted(key)?, base64::encode(&bytes));
        items += 1;
    }
    let log = app.store.audit()?;
    items += log.len() as u32;
    let log = serde_json::to_string(&log).map_err(|e| ApiError::internal(format!("The backup could not be written: {e}.")))?;
    let _ = write!(content, "}},\"audit\":{log}}}");

    let hash = sha256(content.as_bytes());
    let json = format!(
        "{{\"kind\":\"{KIND}\",\"format\":{FORMAT},\"version\":\"{}\",\"created_at\":{},\"sha256\":\"{hash}\",\"content\":{content}}}",
        env!("CARGO_PKG_VERSION"),
        ctx.now
    );
    app.audit(ctx, "system", "backup", format!("A backup of {} was made.", status::plural(items as usize, "item")), Some(hash.clone()))?;
    Ok(Backup { format: FORMAT, created_at: ctx.now, json, items, sha256: hash })
}

/// Forgets everything that was worked out from the old data.
pub(crate) fn forget_everything(app: &mut App) {
    app.cache = Default::default();
    app.derived = Default::default();
    app.jobs.clear();
    app.desks = desk::Desks::default();
}

pub(crate) fn restore(app: &mut App, ctx: &Ctx, json: &str) -> ApiResult<RestoreResult> {
    let unreadable = |e: serde_json::Error| {
        ApiError::invalid(format!("This is not a complete Traddy backup: {e}.")).hint("Choose the file Traddy saved. Nothing was changed.")
    };
    let file: File = serde_json::from_str(json).map_err(unreadable)?;
    if file.kind != KIND {
        return Err(ApiError::invalid("This file is not a Traddy backup.").hint("Choose the file Traddy saved. Nothing was changed."));
    }
    if file.format > FORMAT || numbers(&file.version) > numbers(env!("CARGO_PKG_VERSION")) {
        return Err(ApiError::refused(format!("This backup was made by a newer version of Traddy ({}). This one is {}.", file.version, env!("CARGO_PKG_VERSION")))
            .hint("Update Traddy first, then restore it. Nothing was changed."));
    }
    if sha256(file.content.get().as_bytes()) != file.sha256 {
        return Err(ApiError::refused("The backup does not match its own checksum. It was damaged or edited.").hint("Use another copy. Nothing was changed."));
    }
    let content: Content = serde_json::from_str(file.content.get()).map_err(unreadable)?;

    let (old_entries, old_head) = (app.chain.entries, app.chain.head().to_string());
    let mut items = 0;
    app.store.erase()?;
    forget_everything(app);
    for (collection, documents) in &content.documents {
        for (id, json) in documents {
            app.store.put(collection, id, json.get())?;
            items += 1;
        }
    }
    for (key, text) in &content.blobs {
        let bytes = base64::decode(text).ok_or_else(|| ApiError::invalid(format!("The stored file \"{key}\" in this backup is damaged.")).hint("Nothing was changed."))?;
        app.store.put_blob(key, &bytes)?;
        items += 1;
    }
    for event in &content.audit {
        app.store.append_audit(event)?;
        items += 1;
    }
    let check = audit::check(app)?;
    // A backup from an older version may lack things this one needs.
    seed::seed(app, ctx)?;
    let when = iso_minute(file.created_at);
    app.audit(
        ctx,
        "system",
        "backup",
        format!("A backup made on {when} UTC was restored. It replaced everything, including a log of {}.", status::plural(old_entries as usize, "entry").replace("entrys", "entries")),
        Some(format!("backup {} replaced the log that ended with {old_head}", file.sha256)),
    )?;
    let mut notes = vec![format!("Everything now is as it was on {when} UTC, except for one new entry in the log about this restore.")];
    if !check.ok {
        notes.push(format!("The audit log inside the backup is damaged. {}", check.message));
    }
    notes.push("Experiments that were running start again by themselves when you open them.".into());
    Ok(RestoreResult { items, notes })
}
