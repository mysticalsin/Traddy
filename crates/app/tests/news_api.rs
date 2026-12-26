//! Calendar, studies and beliefs, spoken to the way the interface does.
#[path = "memory_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::json;
use traddy_domain::*;

fn csv(actual: &str) -> String {
    format!("date,time,currency,event,impact,actual,forecast,previous\n2026-03-06,13:30,USD,Non-Farm Payrolls,high,{actual},180K,150K\n2026-04-03,12:30,USD,Non-Farm Payrolls,high,210K,190K,200K\n2026-04-03,12:30,USD,Unemployment Rate,high,4.1%,4.2%,4.2%\n")
}

fn import(t: &mut T, content: &str, source: &str) -> serde_json::Value {
    t.ok("news.import", json!({ "content": content, "file_name": "c.csv", "source": source, "source_url": null, "zone": "utc", "offset_min": null }))
}

#[test]
fn a_second_import_adds_revisions_and_keeps_what_was_published_first() {
    let mut t = start(|_| ());
    let sum = import(&mut t, &csv("200K"), "My calendar");
    assert_eq!((&sum["imported"], &sum["duplicates"]), (&json!(3), &json!(0)));
    let again = import(&mut t, &csv("200K"), "My calendar");
    assert_eq!((&again["imported"], &again["duplicates"]), (&json!(0), &json!(3)));
    import(&mut t, &csv("170K"), "My calendar");
    let cal = t.ok("news.calendar", json!({ "text": "payrolls", "from": utc(2026, 3, 1, 0, 0), "to": utc(2026, 3, 31, 0, 0) }));
    let e = &cal["events"][0];
    assert_eq!((cal["total"].as_u64(), e["actual"].as_f64(), e["surprise"].as_str()), (Some(1), Some(200.0), Some("better")), "{e}");
    assert_eq!((e["revisions"][0]["before"].as_f64(), e["revisions"][0]["after"].as_f64()), (Some(200.0), Some(170.0)));
    assert_eq!(cal["sources"], json!(["My calendar"]));

    let names = t.ok("news.names", json!({}));
    assert_eq!((names[0]["title"].as_str(), names[0]["n"].as_u64()), (Some("Non-Farm Payrolls"), Some(2)));
    let filtered = t.ok("news.calendar", json!({ "currencies": ["JPY"] }));
    assert_eq!(filtered["total"], 0);
    assert_eq!(t.log().iter().filter(|l| l.starts_with("Imported a news calendar")).count(), 3);
}

#[test]
fn only_a_web_address_is_kept_as_the_source() {
    let mut t = start(|_| ());
    let file = |url: &str| json!({ "content": csv("200K"), "file_name": "c.csv", "source": "S", "source_url": url, "zone": "utc", "offset_min": null });
    let long = format!("https://example.com/{}", "a".repeat(2_000));
    for bad in ["javascript:alert(1)", " javascript:alert(1)", "data:text/html,x", "file:///etc/passwd", "//example.com", "example.com", &long] {
        assert!(t.no("news.import", file(bad)).contains("not a web address"), "{bad}");
    }
    assert_eq!(t.ok("news.calendar", json!({}))["total"], 0, "nothing of a refused file is stored");
    for (given, kept) in [(" ", json!(null)), (" https://example.com/calendar ", json!("https://example.com/calendar"))] {
        t.ok("news.import", file(given));
        assert_eq!(t.ok("news.calendar", json!({}))["events"][0]["source_url"], kept);
        t.ok("news.remove_source", json!({ "source": "S" }));
    }
}

