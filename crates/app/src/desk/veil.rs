//! Blind sessions: every answer has its times moved by whole weeks and its names replaced. It works on the
//! finished answer, so a field added later is covered as well.
use super::Session;
use crate::App;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use traddy_domain::*;

pub(crate) const HIDDEN: &str = "hidden";
const WEEK: Ms = 7 * DAY;
const RELEASE: &str = "Scheduled release";

/// Fields that hold instants of the simulated market.
const TIMES: [&str; 32] = [
    "t", "at", "created_at", "updated_at", "opened_at", "expires_at", "decided_at", "entry_at", "exit_at", "event_time", "ingested_at", "checked_at", "since", "started_at", "ends_at", "known_at",
    "outcome_known_at", "confirmed_at", "origin_t", "broken_swing_t", "indication_at", "extreme_t", "correction_t", "invalidated_at", "until", "observed_at", "as_of", "from", "to", "clock", "start_at",
    "reviewed_at",
];

/// Whole weeks to move times by, 1 to 10 years ahead. New York and London are on the same clock at the start, and in
/// most of the 12 weeks after it. Asking for more would leave a single answer for half of the year, and whoever has
/// seen one blind session end could then read the date of the next.
pub(crate) fn shift(id: &str, content: &str, start: Ms) -> Ms {
    let digest = sha256(format!("{id}|{content}").as_bytes());
    let seed = u64::from_str_radix(digest.get(..16).unwrap_or("0"), 16).unwrap_or(0);
    let clocks = |t: Ms| [Zone::NewYork.offset(t), Zone::London.offset(t)];
    let agree = |week: i64, by: i64| clocks(start + week * WEEK) == clocks(start + (week + by) * WEEK);
    let fit: Vec<i64> = (52..520).filter(|by| agree(0, *by) && (1..=12).filter(|w| agree(*w, *by)).count() >= 10).collect();
    let pick = Rng::new(seed).below(fit.len().max(1) as u64) as usize;
    fit.get(pick).copied().unwrap_or(52) * WEEK
}

pub(crate) fn companion(n: usize) -> String {
    format!("{HIDDEN}-{}", n + 1)
}

/// A blind session's summary.
pub(super) fn meta(mut m: SessionMeta, shift: Ms) -> SessionMeta {
    m.dataset_id = HIDDEN.into();
    m.instrument_id = HIDDEN.into();
    m.clock += shift;
    m.start_at += shift;
    m.end_at = None;
    m.bars_total = None;
    m.config.companions = (0..m.config.companions.len()).map(companion).collect();
    m
}

struct Word {
    from: String,
    to: String,
    any_case: bool,
}

pub(crate) struct Veil {
    shift: Ms,
    /// Longest first, so that a long name is not half replaced by a short one.
    words: Vec<Word>,
}

impl Veil {
    /// Changes nothing when the session is not blind.
    pub fn of(app: &App, s: &Session) -> Veil {
        let mut words = Vec::new();
        if !s.meta.veiled() {
            return Veil { shift: 0, words };
        }
        let mut add = |from: &str, to: &str, any_case: bool| {
            if from.chars().count() >= 2 {
                words.push(Word { from: from.into(), to: to.into(), any_case });
            }
        };
        let mut market = |app: &App, dataset: &str, instrument: Option<&Instrument>, to: &str| {
            add(dataset, to, false);
            let meta = app.load::<DatasetMeta>("datasets", dataset).ok().flatten();
            let loaded = meta.as_ref().and_then(|m| app.load::<Instrument>("instruments", &m.instrument_id).ok().flatten());
            if let Some(m) = &meta {
                add(&m.name, to, true);
                add(&m.source, to, true);
            }
            for i in instrument.into_iter().chain(loaded.as_ref()) {
                for n in [&i.id, &i.symbol, &i.name, &i.underlying] {
                    add(n, to, true);
                }
                i.aliases.iter().filter(|a| a.chars().count() >= 3).for_each(|a| add(a, to, true));
            }
        };
        market(app, &s.meta.dataset_id, Some(&s.core.setup.instrument), HIDDEN);
        for (n, c) in s.meta.config.companions.iter().enumerate() {
            market(app, c, None, &companion(n));
        }
        let mut titles: Vec<&str> = s.core.news.events().iter().map(|e| e.title.as_str()).collect();
        titles.sort_unstable();
        titles.dedup();
        titles.into_iter().for_each(|t| add(t, RELEASE, false));
        words.sort_by(|a, b| b.from.len().cmp(&a.from.len()).then_with(|| a.from.cmp(&b.from)));
        words.dedup_by(|a, b| a.from == b.from);
        Veil { shift: s.record.shift, words }
    }

