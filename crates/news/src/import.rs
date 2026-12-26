//! Turns a calendar file into events. Every row that is left out is named with its line and the reason.
use crate::{csv, ledger, title, value, when};
use std::collections::HashMap;
use traddy_domain::*;

const MAX_ROWS: usize = 200_000;
/// A broken file can fail on every row; the first ones say what is wrong.
const MAX_ERRORS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Col {
    Date,
    Time,
    Currency,
    Event,
    Impact,
    Actual,
    Forecast,
    Previous,
    Color,
    Unit,
    Url,
}

fn column(header: &str) -> Option<Col> {
    let h: String = header.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    Some(match h.as_str() {
        "date" | "datetime" | "timestamp" | "dateutc" | "datetimeutc" | "releasedate" | "datum" | "fecha" | "data" => Col::Date,
        "time" | "timeutc" | "releasetime" | "zeit" | "heure" | "hora" | "ora" | "tijd" => Col::Time,
        "currency" | "ccy" | "cur" | "country" | "whrung" | "währung" | "devise" | "moneda" | "valuta" | "land" | "pays" => {
            Col::Currency
        }
        "event" | "title" | "name" | "indicator" | "release" | "ereignis" | "événement" | "evento" | "description" => Col::Event,
        "impact" | "importance" | "volatility" | "priority" | "wichtigkeit" | "importancia" => Col::Impact,
        "actual" | "aktuell" | "actuel" | "result" | "released" => Col::Actual,
        "forecast" | "consensus" | "expected" | "estimate" | "prognose" | "prévision" | "previsión" => Col::Forecast,
        "previous" | "prior" | "last" | "vorherig" | "précédent" | "anterior" => Col::Previous,
        "color" | "colour" | "actualcolor" | "actualcolour" | "resultcolor" | "farbe" | "couleur" => Col::Color,
        "unit" | "units" | "einheit" => Col::Unit,
        "url" | "link" | "sourceurl" => Col::Url,
        _ => return None,
    })
}

fn currency(cell: &str) -> Option<String> {
    let c = cell.trim().to_uppercase();
    let known = match c.as_str() {
        "US" | "USA" | "UNITED STATES" => "USD",
        "EU" | "EMU" | "EURO AREA" | "EUROZONE" | "EURO ZONE" | "EUROPEAN UNION" | "GERMANY" | "FRANCE" | "ITALY" | "SPAIN" => "EUR",
        "UK" | "GB" | "UNITED KINGDOM" => "GBP",
        "JP" | "JAPAN" => "JPY",
        "CH" | "SWITZERLAND" => "CHF",
        "CA" | "CANADA" => "CAD",
        "AU" | "AUSTRALIA" => "AUD",
        "NZ" | "NEW ZEALAND" => "NZD",
        "CN" | "CHINA" => "CNY",
        _ => &c,
    };
    (known.len() == 3 && known.bytes().all(|b| b.is_ascii_uppercase())).then(|| known.to_string())
}

