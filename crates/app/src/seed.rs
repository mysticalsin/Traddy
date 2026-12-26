//! What a new installation starts with: instruments to confirm, rule cards to approve and firm pages to fill in.
//! No limits, no approvals and no market data: the trader decides those.
use crate::{App, Ctx};
use traddy_domain::*;
use traddy_market::Dataset;

pub(crate) fn seed(app: &mut App, ctx: &Ctx) -> ApiResult<()> {
    for i in traddy_market::registry::built_in() {
        if app.store.get("instruments", &i.id)?.is_none() {
            app.save("instruments", &i.id, &i)?;
        }
    }
    for c in traddy_signals::SignalConfig::default_cards(ctx.now) {
        if app.store.get("cards", &c.id)?.is_none() {
            app.save("cards", &c.id, &c)?;
        }
    }
    let first: Option<Ms> = app.load("state", "first_opened")?;
    if first.is_none() {
        for p in traddy_risk::policy::starters(ctx.now) {
            app.save("policies", &p.id, &p)?;
        }
        for s in traddy_strategy::templates(ctx.now) {
            let s = traddy_strategy::seal(s, ctx.now);
            app.save("strategies", &s.id, &s)?;
            app.save("strategy_versions", &format!("{}@{}", s.id, s.version), &s)?;
        }
        app.save("state", "first_opened", &ctx.now)?;
        app.audit(ctx, "system", "traddy", "Traddy was opened for the first time.", None)?;
    }
    Ok(())
}

const SAMPLE: [&str; 5] = ["XAUUSD", "XAGUSD", "US30", "NAS100", "USDJPY"];
const SAMPLE_SEED: u64 = 20_260_818;
const SAMPLE_DAYS: u32 = 90;
/// Noon UTC on Monday 17 August 2026. Ninety trading days later is Friday 18 December, and both the European and
/// the American clock change fall in between.
const SAMPLE_START: Ms = 1_786_968_000_000;

/// Five synthetic markets over the same days, and a synthetic calendar for them. What is already there stays.
pub(crate) fn load_sample(app: &mut App, ctx: &Ctx) -> ApiResult<SampleLoaded> {
    let (mut datasets, mut made) = (Vec::new(), 0);
    for id in SAMPLE {
        let dataset_id = format!("sample-{}", id.to_lowercase());
        if let Some(meta) = app.load::<DatasetMeta>("datasets", &dataset_id)? {
            datasets.push(meta);
            continue;
        }
        let params = GenerateParams {
            instrument_id: id.into(),
            seed: SAMPLE_SEED,
            days: SAMPLE_DAYS,
            start: Some(SAMPLE_START),
            name: Some(format!("Sample {id}")),
        };
        let instrument = app.instrument(id)?;
        let dataset = Dataset::generate(&params, &instrument, &dataset_id, ctx.now)?;
        datasets.push(app.put_dataset(dataset)?.meta.clone());
        made += 1;
    }
    // The schedule reaches past both ends of the data, so the calendar also covers its first and last day.
    let from = datasets.iter().map(|d| d.from).min().unwrap_or(SAMPLE_START) - 14 * DAY;
    let to = datasets.iter().map(|d| d.to).max().unwrap_or(SAMPLE_START) + 14 * DAY;
    let mut ledger = app.news()?.as_ref().clone();
    let before: std::collections::HashMap<String, NewsEvent> = ledger.iter().map(|e| (e.id.clone(), e.clone())).collect();
    let summary = traddy_news::merge(&mut ledger, traddy_news::synthetic(from, to, SAMPLE_SEED), ctx.now);
    for e in ledger.iter().filter(|e| before.get(&e.id) != Some(*e)) {
        app.save("news", &e.id, e)?;
    }
    app.cache.news = None;
    let mut notes = vec!["These markets are generated. They are for learning the tools and prove nothing about a strategy.".to_string()];
    if made == 0 && summary.imported == 0 {
        notes.push("The sample markets were already loaded. Nothing was added.".into());
    } else {
        app.audit(ctx, "data", "sample", format!("Loaded {made} generated sample markets and {} invented calendar entries.", summary.imported), None)?;
    }
    Ok(SampleLoaded { datasets, events: summary.imported + summary.duplicates, notes })
}