#[test]
fn results_stay_hidden_until_they_were_published() {
    let mut t = start(|_| ());
    import(&mut t, &csv("200K"), "My calendar");
    t.ctx.now = utc(2026, 4, 1, 0, 0);
    let cal = t.ok("news.calendar", json!({}));
    let got: Vec<_> = cal["events"].as_array().unwrap().iter().map(|e| (e["at"].as_i64().unwrap(), e["actual"].as_f64())).collect();
    assert_eq!(got[0], (utc(2026, 3, 6, 13, 30), Some(200.0)));
    assert!(got[1..].iter().all(|x| x.1.is_none()), "{got:?}");
    assert_eq!(cal["events"][1]["surprise"], "unknown");
    let earlier = t.ok("news.calendar", json!({ "as_of": utc(2026, 3, 1, 0, 0) }));
    assert!(earlier["events"].as_array().unwrap().iter().all(|e| e["actual"].is_null()), "an earlier instant can be asked for");
    let later = t.ok("news.calendar", json!({ "as_of": utc(2027, 1, 1, 0, 0) }));
    assert_eq!(later["events"], cal["events"], "a later one shows no more");
    // The schedule itself is public in advance.
    assert_eq!(cal["total"], 3);
}

#[test]
fn a_running_replay_decides_what_the_calendar_may_tell() {
    let mut s = replay("d", "XAUUSD", utc(2026, 3, 6, 13, 29));
    // Trouble with its orders does not end a replay.
    for status in [SessionStatus::Active, SessionStatus::Halted] {
        s.status = status;
        let mut t = start(|m| {
            put(m, "sessions", &s.id, &s);
            put(m, "state", "active_session", &s.id);
        });
        import(&mut t, &csv("200K"), "My calendar");
        let cal = t.ok("news.calendar", json!({}));
        assert!(cal["events"].as_array().unwrap().iter().all(|e| e["actual"].is_null()), "{status:?} {cal}");
    }
    s.status = SessionStatus::Finished;
    let mut t = start(|m| {
        put(m, "sessions", &s.id, &s);
        put(m, "state", "active_session", &s.id);
    });
    import(&mut t, &csv("200K"), "My calendar");
    assert_eq!(t.ok("news.calendar", json!({}))["events"][0]["actual"], 200.0);
}

#[test]
fn an_agent_learns_no_result_that_any_unfinished_replay_hides() {
    let s = replay("d", "XAUUSD", utc(2026, 3, 6, 13, 29));
    let mut t = start(|m| put(m, "sessions", &s.id, &s));
    import(&mut t, &csv("200K"), "My calendar");
    // Another market is on the trader's screen, so the trader sees the calendar as it is.
    assert_eq!(t.ok("news.calendar", json!({}))["events"][0]["actual"], 200.0);
    let cal = t.as_tool(|t| t.ok("news.calendar", json!({ "as_of": utc(2026, 3, 20, 0, 0) })));
    assert!(cal["events"].as_array().unwrap().iter().all(|e| e["actual"].is_null()), "{cal}");
}

#[test]
fn a_source_can_be_taken_out_again() {
    let mut t = start(|_| ());
    import(&mut t, &csv("200K"), "One");
    import(&mut t, "date,time,currency,event,impact\n2026-05-01,12:00,EUR,CPI y/y,high\n", "Two");
    t.ok("news.remove_source", json!({ "source": "One" }));
    let cal = t.ok("news.calendar", json!({}));
    assert_eq!((cal["total"].as_u64(), &cal["sources"]), (Some(1), &json!(["Two"])));
    assert!(t.no("news.remove_source", json!({ "source": "One" })).starts_with("not_found"));
    assert!(t.no("news.import", json!({ "content": csv("1"), "file_name": "x", "source": " ", "zone": "utc" })).starts_with("invalid"));
    assert!(t.no("news.import", json!({ "content": "hello", "file_name": "x", "source": "x", "zone": "utc" })).contains("header"));
    t.as_tool(|t| {
        assert!(t.no("news.import", json!({ "content": csv("1"), "file_name": "x", "source": "x", "zone": "utc" })).contains("needs a person"));
        assert!(t.no("news.remove_source", json!({ "source": "Two" })).contains("needs a person"));
        t.ok("news.calendar", json!({}));
    });
}

const NOTES: &str = "## XAU/USD\nGood CPI news is bearish, bad CPI news is bullish.\n- CPI m/m: green bearish, red bullish\n- Unemployment Claims **\n\n## US30\n- CPI m/m: green bearish, red bullish\n";