fn impact(cell: &str) -> Option<Impact> {
    let c = cell.trim().to_lowercase();
    if !c.is_empty() && c.chars().all(|x| x == '*' || x == '\u{2605}') {
        return impact(&c.chars().count().to_string());
    }
    let word = c.split(|x: char| !x.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or("");
    Some(match word {
        "high" | "3" | "red" | "h" => Impact::High,
        "medium" | "moderate" | "med" | "2" | "orange" | "m" => Impact::Medium,
        "low" | "1" | "yellow" | "l" => Impact::Low,
        "none" | "0" | "non" | "holiday" | "gray" | "grey" => Impact::None,
        _ => return None,
    })
}

/// Rows that name a day but no moment. They cannot be placed on a chart or in a news window.
fn timeless(cell: &str) -> bool {
    let c = cell.trim().to_lowercase();
    ["all day", "allday", "tentative", "tbd", "tba", "day "].iter().any(|p| c.starts_with(p))
}

pub fn import(params: &NewsImportParams, now: Ms) -> ApiResult<(Vec<NewsEvent>, ImportSummary)> {
    let hint = "Use a CSV file with a header row such as: date, time, currency, event, impact, actual, forecast, previous.";
    if params.offset_min.is_some_and(|o| o.abs() > 14 * 60) {
        return Err(ApiError::invalid("The offset from UTC must be between -14 and +14 hours.")
            .hint("Give the offset in minutes, for example 120 for UTC+2."));
    }
    let rows = csv::parse(&params.content);
    if rows.is_empty() {
        return Err(ApiError::invalid("The calendar file is empty.").hint(hint));
    }
    if rows.len() > MAX_ROWS {
        return Err(ApiError::invalid(format!("The file has {} rows; the most I read at once is {MAX_ROWS}.", rows.len()))
            .hint("Split it into smaller files. Importing them one after another gives the same result."));
    }
    // Some exports put a title above the header, so the first rows are searched for it.
    let mut cols: HashMap<Col, usize> = HashMap::new();
    let header = rows.iter().take(10).position(|r| {
        cols.clear();
        for (i, c) in r.cells.iter().enumerate() {
            if let Some(col) = column(c) {
                cols.entry(col).or_insert(i);
            }
        }
        cols.contains_key(&Col::Date) && cols.contains_key(&Col::Event)
    });
    let Some(header) = header else {
        return Err(ApiError::invalid("I could not find a header row with a date column and an event column.").hint(hint));
    };
    if !cols.contains_key(&Col::Currency) {
        return Err(ApiError::invalid("The file has no currency or country column.")
            .hint("Add one, so releases can be matched to the instruments they concern."));
    }
    let body = &rows[header + 1..];
    let cell = |r: &csv::Row, c: Col| cols.get(&c).and_then(|i| r.cells.get(*i)).cloned().unwrap_or_default();
    let dates: Vec<String> = body.iter().map(|r| cell(r, Col::Date)).collect();
    let order = when::detect_order(dates.iter().map(String::as_str));

    let mut out: Vec<NewsEvent> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut sum = ImportSummary { imported: 0, duplicates: 0, skipped: 0, errors: vec![], notes: vec![] };
    let (mut errors_total, mut early, mut no_impact) = (0u32, 0u32, 0u32);
    let mut fail = |sum: &mut ImportSummary, line: u32, message: String| {
        errors_total += 1;
        if sum.errors.len() < MAX_ERRORS {
            sum.errors.push(RowError { line, message });
        }
    };
    // Weekly exports print the date and time once and leave them empty for the releases that follow.
    let mut above: (Option<when::Stamp>, bool) = (None, false);
    let mut carried = 0u32;

    for row in body {
        let (date, time) = (cell(row, Col::Date), cell(row, Col::Time));
        let stamp = if date.is_empty() { above.0.ok_or_else(|| "The row has no date.".to_string()) } else { when::parse_stamp(&date, order) };
        let mut stamp = match stamp {
            Ok(s) => s,
            Err(e) => {
                above = (None, false);
                sum.skipped += 1;
                fail(&mut sum, row.line, e);
                continue;
            }
        };
        if !date.is_empty() {
            above = (Some(stamp), false);
        }
        if timeless(&time) || (time.is_empty() && date.is_empty() && above.1) {
            above = (Some(when::Stamp { time: None, ..stamp }), true);
            sum.skipped += 1;
            fail(&mut sum, row.line, "The row has no release time (all day or tentative), so it was left out.".into());
            continue;
        }
        if !time.is_empty() {
            match when::parse_time(&time) {
                Ok((t, o)) => stamp = when::Stamp { time: Some(t), offset: o.or(stamp.offset), ..stamp },
                Err(e) => {
                    above = (Some(when::Stamp { time: None, ..stamp }), true);
                    sum.skipped += 1;
                    fail(&mut sum, row.line, e);
                    continue;
                }
            }
        } else if date.is_empty() {
            carried += 1;
        }
        above = (Some(stamp), false);
        let Some(tod) = stamp.time else {
            above.1 = true;
            sum.skipped += 1;
            fail(&mut sum, row.line, "The row has no release time, so it was left out.".into());
            continue;
        };
        let name: String = cell(row, Col::Event).split_whitespace().collect::<Vec<_>>().join(" ");
        if title::key(&name).is_empty() || name.chars().count() > 200 {
            sum.skipped += 1;
            fail(&mut sum, row.line, "The row has no usable event name.".into());
            continue;
        }
        let Some(ccy) = currency(&cell(row, Col::Currency)) else {
            sum.skipped += 1;
            fail(&mut sum, row.line, format!("\"{}\" is not a currency or country I know.", cell(row, Col::Currency).chars().take(40).collect::<String>()));
            continue;
        };
        let local = days_from_civil(stamp.date) * DAY + tod;
        // An offset written in the row wins, then the trader's fixed offset, then the zone's own rules.
        let at = match (stamp.offset, params.offset_min) {
            (Some(o), _) => local - o,
            (None, Some(m)) => local - m as i64 * MINUTE,
            (None, None) => params.zone.from_local(local),
        };

        let mut values = [None, None, None];
        for (slot, (col, what)) in
            values.iter_mut().zip([(Col::Actual, "actual"), (Col::Forecast, "forecast"), (Col::Previous, "previous")])
        {
            match value::parse(&cell(row, col)) {
                Ok(v) => *slot = v,
                Err(e) => fail(&mut sum, row.line, format!("The {what} value was left empty: {e}")),
            }
        }
        let given = Some(cell(row, Col::Unit)).filter(|u| !u.is_empty());
        let unit = values.iter().flatten().find_map(|v| v.unit.clone()).or(given);
        let mut numbers = [None; 3];
        for (n, v) in numbers.iter_mut().zip(&values) {
            let Some(v) = v else { continue };
            let bare_unit = v.unit.as_deref().or(if values.iter().flatten().all(|x| x.unit.is_none()) { unit.as_deref() } else { None });
            match value::convert(v.number, bare_unit, unit.as_deref()) {
                Some(x) => *n = Some(x),
                None => fail(&mut sum, row.line, "One value uses a different unit from the others and was left empty.".into()),
            }
        }
        let level = impact(&cell(row, Col::Impact)).unwrap_or_else(|| {
            no_impact += 1;
            Impact::None
        });
        let color = cell(row, Col::Color).to_lowercase();
        let provider_color = ["green", "red"].into_iter().find(|c| color.contains(c)).map(String::from);
        let url = Some(cell(row, Col::Url)).filter(|u| u.starts_with("https://") || u.starts_with("http://"));
        early += u32::from(numbers[0].is_some() && at > now);
        let event = NewsEvent {
            id: ledger::event_id(&name, &ccy, at, Provenance::Imported),
            at,
            currency: ccy,
            is_speech: title::is_speech(&name),
            title: name,
            impact: level,
            actual: numbers[0],
            forecast: numbers[1],
            previous: numbers[2],
            unit,
            provider_color,
            surprise: Surprise::Unknown,
            surprise_z: None,
            source: params.source.clone(),
            source_url: url.or_else(|| params.source_url.clone()),
            provenance: Provenance::Imported,
            revisions: vec![],
        };
        if let Some(first) = seen.get(&event.id) {
            sum.duplicates += 1;
            let f = &out[*first];
            if (f.actual, f.forecast, f.previous) != (event.actual, event.forecast, event.previous) {
                fail(&mut sum, row.line, format!("\"{}\" appears twice at the same time with different values. The first row was kept.", f.title));
            }
            continue;
        }
        seen.insert(event.id.clone(), out.len());
        out.push(event);
    }
    out.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    sum.imported = out.len() as u32;
    if carried > 0 {
        sum.notes.push(format!("{carried} rows without date and time took them from the row above, as weekly calendars are printed."));
    }
    if no_impact > 0 {
        sum.notes.push(format!("{no_impact} events have no impact rating I understand. They do not count as high impact, so news windows ignore them."));
    }
    if early > 0 {
        sum.notes.push(format!("{early} events already have a result but lie in the future. Check the time zone."));
    }
    if errors_total as usize > sum.errors.len() {
        sum.notes.push(format!("{errors_total} problems were found; the first {MAX_ERRORS} are listed."));
    }
    if out.is_empty() {
        let why = sum.errors.first().map_or("The file has a header and no rows.".to_string(), |e| format!("Line {}: {}", e.line, e.message));
        return Err(ApiError::invalid(format!("No event could be read. {why}"))
            .hint("Dates such as 2026-03-06 and times such as 08:30 always work."));
    }
    Ok((out, sum))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(content: &str, zone: Zone) -> NewsImportParams {
        NewsImportParams { content: content.into(), file_name: "c.csv".into(), source: "test".into(), source_url: None, zone, offset_min: None }
    }
    const NOW: Ms = 1_800_000_000_000;

    #[test]
    fn any_column_order_and_new_york_clock_across_daylight_saving() {
        let csv = "Impact,Previous,Event,Currency,Forecast,Actual,Time,Date,Colour\n\
                   High,0.2%,CPI m/m,USD,0.3%,0.4%,8:30am,\"Mar 6, 2026\",green\n\
                   High,0.4%,CPI y/y,United States,3.1%,3.2%,8:30am,\"Mar 9, 2026\",red\n";
        let (e, s) = import(&params(csv, Zone::NewYork), NOW).unwrap();
        assert_eq!((s.imported, s.skipped, s.errors.len()), (2, 0, 0));
        // The clocks change on 8 March: the same 08:30 is an hour earlier in UTC.
        assert_eq!(e[0].at, utc(2026, 3, 6, 13, 30));
        assert_eq!(e[1].at, utc(2026, 3, 9, 12, 30));
        assert_eq!((e[0].actual, e[0].forecast, e[0].previous, e[0].unit.as_deref()), (Some(0.4), Some(0.3), Some(0.2), Some("%")));
        assert_eq!(e[0].provider_color.as_deref(), Some("green"));
        assert_eq!(e[0].surprise, Surprise::Unknown, "a colour never becomes better or worse");
        assert_eq!(e[1].currency, "USD");
    }

    #[test]
    fn offsets_in_the_row_beat_the_fixed_offset_which_beats_the_zone() {
        let csv = "timestamp;name;ccy;importance;consensus\n2026-03-06T13:30:00Z;A one;USD;3;250K\n2026-03-06 15:30;B two;USD;***;1.1M\n";
        let mut p = params(csv, Zone::Tokyo);
        p.offset_min = Some(120);
        let (e, _) = import(&p, NOW).unwrap();
        assert!(e.iter().all(|e| e.at == utc(2026, 3, 6, 13, 30) && e.impact == Impact::High));
        p.offset_min = Some(100_000);
        assert!(import(&p, NOW).is_err());
    }

    #[test]
    fn rows_without_a_moment_or_a_value_are_named_with_their_line() {
        let csv = "date,time,currency,event,impact,actual,forecast\n\
                   2026-03-02,All Day,JPY,Holiday,Holiday,,\n\
                   2026-03-02,Tentative,USD,Budget,Low,,\n\
                   2026-03-02,,USD,No time,Low,,\n\
                   2026-02-30,08:30,USD,No such day,Low,,\n\
                   2026-03-03,08:30,USDX,Bad currency,Low,,\n\
                   2026-03-03,08:30,USD,Vote,Low,5-0-4,\n\
                   2026-03-03,08:30,USD,Mixed,Low,950K,1.02M\n\
                   2026-03-03,08:30,USD,Mixed,Low,950K,1.02M\n\
                   2026-03-03,08:30,USD,Mixed,Low,960K,1.02M\n";
        let (e, s) = import(&params(csv, Zone::Utc), NOW).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!((s.skipped, s.duplicates), (5, 2));
        let lines: Vec<u32> = s.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, [2, 3, 4, 5, 6, 7, 10]);
        let mixed = e.iter().find(|e| e.title == "Mixed").unwrap();
        assert_eq!((mixed.actual, mixed.forecast, mixed.unit.as_deref()), (Some(950.0), Some(1020.0), Some("K")));
        assert_eq!(e.iter().find(|e| e.title == "Vote").unwrap().actual, None);
    }

    #[test]
    fn blank_date_and_time_repeat_the_row_above_but_never_an_all_day_row() {
        let csv = "date,time,currency,event\n2026-03-02,08:30,USD,One\n,,USD,Two\n,10:00,USD,Three\n2026-03-03,All Day,USD,Four\n,,USD,Five\n";
        let (e, s) = import(&params(csv, Zone::Utc), NOW).unwrap();
        let got: Vec<_> = e.iter().map(|e| (e.title.as_str(), e.at)).collect();
        assert!(got.contains(&("Two", utc(2026, 3, 2, 8, 30))) && got.contains(&("Three", utc(2026, 3, 2, 10, 0))));
        assert_eq!((e.len(), s.skipped), (3, 2));
    }

    #[test]
    fn hostile_files_get_a_sentence() {
        let ambiguous = "date,time,currency,event\n03/04/2026,08:30,USD,X\n";
        for c in ["", "\n\n", "a,b\n1,2", "date,time,currency,event\n", "date,event\n2026-01-01,x", ambiguous, "\"", "date,event,currency\n\"2026-01-01"] {
            let e = import(&params(c, Zone::Utc), NOW).unwrap_err();
            assert!(e.hint.is_some() && e.message.ends_with('.'), "{c:?} {e}");
        }
    }

    #[test]
    fn results_from_the_future_are_pointed_out() {
        let csv = "date,time,currency,event,actual\n2026-03-02,08:30,USD,One,1\n";
        let (_, s) = import(&params(csv, Zone::Utc), utc(2026, 3, 1, 0, 0)).unwrap();
        assert!(s.notes.iter().any(|n| n.contains("time zone")));
    }
}