    /// The answer with everything that identifies the market taken out.
    pub fn show<T: Serialize + DeserializeOwned>(&self, answer: T) -> ApiResult<T> {
        if self.shift == 0 {
            return Ok(answer);
        }
        let broken = |e: serde_json::Error| ApiError::internal(format!("The hidden market could not be shown: {e}."));
        let mut v = serde_json::to_value(answer).map_err(broken)?;
        // Real time says nothing about the market, and the instrument needs its numbers but not its names.
        let real = v.pointer("/meta/created_at").cloned();
        self.walk(&mut v);
        if let Some(m) = v.get_mut("meta") {
            m["end_at"] = Value::Null;
            m["bars_total"] = Value::Null;
            m["dataset_id"] = HIDDEN.into();
            m["instrument_id"] = HIDDEN.into();
            m["created_at"] = real.unwrap_or(Value::Null);
        }
        if let Some(i) = v.get_mut("instrument").filter(|i| i.get("tick_size").is_some()) {
            for k in ["id", "underlying"] {
                i[k] = HIDDEN.into();
            }
            i["symbol"] = "Hidden".into();
            i["name"] = "Hidden market".into();
            i["aliases"] = Value::Array(vec![]);
            i["not_equivalent"] = Value::Array(vec![]);
            i["note"] = Value::Null;
            i["verified_at"] = Value::Null;
        }
        serde_json::from_value(v).map_err(broken)
    }

    pub fn error(&self, e: ApiError) -> ApiError {
        ApiError { message: self.text(&e.message), hint: e.hint.map(|h| self.text(&h)), ..e }
    }

    fn walk(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.text(s),
            Value::Array(all) => all.iter_mut().for_each(|x| self.walk(x)),
            Value::Object(fields) => {
                if fields.contains_key("event_id") && fields.contains_key("impact") {
                    fields.insert("event_id".into(), HIDDEN.into());
                    fields.insert("title".into(), RELEASE.into());
                    fields.insert("currency".into(), "".into());
                }
                for (k, x) in fields.iter_mut() {
                    if TIMES.contains(&k.as_str()) {
                        match x {
                            Value::Number(_) => self.time(x),
                            Value::Array(all) => all.iter_mut().for_each(|t| self.time(t)),
                            _ => self.walk(x),
                        }
                    } else {
                        self.walk(x);
                    }
                }
            }
            _ => {}
        }
    }

    fn time(&self, v: &mut Value) {
        // Anything smaller is a count or a price, not an instant.
        if let Some(t) = v.as_i64().filter(|t| *t > 10_000_000_000) {
            *v = (t + self.shift).into();
        }
    }

    /// Replaces names, dates like 2026-03-09 13:30 and bare instants inside ids.
    pub fn text(&self, s: &str) -> String {
        let mut out = s.to_string();
        for w in &self.words {
            out = replace_word(&out, w);
        }
        self.dates(&out)
    }

    fn dates(&self, s: &str) -> String {
        let b = s.as_bytes();
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        while let Some(rest) = s.get(i..).filter(|r| !r.is_empty()) {
            let fresh = i == 0 || !b.get(i - 1).is_some_and(u8::is_ascii_digit);
            if fresh && let Some((t, len, minutes)) = date_at(rest) {
                let moved = t + self.shift;
                out += &if minutes { iso_minute(moved) } else { iso_date(civil_from_days(moved.div_euclid(DAY))) };
                i += len;
                continue;
            }
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if fresh && (12..=13).contains(&digits) && let Some(t) = rest.get(..digits).and_then(|d| d.parse::<i64>().ok()) {
                out += &(t + self.shift).to_string();
                i += digits;
                continue;
            }
            let Some(c) = rest.chars().next() else { break };
            out.push(c);
            i += c.len_utf8();
        }
        out
    }
}

/// A date at the start of the text: its instant, its length and whether a time of day follows.
fn date_at(s: &str) -> Option<(Ms, usize, bool)> {
    let number = |r: std::ops::Range<usize>| s.get(r).filter(|d| d.bytes().all(|c| c.is_ascii_digit())).and_then(|d| d.parse::<u32>().ok());
    let b = s.as_bytes();
    let (y, m, d) = (number(0..4)?, number(5..7)?, number(8..10)?);
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') || !(1..=12).contains(&m) || !(1..=31).contains(&d) || b.get(10).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let day = utc(y as i32, m, d, 0, 0);
    match (b.get(10), number(11..13), b.get(13), number(14..16)) {
        (Some(b' '), Some(hh), Some(b':'), Some(mm)) if hh < 24 && mm < 60 => Some((day + hh as Ms * HOUR + mm as Ms * MINUTE, 16, true)),
        _ => Some((day, 10, false)),
    }
}

/// Replaces whole words only, so that "gold" does not change "golden".
fn replace_word(s: &str, w: &Word) -> String {
    // Lower-casing ASCII keeps every position, which a full lower-casing would not.
    let (hay, needle) = if w.any_case { (s.to_ascii_lowercase(), w.from.to_ascii_lowercase()) } else { (s.to_string(), w.from.clone()) };
    if !hay.contains(&needle) {
        return s.into();
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let (mut out, mut from) = (String::with_capacity(s.len()), 0);
    for (at, _) in hay.match_indices(&needle) {
        let end = at + needle.len();
        if at < from || !edge(hay.get(..at).and_then(|x| x.chars().next_back())) || !edge(hay.get(end..).and_then(|x| x.chars().next())) {
            continue;
        }
        out += s.get(from..at).unwrap_or("");
        out += &w.to;
        from = end;
    }
    out + s.get(from..).unwrap_or("")
}