#[test]
fn beliefs_belong_to_their_author() {
    let mut t = start(|_| ());
    let sum = t.ok("news.import_beliefs", json!({ "text": NOTES, "namespace": "Ann" }));
    let n = sum["imported"].as_u64().unwrap();
    assert!(n >= 3, "{sum}");
    let again = t.ok("news.import_beliefs", json!({ "text": NOTES, "namespace": "Ann" }));
    assert_eq!((&again["imported"], &again["duplicates"]), (&json!(0), &json!(n)));
    t.ok("news.import_beliefs", json!({ "text": NOTES, "namespace": "Ben" }));
    let all = t.ok("news.beliefs", json!({})).as_array().unwrap().len() as u64;
    assert_eq!(all, 2 * n);
    let dow = t.ok("news.beliefs", json!({ "instrument_id": "US30" }));
    assert!(dow.as_array().unwrap().iter().all(|b| b["instrument_id"] == "US30" && b["verdict"] == "not_tested"));
    assert_eq!(dow.as_array().unwrap().len(), 2);
    t.ok("news.remove_beliefs", json!({ "namespace": "Ann" }));
    assert!(t.ok("news.beliefs", json!({})).as_array().unwrap().iter().all(|b| b["namespace"] == "Ben"));
    assert!(t.no("news.remove_beliefs", json!({ "namespace": "Ann" })).starts_with("not_found"));
    let unread = t.ok("news.import_beliefs", json!({ "text": "just some words", "namespace": "Ann" }));
    assert_eq!((unread["imported"].as_u64(), unread["errors"][0]["line"].as_u64()), (Some(0), Some(1)));
}

#[test]
fn the_example_in_a_hint_can_be_read() {
    let mut t = start(|_| ());
    let said = t.no("news.import_beliefs", json!({ "text": " ", "namespace": "Ann" }));
    // Every second part between quotes is something to write.
    let example: Vec<&str> = said.split('"').skip(1).step_by(2).collect();
    let sum = t.ok("news.import_beliefs", json!({ "text": example.join("\n"), "namespace": "Ann" }));
    assert_eq!((&sum["imported"], &sum["skipped"]), (&json!(1), &json!(0)), "{example:?}: {sum}");
}

#[test]
fn a_study_measures_moves_and_respects_a_running_replay() {
    let mut t = start(|_| ());
    let sample = t.ok("system.load_sample", json!({}));
    let id = sample["datasets"][0]["id"].as_str().unwrap().to_string();
    let names = t.ok("news.names", json!({}));
    let name = names.as_array().unwrap().iter().find(|n| n["currency"] == "USD" && n["n"].as_u64() >= Some(8)).expect("a weekly release")["title"].as_str().unwrap().to_string();
    let all = t.ok("news.study", json!({ "event": name, "dataset_id": id }));
    let used = all["events_used"].as_u64().unwrap();
    assert!(used >= 4, "{}", all["caveats"]);
    assert_eq!(all["provenance"], "synthetic");
    assert!(all["caveats"].to_string().contains("synthetic"));
    // Same question, same answer, now from the kept wave times.
    assert_eq!(t.ok("news.study", json!({ "event": name, "dataset_id": id })), all);

    let (from, to) = (sample["datasets"][0]["from"].as_i64().unwrap(), sample["datasets"][0]["to"].as_i64().unwrap());
    let half = from + (to - from) / 2;
    let past = t.ok("news.study", json!({ "event": name, "dataset_id": id, "as_of": half }));
    assert!(past["events_used"].as_u64().unwrap() < used);
    assert!(past["samples"].as_array().unwrap().iter().all(|s| s["at"].as_i64().unwrap() <= half));
    assert!(t.no("news.study", json!({ "event": " ", "dataset_id": id })).starts_with("invalid"));
    assert!(t.no("news.study", json!({ "event": name, "dataset_id": "none" })).starts_with("not_found"));

    t.ok("session.create", json!({ "kind": "replay", "dataset_id": id, "start_at": half }));
    let hidden = t.ok("news.study", json!({ "event": name, "dataset_id": id }));
    assert_eq!(hidden["events_used"], past["events_used"], "a running replay hides what follows its clock");
}
