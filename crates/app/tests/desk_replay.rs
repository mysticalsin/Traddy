//! The same data, settings and actions always give the same desk.
#[path = "desk_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};

/// Whatever a trader could do, in a random order. Refused requests are part of it.
fn wild(t: &mut T, id: &str, seed: u64, steps: usize) -> (u32, u32) {
    let mut r = Rng::new(seed);
    let (mut done, mut seeks) = (0, 0);
    for n in 0..steps {
        t.ctx.now += 1_000 + r.below(5_000) as Ms;
        let v = t.get(id);
        let price = v.market.price.unwrap();
        let away = 1.0 + r.f64() * 6.0;
        let a = match r.below(20) {
            0..=8 => t.answer("session.step", json!({ "id": id, "bars": 1 + r.below(90), "stop_on": (["nothing", "proposal", "any_event"][r.below(3) as usize]) })),
            9..=11 => {
                let up = r.below(2) == 0;
                let sign = if up { 1.0 } else { -1.0 };
                let mut o = market(if up { "buy" } else { "sell" }, 0.1 * (1 + r.below(8)) as f64, price - sign * away, &format!("k{}", r.below(60)));
                match r.below(3) {
                    0 => {}
                    1 => (o["kind"], o["price"], o["stop_loss"]) = ("limit".into(), (price - sign).into(), (price - sign * (1.0 + away)).into()),
                    _ => (o["kind"], o["price"], o["stop_loss"], o["expires_bars"]) = ("stop".into(), (price + sign).into(), (price + sign - sign * away).into(), 30.into()),
                }
                if r.below(2) == 0 {
                    o["take_profit"] = (price + sign * (2.0 + 2.0 * away)).into();
                }
                t.answer("session.order", json!({ "id": id, "order": o }))
            }
            12 => {
                let target = v.orders.first().map_or("none".into(), |o| o.id.clone());
                t.answer("session.cancel", json!({ "id": id, "target_id": target }))
            }
            13 => {
                let target = v.positions.first().map_or("none".into(), |p| p.id.clone());
                t.answer("session.modify", json!({ "id": id, "target_id": target, "stop_loss": price - away, "take_profit": price + away }))
            }
            14 => {
                let target = v.positions.first().map_or("none".into(), |p| p.id.clone());
                t.answer("session.close", json!({ "id": id, "target_id": target, "qty": if r.below(2) == 0 { json!(0.1) } else { Value::Null } }))
            }
            15 => {
                let some = 1_000_000_000 * (1 + r.below(5));
                t.set_limits(json!({ "max_trade_loss_micros": some, "max_open_positions": 1 + r.below(4) }));
                continue;
            }
            16 => {
                let on = t.ok("system.status", json!({}))["kill"]["engaged"] == true;
                t.answer("system.kill", json!({ "engage": !on, "reason": "Trying it" }))
            }
            17 => {
                let to = v.meta.start_at.max(v.meta.clock - MINUTE * r.below(2_500) as Ms);
                seeks += 1;
                t.answer("session.seek", json!({ "id": id, "to": to }))
            }
            18 => match v.proposals.iter().find(|p| p.status == ProposalStatus::Pending) {
                Some(p) => t.answer("session.decide", json!({ "id": id, "proposal_id": p.id, "approve": r.below(4) > 0, "reason": null })),
                None => t.answer("session.step", json!({ "id": id, "bars": 1_500, "stop_on": "proposal" })),
            },
            _ if n % 5 == 0 => {
                // A card loses its approval and gets it back.
                let cards = t.ok("library.cards", json!({}));
                let c = &cards[r.below(cards.as_array().unwrap().len() as u64) as usize];
                t.answer("library.decide", json!({ "id": c["id"], "approve": c["status"] != "approved", "note": "Trying it." }))
            }
            _ => t.answer("session.flatten", json!({ "id": id })),
        };
        let word = a["error"]["code"].as_str().unwrap_or("");
        assert_ne!(word, "internal", "{a}");
        done += (a["ok"] == true) as u32;
    }
    (done, seeks)
}

