//! The calendar as a ledger: what was published first stays, and every later change is dated.
use crate::{title, value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use traddy_domain::*;

fn is_synthetic(p: Provenance) -> bool {
    p == Provenance::Synthetic
}

/// Same event, currency and time give the same id in every file. Invented events never share one with real ones.
pub fn event_id(name: &str, currency: &str, at: Ms, provenance: Provenance) -> String {
    let kind = if is_synthetic(provenance) { "synthetic" } else { "real" };
    let hash = sha256(format!("{}|{currency}|{at}|{kind}", title::key(name)).as_bytes());
    format!("news_{}", &hash[..20])
}

fn identity(e: &NewsEvent) -> String {
    event_id(&e.title, &e.currency, e.at, e.provenance)
}

fn differs(a: f64, b: f64) -> bool {
    (a - b).abs() > 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn latest(e: &NewsEvent, field: &str) -> Option<f64> {
    let base = match field {
        "actual" => e.actual,
        "forecast" => e.forecast,
        _ => e.previous,
    };
    e.revisions.iter().rev().find(|r| r.field == field).map_or(base, |r| r.after)
}

/// The forecast the market had in front of it: the last one known before the release.
pub fn forecast_at_release(e: &NewsEvent) -> Option<f64> {
    e.revisions.iter().rev().find(|r| r.field == "forecast" && r.at <= e.at).map_or(e.forecast, |r| r.after)
}

pub fn merge(ledger: &mut Vec<NewsEvent>, incoming: Vec<NewsEvent>, now: Ms) -> ImportSummary {
    let mut at: HashMap<String, usize> = ledger.iter().enumerate().map(|(i, e)| (identity(e), i)).collect();
    let mut sum = ImportSummary { imported: 0, duplicates: 0, skipped: 0, errors: vec![], notes: vec![] };
    let (mut revised, mut filled) = (0u32, 0u32);
    for new in incoming {
        let id = identity(&new);
        let Some(&i) = at.get(&id) else {
            at.insert(id, ledger.len());
            ledger.push(new);
            sum.imported += 1;
            continue;
        };
        let e = &mut ledger[i];
        let has_values = e.actual.is_some() || e.forecast.is_some() || e.previous.is_some();
        if !has_values {
            e.unit = new.unit.clone();
        }
        let mut changed = false;
        for (field, incoming) in [("actual", new.actual), ("forecast", new.forecast), ("previous", new.previous)] {
            let Some(v) = incoming.and_then(|v| value::convert(v, new.unit.as_deref(), e.unit.as_deref())) else {
                if incoming.is_some() {
                    sum.notes.push(format!("{} on {} now uses another unit; its {field} value was not taken.", e.title, iso_minute(e.at)));
                }
                continue;
            };
            match latest(e, field) {
                Some(old) if !differs(old, v) => {}
                Some(old) => {
                    e.revisions.push(NewsRevision { at: now, field: field.into(), before: Some(old), after: Some(v) });
                    revised += 1;
                    changed = true;
                }
                None => {
                    // Results appear at the release. A forecast that arrives later than the event did was not
                    // known until now, unless it is only a late import of something public before the release.
                    match field {
                        "actual" => e.actual = Some(v),
                        "forecast" => e.forecast = Some(v),
                        _ => e.previous = Some(v),
                    }
                    if field != "actual" {
                        e.revisions.push(NewsRevision { at: now.min(e.at), field: field.into(), before: None, after: Some(v) });
                    }
                    filled += 1;
                    changed = true;
                }
            }
        }
        // The stricter rating wins, so merging a second file can only widen the news windows.
        e.impact = e.impact.max(new.impact);
        e.provider_color = e.provider_color.take().or(new.provider_color);
        e.source_url = e.source_url.take().or(new.source_url);
        sum.duplicates += u32::from(!changed);
    }
    ledger.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    if revised > 0 {
        sum.notes.push(format!("{revised} values changed since they were first published. Both versions are kept."));
    }
    if filled > 0 {
        sum.notes.push(format!("{filled} missing values were filled in."));
    }
    sum
}

/// The event as somebody looking at `t` could have seen it.
pub fn as_known(e: &NewsEvent, t: Ms) -> NewsEvent {
    let mut e = e.clone();
    for r in e.revisions.iter().filter(|r| r.at > t && r.before.is_none()) {
        match r.field.as_str() {
            "forecast" => e.forecast = None,
            "previous" => e.previous = None,
            _ => {}
        }
    }
    e.revisions.retain(|r| r.at <= t);
    if e.at > t {
        e.actual = None;
        e.provider_color = None;
        e.surprise = Surprise::Unknown;
        e.surprise_z = None;
        e.revisions.retain(|r| r.field != "actual");
    }
    e
}

pub fn query(ledger: &[NewsEvent], f: &NewsFilter, as_of: Option<Ms>) -> NewsCalendar {
    // The clock may come from the session or from the request. The earlier one wins: neither may reveal more.
    let as_of = [as_of, f.as_of].into_iter().flatten().min();
    let text = f.text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_lowercase);
    let mut events: Vec<&NewsEvent> = ledger
        .iter()
        .filter(|e| f.from.is_none_or(|t| e.at >= t) && f.to.is_none_or(|t| e.at <= t))
        .filter(|e| f.min_impact.is_none_or(|i| e.impact >= i))
        .filter(|e| f.currencies.as_ref().is_none_or(|cs| cs.is_empty() || cs.iter().any(|c| c.eq_ignore_ascii_case(&e.currency))))
        .filter(|e| text.as_ref().is_none_or(|t| e.title.to_lowercase().contains(t)))
        .collect();
    events.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    let total = events.len() as u32;
    events.truncate(f.limit.map_or(usize::MAX, |n| n as usize));
    NewsCalendar {
        events: events.into_iter().map(|e| as_of.map_or_else(|| e.clone(), |t| as_known(e, t))).collect(),
        covers_from: ledger.iter().map(|e| e.at).min(),
        covers_to: ledger.iter().map(|e| e.at).max(),
        sources: ledger.iter().map(|e| e.source.clone()).collect::<BTreeSet<_>>().into_iter().collect(),
        total,
    }
}

pub fn names(ledger: &[NewsEvent]) -> Vec<EventName> {
    let mut by: BTreeMap<(String, &str), EventName> = BTreeMap::new();
    for e in ledger {
        let n = by.entry((title::key(&e.title), &e.currency)).or_insert_with(|| EventName {
            title: e.title.clone(),
            currency: e.currency.clone(),
            n: 0,
            impact: Impact::None,
        });
        n.n += 1;
        n.impact = n.impact.max(e.impact);
    }
    let mut out: Vec<EventName> = by.into_values().collect();
    out.sort_by(|a, b| b.n.cmp(&a.n).then_with(|| a.title.cmp(&b.title)));
    out
}

/// Currencies whose releases move the instrument. A currency pair has two; everything else its quote currency.
pub fn currencies(instrument: &Instrument) -> Vec<String> {
    const KNOWN: [&str; 9] = ["USD", "EUR", "JPY", "GBP", "CHF", "CAD", "AUD", "NZD", "CNY"];
    let mut out = vec![instrument.quote_ccy.to_uppercase()];
    let u = instrument.underlying.to_uppercase();
    if let (Some(a), Some(b)) = (u.get(..3), u.get(3..))
        && KNOWN.contains(&a)
        && KNOWN.contains(&b)
    {
        out = vec![a.into(), b.into()];
    }
    out
}

/// Releases marked "All" (summits, for example) concern everybody.
pub fn relevant(e: &NewsEvent, currencies: &[String]) -> bool {
    e.currency == "ALL" || currencies.contains(&e.currency)
}

pub fn index(ledger: &[NewsEvent], instrument: &Instrument) -> NewsIndex {
    let ccy = currencies(instrument);
    let refs: Vec<NewsRef> = ledger
        .iter()
        .filter(|e| relevant(e, &ccy))
        .map(|e| NewsRef { event_id: e.id.clone(), at: e.at, title: e.title.clone(), impact: e.impact, currency: e.currency.clone() })
        .collect();
    // Coverage ends with the last known release: after it, silence means "unknown", not "quiet".
    let covers = refs.iter().map(|r| r.at).min().zip(refs.iter().map(|r| r.at).max());
    NewsIndex::new(refs, covers)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn event(name: &str, at: Ms, actual: Option<f64>, forecast: Option<f64>) -> NewsEvent {
        NewsEvent {
            id: event_id(name, "USD", at, Provenance::Imported),
            at,
            currency: "USD".into(),
            title: name.into(),
            impact: Impact::High,
            actual,
            forecast,
            previous: None,
            unit: None,
            provider_color: None,
            surprise: Surprise::Unknown,
            surprise_z: None,
            is_speech: false,
            source: "t".into(),
            source_url: None,
            provenance: Provenance::Imported,
            revisions: vec![],
        }
    }

    pub fn instrument(id: &str, underlying: &str, quote: &str) -> Instrument {
        Instrument {
            id: id.into(),
            symbol: id.into(),
            name: id.into(),
            kind: InstrumentKind::Cfd,
            underlying: underlying.into(),
            quote_ccy: quote.into(),
            tick_size: 0.01,
            price_decimals: 2,
            qty_label: "lots".into(),
            qty_step: 0.01,
            min_qty: 0.01,
            max_qty: 10.0,
            tick_value_micros: 10_000,
            convert_by_price: false,
            commission_micros: 0,
            typical_spread_ticks: 10,
            hours: TradingHours { zone: Zone::NewYork, week_open_min: 1080, week_close_min: 1020, break_start_min: None, break_end_min: None },
            aliases: vec![],
            not_equivalent: vec![],
            verified_at: None,
            note: None,
        }
    }

    const ALL: NewsFilter = NewsFilter { from: None, to: None, currencies: None, min_impact: None, text: None, limit: None, as_of: None };

    #[test]
    fn a_changed_value_is_a_dated_revision_and_the_first_one_stays() {
        let mut l = vec![event("CPI m/m", 1000, Some(0.3), Some(0.2))];
        let s = merge(&mut l, vec![event("CPI MoM", 1000, Some(0.4), Some(0.2)), event("CPI m/m", 2000, None, None)], 5000);
        assert_eq!((s.imported, s.duplicates, l.len()), (1, 0, 2));
        assert_eq!(l[0].actual, Some(0.3));
        assert_eq!(l[0].revisions, [NewsRevision { at: 5000, field: "actual".into(), before: Some(0.3), after: Some(0.4) }]);
        // The same file again changes nothing; an empty value never erases one.
        let s = merge(&mut l, vec![event("CPI m/m", 1000, Some(0.4), None)], 6000);
        assert_eq!((s.duplicates, l[0].revisions.len()), (1, 1));
        merge(&mut l, vec![event("CPI m/m", 1000, Some(0.3), None)], 7000);
        assert_eq!((l[0].revisions[1].before, l[0].revisions[1].after), (Some(0.4), Some(0.3)));
    }

    #[test]
    fn units_are_reconciled_and_synthetic_never_meets_real() {
        let mut a = event("Claims", 1000, Some(950.0), None);
        a.unit = Some("K".into());
        let mut b = event("Claims", 1000, Some(0.95), None);
        b.unit = Some("M".into());
        let mut s = b.clone();
        s.provenance = Provenance::Synthetic;
        let mut pct = b.clone();
        pct.unit = Some("%".into());
        let mut l = vec![a];
        assert_eq!(merge(&mut l, vec![b], 5000).duplicates, 1);
        assert_eq!(merge(&mut l, vec![s], 5000).imported, 1);
        assert_eq!(merge(&mut l, vec![pct], 5000).notes.len(), 1);
        assert!(l.iter().all(|e| e.revisions.is_empty()));
    }

    #[test]
    fn as_of_hides_results_surprises_and_revisions_learned_later() {
        let mut e = event("CPI m/m", 1000, Some(0.3), None);
        e.surprise = Surprise::Better;
        e.surprise_z = Some(2.0);
        e.provider_color = Some("green".into());
        let mut l = vec![e];
        merge(&mut l, vec![event("CPI m/m", 1000, Some(0.4), Some(0.2))], 900);
        merge(&mut l, vec![event("CPI m/m", 1000, Some(0.5), None)], 3000);
        let at = |t| query(&l, &ALL, Some(t)).events.remove(0);
        let before = at(899);
        assert_eq!((before.actual, before.forecast, before.surprise, before.surprise_z, before.provider_color), (None, None, Surprise::Unknown, None, None));
        assert!(before.revisions.is_empty());
        assert_eq!((at(900).forecast, at(999).actual), (Some(0.2), None));
        assert!(at(999).revisions.iter().all(|r| r.field != "actual"), "a result must not leak through a revision");
        assert_eq!((at(1000).actual, at(1000).surprise), (Some(0.3), Surprise::Better));
        assert!(at(2999).revisions.iter().all(|r| r.after != Some(0.5)));
        assert!(at(3000).revisions.iter().any(|r| r.after == Some(0.5)));
        assert_eq!(query(&l, &ALL, None).events[0].revisions.len(), 3);
        // A clock in the filter works too, and can never show more than the session's own clock.
        let f = |t| NewsFilter { as_of: Some(t), ..ALL };
        assert_eq!(query(&l, &f(999), None).events[0].actual, None);
        assert_eq!(query(&l, &f(5000), Some(999)).events[0].actual, None);
        assert_eq!(query(&l, &f(999), Some(5000)).events[0].actual, None);
    }

    #[test]
    fn filters_limits_and_totals() {
        let mut l: Vec<_> = (1..=5).map(|i| event("PMI", i * 1000, None, None)).collect();
        l[1].impact = Impact::Low;
        l[2].currency = "EUR".into();
        let f = NewsFilter { from: Some(1000), to: Some(4000), currencies: Some(vec!["usd".into()]), min_impact: Some(Impact::Medium), text: Some("pm".into()), limit: Some(1), as_of: None };
        let c = query(&l, &f, None);
        assert_eq!((c.total, c.events.len(), c.events[0].at), (2, 1, 1000));
        assert_eq!((c.covers_from, c.covers_to), (Some(1000), Some(5000)));
        assert_eq!(query(&[], &ALL, Some(0)).covers_from, None);
        let n = names(&l);
        assert_eq!((n.len(), n[0].n, n[0].impact), (2, 4, Impact::High));
    }

    #[test]
    fn index_keeps_relevant_currencies_and_admits_what_it_does_not_cover() {
        let mut yen = event("BoJ", 2000, None, None);
        yen.currency = "JPY".into();
        let mut eur = event("ECB", 9000, None, None);
        eur.currency = "EUR".into();
        let l = vec![event("CPI", 1000, None, None), yen, eur];
        assert_eq!(index(&l, &instrument("XAUUSD", "gold", "USD")).events().len(), 1);
        let pair = index(&l, &instrument("USDJPY", "usdjpy", "JPY"));
        assert_eq!(pair.events().len(), 2);
        assert!(pair.covers(2000) && !pair.covers(2001));
        assert!(!index(&[], &instrument("US30", "us30", "USD")).covers(0));
    }
}
