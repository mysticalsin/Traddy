//! Firm rules, signatures and funded accounts.
#[path = "memory_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};
use traddy_domain::*;

/// Fills in a firm page that ships without numbers.
fn filled(t: &mut T) -> Value {
    let mut p = t.ok("accounts.policies", json!({}))[0].clone();
    assert!(p["daily_loss_micros"].is_null() && p["verified_at"].is_null(), "nothing is guessed");
    p["program"] = json!("50K");
    p["account_size_micros"] = json!(50_000_000_000i64);
    p["daily_loss_micros"] = json!(1_000_000_000i64);
    p["max_loss_micros"] = json!(2_000_000_000i64);
    p["drawdown_kind"] = json!("static");
    p["profit_target_micros"] = json!(3_000_000_000i64);
    t.ok("accounts.save_policy", p)
}

fn account(policy: &Value) -> Value {
    json!({ "id": "", "alias": "Evaluation 1", "policy_id": policy["id"], "started_at": utc(2026, 5, 1, 0, 0), "starting_balance_micros": 50_000_000_000i64, "note": "" })
}

#[test]
fn every_change_makes_a_new_version_and_ends_the_signature() {
    let mut t = start(|_| ());
    let p = filled(&mut t);
    let v = p["version"].as_u64().unwrap();
    let id = p["id"].clone();
    assert!(t.no("accounts.sign_policy", json!({ "id": id, "name": "Ann", "confirmed": false })).starts_with("refused"));
    assert!(t.no("accounts.sign_policy", json!({ "id": id, "name": "  ", "confirmed": true })).starts_with("invalid"));
    let signed = t.ok("accounts.sign_policy", json!({ "id": id, "name": "Ann", "confirmed": true }));
    assert_eq!((&signed["verified_at"], &signed["verified_by"], signed["version"].as_u64()), (&json!(NOW), &json!("Ann"), Some(v)));

    // Saving the same thing again is not a change.
    let before = t.audit_count();
    assert_eq!(t.ok("accounts.save_policy", signed.clone()), signed);
    assert_eq!(t.audit_count(), before);

    let mut edit = signed.clone();
    edit["daily_loss_micros"] = json!(1_100_000_000i64);
    let saved = t.ok("accounts.save_policy", edit);
    assert_eq!((saved["version"].as_u64(), &saved["verified_at"], &saved["verified_by"]), (Some(v + 1), &Value::Null, &Value::Null));
    // A request cannot bring its own signature.
    let mut forged = saved.clone();
    forged["verified_at"] = json!(NOW);
    forged["verified_by"] = json!("Ann");
    assert_eq!(t.ok("accounts.save_policy", forged)["verified_at"], Value::Null);
    let log = t.ok("system.audit", json!({ "kind": "policy", "limit": 50 }));
    assert!(!log.to_string().contains("Ann"), "names stay out of the log");
    let versions: Vec<u64> = log["events"].as_array().unwrap().iter().filter_map(|e| serde_json::from_str::<Value>(e["data"].as_str()?).ok()?["version"].as_u64()).collect();
    assert!(versions.contains(&v) && versions.contains(&(v + 1)), "every version can be read again: {versions:?}");
}

#[test]
fn unusable_rules_are_refused() {
    let mut t = start(|_| ());
    let p = filled(&mut t);
    for (key, bad) in [("firm", json!(" ")), ("daily_loss_micros", json!(-5)), ("consistency_pct", json!(140.0)), ("reset_min", json!(1500)), ("stale_after_days", json!(0)), ("policy_url", json!("javascript:alert(1)"))] {
        let mut x = p.clone();
        x[key] = bad;
        assert!(t.no("accounts.save_policy", x).starts_with("invalid"), "{key}");
    }
    let mut x = p.clone();
    x["id"] = json!("nobody");
    assert!(t.no("accounts.save_policy", x).starts_with("not_found"));
    let blank = t.ok("accounts.policies", json!({})).as_array().unwrap().iter().find(|q| q["id"] != p["id"]).unwrap()["id"].clone();
    assert!(t.no("accounts.sign_policy", json!({ "id": blank, "name": "Ann", "confirmed": true })).contains("no numbers"));
    t.as_tool(|t| {
        assert!(t.no("accounts.save_policy", p.clone()).contains("needs a person"));
        assert!(t.no("accounts.sign_policy", json!({ "id": p["id"], "name": "Tool", "confirmed": true })).contains("needs a person"));
        t.ok("accounts.policies", json!({}));
    });
}