#[test]
fn a_wild_session_can_be_proved_and_survives_a_restart() {
    for seed in [1, 2, 3, 4] {
        let (mut t, d) = ready(50);
        let id = t.session(&d, json!({ "auto_paper": seed % 2 == 0 })).meta.id;
        let (done, seeks) = wild(&mut t, &id, seed, 300);
        assert!(done > 150 && seeks > 3, "seed {seed}: {done} requests did something, {seeks} seeks");
        let p = t.prove(&id);
        assert!(p.actions > 30, "seed {seed}: {} actions", p.actions);
        let v = t.get(&id);
        assert!(v.reconciliation.ok, "{:?}", v.reconciliation);
        // The journal holds exactly the trades of the session.
        assert_eq!(t.ok("journal.list", json!({ "session_id": id }))["total"].as_u64().unwrap() as usize, t.stored("trades"));
        assert_eq!(t.stored("trades"), t.remembered());
        assert_eq!(t.stored("trades"), v.trades.len().max(t.stored("trades").min(200)));
        let mut t = t.restart();
        let again = t.get(&id);
        assert_eq!(serde_json::to_value(&again).unwrap(), serde_json::to_value(&v).unwrap(), "seed {seed}");
        t.prove(&id);
        assert_eq!(t.step(&id, 200).meta.bars_done, v.meta.bars_done + 200);
        t.prove(&id);
    }
}

#[test]
fn the_same_seed_and_actions_give_the_same_hash() {
    let run = || {
        let (mut t, d) = ready(45);
        let id = t.session(&d, json!({ "auto_paper": true })).meta.id;
        wild(&mut t, &id, 9, 120);
        t.get(&id).meta.state_hash
    };
    assert_eq!(run(), run());
}

#[test]
fn how_a_replay_is_cut_into_steps_does_not_matter() {
    // Each in its own installation, because trades of one session are remembered in the next.
    let run = |go: &dyn Fn(&mut T, &str) -> SessionView| {
        let (mut t, d) = ready(45);
        let id = t.session(&d, json!({ "auto_paper": true })).meta.id;
        go(&mut t, &id)
    };
    let far = run(&|t, id| t.step(id, 6_000));
    assert!(!far.trades.is_empty());
    let small = run(&|t, id| (0..60).map(|_| t.step(id, 100)).last().unwrap());
    let jump = run(&|t, id| t.view("session.seek", json!({ "id": id, "to": far.meta.clock })));
    assert_eq!((&small.meta.state_hash, &jump.meta.state_hash), (&far.meta.state_hash, &far.meta.state_hash));
}

#[test]
fn a_restart_in_the_middle_of_a_trade_changes_nothing() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    t.step(&id, 2_345);
    assert!(t.buy(&id, 0.3, "a").accepted);
    let v = t.step(&id, 7);
    assert!(!v.positions.is_empty() || !v.trades.is_empty());
    let mut other = t.restart();
    let w = other.get(&id);
    assert_eq!(serde_json::to_value(&w).unwrap(), serde_json::to_value(&v).unwrap());
    // Both go on alike.
    let w = other.step(&id, 700);
    other.prove(&id);
    let again = other.restart().get(&id);
    assert_eq!(again.meta.state_hash, w.meta.state_hash);
}

#[test]
fn going_back_removes_what_came_later() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    let early = t.step(&id, 100);
    t.step(&id, 1);
    t.buy(&id, 0.1, "a");
    t.step(&id, 5);
    t.ok("session.flatten", json!({ "id": id }));
    let v = t.step(&id, 4_000);
    assert_eq!((v.trades.len(), t.stored("trades")), (1, 1));
    let back = t.view("session.seek", json!({ "id": id, "to": early.meta.clock }));
    assert_eq!((back.meta.clock, back.meta.bars_done), (early.meta.clock, 100));
    assert!(back.trades.is_empty() && back.orders.is_empty() && back.fills.is_empty());
    assert_eq!((t.stored("trades"), t.remembered()), (0, 0));
    let e = &back.events[0];
    assert_eq!(e.title, "Moved back in time");
    assert!(e.detail.contains("1 trade"), "{}", e.detail);
    assert!(t.log().iter().any(|e| e.summary.starts_with("Moved a paper session back")));
    assert_eq!(back.account.balance_micros, early.account.balance_micros);
    t.prove(&id);
    // The key is free again, because its order never happened.
    assert!(!t.buy(&id, 0.1, "a").duplicate);
}

#[test]
fn changes_outside_the_session_are_part_of_its_log() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({ "auto_paper": true })).meta.id;
    let a = t.step(&id, 500);
    t.set_limits(json!({ "max_trades_per_day": 3 }));
    let v = t.get(&id);
    assert_ne!(v.meta.state_hash, a.meta.state_hash, "new limits are part of the state");
    t.ok("system.kill", json!({ "engage": true, "reason": null }));
    assert!(!t.get(&id).blockers.is_empty());
    let one_day = |t0: Ms| format!("date,time,currency,event,impact,actual,forecast,previous\n{},13:30,USD,Test release,high,,1,1\n", iso_date(civil_from_days(t0.div_euclid(DAY) + 1)));
    let file = one_day(v.meta.clock);
    let r = t.answer("news.import", json!({ "content": file, "file_name": "calendar.csv", "source": "Test", "source_url": null, "zone": "utc", "offset_min": null }));
    assert_eq!(r["ok"], true, "{r}");
    t.step(&id, 3_000);
    let mut i = t.ok("instruments.list", json!({})).as_array().unwrap().iter().find(|i| i["id"] == "XAUUSD").unwrap().clone();
    i["commission_micros"] = 9_000_000.into();
    t.ok("instruments.save", json!({ "instrument": i, "confirmed": true }));
    let v = t.get(&id);
    assert!(v.blockers.iter().any(|b| b.contains("Start a new session")), "{:?}", v.blockers);
    t.step(&id, 500);
    t.prove(&id);
    let hash = t.get(&id).meta.state_hash;
    let mut t = t.restart();
    assert_eq!(t.get(&id).meta.state_hash, hash);
}