#[test]
fn nicknames_never_hold_an_account_number() {
    let mut t = start(|_| ());
    let p = filled(&mut t);
    for alias in ["12345678", "FTMO 1234-5678", "acc 12 34 56 78 90", "MT5_100200300"] {
        let mut a = account(&p);
        a["alias"] = json!(alias);
        assert!(t.no("accounts.save", a).contains("account number"), "{alias}");
    }
    let mut a = account(&p);
    a["note"] = json!("login 87654321");
    assert!(t.no("accounts.save", a).contains("account number"));
    let mut a = account(&p);
    a["note"] = json!("Bought on 2026-05-01 for 150");
    a["alias"] = json!("50K try 2026");
    let saved = t.ok("accounts.save", a);
    assert_eq!(saved["id"], "account-000001");
    let mut twin = account(&p);
    twin["alias"] = json!("50k TRY 2026");
    assert!(t.no("accounts.save", twin).contains("already called"));
}

#[test]
fn status_counts_only_the_accounts_own_trades() {
    let mut list = trades(6);
    for x in &mut list[..4] {
        x.account_id = Some("account-000001".into());
    }
    let mut t = start(with_trades(&list));
    let p = filled(&mut t);
    let a = t.ok("accounts.save", account(&p));
    let s = t.ok("accounts.status", json!({ "id": a["id"] }));
    // Two wins of 200 and two losses of 100.
    assert_eq!((s["trades"].as_u64(), s["balance_micros"].as_i64()), (Some(4), Some(50_200_000_000)));
    assert_eq!(s["policy_status"], "unverified");
    assert!(s["capabilities"].as_array().unwrap().iter().any(|c| c["allowed"] == false));

    assert!(t.no("accounts.delete_policy", json!({ "id": p["id"] })).contains("Evaluation 1"));
    t.ok("accounts.delete", json!({ "id": a["id"] }));
    assert_eq!(t.ok("journal.list", json!({}))["total"], 6, "the trades stay");
    t.ok("accounts.delete_policy", json!({ "id": p["id"] }));
    assert!(t.no("accounts.status", json!({ "id": a["id"] })).starts_with("not_found"));
}

#[test]
fn an_account_in_use_by_a_session_stays() {
    let mut s = replay("d", "XAUUSD", NOW);
    s.config.account_id = Some("account-000001".into());
    let mut t = start(|m| put(m, "sessions", &s.id, &s));
    let p = filled(&mut t);
    let a = t.ok("accounts.save", account(&p));
    assert!(t.no("accounts.delete", json!({ "id": a["id"] })).contains("Practice"));
}

#[test]
fn simulation_and_connections() {
    let mut t = start(with_trades(&trades(40)));
    let p = filled(&mut t);
    let ask = |runs: u32| json!({ "policy_id": p["id"], "runs": runs, "max_days": 60, "seed": 7 });
    let a = t.ok("accounts.simulate", ask(300));
    assert_eq!((a["runs"].as_u64(), a["source_trades"].as_u64()), (Some(300), Some(40)));
    assert_eq!(t.ok("accounts.simulate", ask(300)), a, "same seed, same answer");
    assert!(a["notes"][0].as_str().unwrap().contains("the journal"));
    assert!(t.no("accounts.simulate", ask(0)).starts_with("invalid"));
    let mut empty = start(|_| ());
    let p = filled(&mut empty);
    assert!(empty.no("accounts.simulate", json!({ "policy_id": p["id"], "runs": 10, "max_days": 10, "seed": 1 })).contains("journal has no trades"));
    let list = t.ok("accounts.adapters", json!({}));
    let orders: Vec<_> = list.as_array().unwrap().iter().filter(|a| a["status"] == "working" && a["capabilities"].to_string().contains("order")).collect();
    assert!(orders.iter().all(|a| a.to_string().to_lowercase().contains("simulat")), "only the simulator takes orders: {orders:?}");
}