#[test]
fn blind_and_strategy_sessions_can_be_proved_as_well() {
    let (mut t, d) = ready(50);
    let strategy = t.ok("strategy.list", json!({}))[0]["id"].clone();
    for (seed, config) in [(11, json!({ "blind": true, "auto_paper": true })), (12, json!({ "strategy_id": strategy, "auto_paper": true }))] {
        let id = t.session(&d, config).meta.id;
        wild(&mut t, &id, seed, 200);
        t.prove(&id);
        let v = t.get(&id);
        t = t.restart();
        assert_eq!(serde_json::to_value(t.get(&id)).unwrap(), serde_json::to_value(&v).unwrap());
    }
}

/// The clock of another session, or how far this one moved at once, must not show in its answers.
#[test]
fn a_view_depends_on_the_clock_and_not_on_the_way_there() {
    let (mut t, d) = ready(50);
    let silver = t.generate("XAGUSD", 8, 50);
    let config = json!({ "companions": [silver] });
    let id = t.session(&d, config.clone()).meta.id;
    let far = t.step(&id, 3_000);
    let of_silver = |v: &SessionView| v.market.correlations.iter().find(|c| c.instrument_id == "XAGUSD").cloned().expect("silver moves too");
    assert!(of_silver(&far).samples > 400, "a week of quarter hours: {}", of_silver(&far).samples);
    // The same place in small steps, with the other session standing further back.
    t.view("session.seek", json!({ "id": id, "to": far.meta.start_at }));
    let twin = t.session(&d, config).meta.id;
    for _ in 0..30 {
        t.step(&twin, 100);
    }
    assert_eq!(t.get(&twin).market, far.market);
    let mut t = t.restart();
    assert_eq!(t.get(&twin).market, far.market);
}

#[test]
fn a_funded_account_adds_its_rules_and_is_captured() {
    let (mut t, d) = ready(50);
    let mut p = t.ok("accounts.policies", json!({}))[0].clone();
    for (k, v) in [("account_size_micros", 100_000_000_000i64), ("profit_target_micros", 6_000_000_000), ("daily_loss_micros", 2_000_000_000), ("max_loss_micros", 4_000_000_000)] {
        p[k] = v.into();
    }
    (p["program"], p["max_qty"], p["drawdown_kind"], p["news_window_min"], p["overnight"]) = ("100K".into(), 2.0.into(), "static".into(), 0.into(), "allowed".into());
    let p = t.ok("accounts.save_policy", p);
    let a = t.ok("accounts.save", json!({ "id": "", "alias": "Evaluation", "policy_id": p["id"], "started_at": NOW, "starting_balance_micros": 100_000_000_000i64, "note": "" }));
    let id = t.session(&d, json!({ "account_id": a["id"] })).meta.id;
    // Rules nobody signed count as unknown, and unknown means no.
    let o = t.buy(&id, 0.1, "a");
    assert!(!o.accepted, "unsigned firm rules must block");
    let before = t.get(&id);
    assert!(!before.blockers.is_empty());
    t.ok("accounts.sign_policy", json!({ "id": p["id"], "name": "Tester", "confirmed": true }));
    let v = t.get(&id);
    assert_ne!(v.meta.state_hash, before.meta.state_hash);
    let firm = |v: &SessionView| v.blockers.iter().any(|b| b.contains("not confirmed or out of date"));
    assert!(firm(&before) && !firm(&v), "{:?} then {:?}", before.blockers, v.blockers);
    // The firm's limit is lower than the trader's own.
    let big = t.buy(&id, 3.0, "big");
    assert!(!big.accepted, "above the firm's largest size");
    t.buy(&id, 0.1, "b");
    t.step(&id, 400);
    // The signature grows old while the session is open.
    t.ctx.now += 400 * DAY;
    let late = t.get(&id);
    assert!(!late.blockers.is_empty(), "rules checked over a year ago are out of date");
    t.prove(&id);
    t = t.restart();
    assert_eq!(t.get(&id).meta.state_hash, late.meta.state_hash);
}
