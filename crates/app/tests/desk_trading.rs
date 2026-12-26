//! Orders and proposals on the paper desk, as a trader uses them.
#[path = "desk_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::json;

#[test]
fn a_proposal_becomes_a_trade_in_the_journal() {
    let (mut t, d) = ready(60);
    let s = t.session(&d, json!({}));
    let id = s.meta.id.clone();
    let (v, p) = t.until_proposal(&id);
    assert_eq!(v.paused_on.as_deref(), Some("A proposal needs your decision."));
    assert_eq!(p.created_at, v.meta.clock, "made at the close of the bar");
    assert!(p.risk.allowed && p.qty > 0.0 && p.est_cost_micros > 0 && p.reward_r >= 1.5);
    assert!(p.risk_micros <= v.account.equity_micros / 200, "half a percent at most");
    assert!(p.leg.is_some() && p.rules.iter().all(|r| r.contains('@')) && p.rules.len() >= 6, "{:?}", p.rules);
    let review = p.review.as_ref().unwrap();
    assert!(review.opinions.len() == 8 && review.commitments_ok);
    assert!(v.positions.is_empty() && v.orders.is_empty(), "nothing happens before a decision");

    let v = t.view("session.decide", json!({ "id": id, "proposal_id": p.id, "approve": true, "reason": null }));
    let done = v.proposals.iter().find(|x| x.id == p.id).unwrap();
    assert_eq!((done.status, done.decided_by.as_deref()), (ProposalStatus::Executed, Some("person")), "{:?}", done.reason);
    assert!(v.fills.is_empty(), "a fill can only come from the next bar");
    let v = t.step(&id, 1);
    assert_eq!(v.fills.len(), 1);
    assert!(v.fills[0].at >= p.created_at);
    assert_eq!(v.positions[0].proposal_id.as_deref().or(Some(&p.id)), Some(p.id.as_str()));

    let mut v = v;
    while v.trades.is_empty() {
        v = t.step(&id, 500);
    }
    let trade = v.trades[0].clone();
    assert_eq!(trade.source, TradeSource::Paper);
    assert_eq!(trade.direction, p.direction);
    let stored = t.ok("journal.get", json!({ "id": trade.id }));
    assert_eq!(stored["net_micros"], json!(trade.net_micros));
    assert_eq!(t.ok("journal.list", json!({ "session_id": id }))["total"], json!(v.trades.len()));
    // Its result can be recalled only from its exit on.
    let ask = |at: Ms| json!({ "query": "paper trade wave", "banks": ["paper_trades"], "as_of": at, "instrument_id": null, "market_session": null, "regime": null, "direction": null, "limit": 10 });
    let before = t.ok("memory.recall", ask(trade.exit_at - 1));
    assert!(before["hits"].as_array().unwrap().iter().all(|h| h["item"]["outcome_r"].is_null()), "{before}");
    let after = t.ok("memory.recall", ask(trade.exit_at));
    assert!(after["hits"].as_array().unwrap().iter().any(|h| !h["item"]["outcome_r"].is_null()), "{after}");
    t.prove(&id);
    assert!(t.log().iter().any(|e| e.kind == "proposal" && e.summary.starts_with("Approved a paper proposal.")));

    // A settled proposal cannot be decided again.
    t.no("session.decide", json!({ "id": id, "proposal_id": p.id, "approve": true, "reason": null }));
}

#[test]
fn nothing_passes_without_approvals_or_limits() {
    for (approved, limited, word) in [(false, true, "not approved"), (true, false, "limit"), (false, false, "not approved")] {
        let mut t = new();
        if approved {
            t.approve_all();
        }
        if limited {
            t.limits();
        }
        let d = t.generate("XAUUSD", 7, 45);
        for auto in [false, true] {
            let s = t.session(&d, json!({ "auto_paper": auto }));
            let id = s.meta.id.clone();
            assert_eq!(s.blockers.is_empty(), limited, "{:?}", s.blockers);
            let v = t.step(&id, 20_000);
            assert!(!v.proposals.is_empty(), "the wave engine found nothing in 45 days");
            for p in &v.proposals {
                assert_eq!(p.status, ProposalStatus::Blocked);
                assert!(p.reason.as_deref().unwrap_or("").to_lowercase().contains(word), "{:?}", p.reason);
            }
            assert!(v.fills.is_empty() && v.orders.is_empty());
            let p = v.proposals[0].id.clone();
            t.no("session.decide", json!({ "id": id, "proposal_id": p, "approve": true, "reason": "I want it" }));
            if !limited {
                let o = t.buy(&id, 0.1, "a");
                assert!(!o.accepted && o.order.is_none_or(|o| o.state == OrderState::Rejected));
                assert!(!o.risk.reasons.is_empty());
                assert!(t.step(&id, 10).fills.is_empty());
            }
        }
    }
}

#[test]
fn auto_paper_passes_the_same_gate_and_says_who_decided() {
    let (mut t, d) = ready(60);
    let s = t.session(&d, json!({ "auto_paper": true }));
    let id = s.meta.id.clone();
    let v = t.step(&id, 8_000);
    let executed: Vec<_> = v.proposals.iter().filter(|p| p.status == ProposalStatus::Executed).collect();
    assert!(!executed.is_empty(), "{:?}", v.proposals.iter().map(|p| (p.status, p.reason.clone())).collect::<Vec<_>>());
    assert!(executed.iter().all(|p| p.decided_by.as_deref() == Some("auto paper")));
    // With the switch on, new ones are blocked.
    t.ok("system.kill", json!({ "engage": true, "reason": null }));
    let since = v.meta.clock;
    let v = t.step(&id, 20_000);
    let last = &v.proposals[0];
    assert!(last.created_at > since, "no later proposal");
    assert_eq!(last.status, ProposalStatus::Blocked);
    assert!(last.reason.as_deref().unwrap().to_lowercase().contains("kill switch"), "{:?}", last.reason);
    t.prove(&id);
}

#[test]
fn approving_checks_everything_again() {
    let (mut t, d) = ready(60);
    let id = t.session(&d, json!({})).meta.id;
    let (_, p) = t.until_proposal(&id);
    // The world changes between the proposal and the decision.
    t.set_limits(json!({ "max_trade_loss_micros": 1_000_000 }));
    let v = t.view("session.decide", json!({ "id": id, "proposal_id": p.id, "approve": true, "reason": null }));
    let q = v.proposals.iter().find(|x| x.id == p.id).unwrap();
    assert_eq!(q.status, ProposalStatus::Blocked, "{:?}", q.reason);
    assert!(q.reason.is_some() && v.orders.is_empty());
    t.prove(&id);
}

#[test]
fn a_rejected_or_late_proposal_never_trades() {
    let (mut t, d) = ready(60);
    let id = t.session(&d, json!({})).meta.id;
    let (_, p) = t.until_proposal(&id);
    let v = t.view("session.decide", json!({ "id": id, "proposal_id": p.id, "approve": false, "reason": "Too close to resistance" }));
    let q = v.proposals.iter().find(|x| x.id == p.id).unwrap();
    assert_eq!((q.status, q.reason.as_deref()), (ProposalStatus::Rejected, Some("Too close to resistance")));
    let (_, p) = t.until_proposal(&id);
    let v = t.step(&id, 60);
    let q = v.proposals.iter().find(|x| x.id == p.id).unwrap();
    assert_eq!(q.status, ProposalStatus::Expired);
    t.no("session.decide", json!({ "id": id, "proposal_id": p.id, "approve": true, "reason": null }));
    assert!(v.fills.is_empty());
    t.prove(&id);
}

#[test]
fn an_order_sent_twice_exists_once() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    let a = t.buy(&id, 0.1, "same");
    assert!(a.accepted && !a.duplicate, "{}", a.message);
    let b = t.buy(&id, 0.1, "same");
    assert!(b.duplicate && b.accepted);
    assert_eq!(a.order.unwrap().id, b.order.unwrap().id);
    let v = t.step(&id, 1);
    assert_eq!((v.positions.len(), v.fills.len()), (1, 1));
    // Also after it has filled, and in another process.
    let mut t = t.restart();
    assert!(t.buy(&id, 5.0, "same").duplicate);
    let v = t.step(&id, 1);
    assert_eq!((v.positions.len(), v.positions[0].qty), (1, 0.1));
}

#[test]
fn a_key_that_reads_like_a_part_of_an_order_is_still_new() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    t.buy(&id, 0.1, "a");
    t.step(&id, 1);
    // The stop of that position is kept under this name. Nobody sent an order with it.
    let b = t.buy(&id, 0.1, "a:stop");
    assert!(b.accepted && !b.duplicate, "{}", b.message);
    assert_eq!(t.step(&id, 1).positions.len(), 2);
}

/// Bars at these prices, from Tuesday 10 March 2026, 01:00 UTC, without a spread.
fn hand_made(t: &mut T, prices: &[[f64; 4]]) -> String {
    let rows = prices.iter().enumerate().map(|(i, [o, h, l, c])| format!("2026-03-10T{:02}:{:02}:00Z,{o},{h},{l},{c},100,0\n", 1 + i / 4, i % 4 * 15));
    let content = "time,open,high,low,close,volume,spread\n".to_string() + &rows.collect::<String>();
    let d = t.ok("data.import", json!({ "name": "by hand", "instrument_id": "XAUUSD", "content": content, "file_name": "a.csv", "zone": "utc" }));
    d["meta"]["id"].as_str().unwrap().into()
}

/// No spread and no slippage, so that every sum can be checked by hand.
fn without_costs(commission: f64) -> serde_json::Value {
    json!({ "broker": { "spread_ticks": 0, "slippage_ticks": 0, "latency_bars": 1, "volume_share": null, "commission_factor": commission, "ambiguous_bar": "stop_first", "seed": 1 } })
}

fn resting(price: f64, stop: f64, key: &str) -> serde_json::Value {
    let mut o = market("buy", 1.0, stop, key);
    (o["kind"], o["price"]) = (json!("limit"), json!(price));
    o
}

/// One lot of gold loses 100 dollars per dollar, plus 7 dollars of commission.
#[test]
fn a_market_order_that_waits_is_counted_at_the_markets_price() {
    let mut t = new();
    t.set_limits(json!({ "max_trade_loss_micros": 6_000_000_000i64, "max_daily_loss_micros": 5_513_000_000i64 }));
    let d = hand_made(&mut t, &[[4000.0, 4000.5, 3999.5, 4000.0]; 60]);
    let id = t.session(&d, without_costs(1.0)).meta.id;
    t.ok("session.order", json!({ "id": id, "order": market("buy", 1.0, 3950.0, "a") }));
    // 5,007 can be lost on the first and 507 on this one. Its own price lies one dollar above the first one's stop.
    let b = t.ok("session.check", json!({ "id": id, "order": resting(3951.0, 3946.0, "b") }));
    let day = b["checks"].as_array().unwrap().iter().find(|c| c["id"] == "daily_loss").unwrap();
    assert_eq!((day["status"].as_str(), day["value"].as_f64()), (Some("fail"), Some(5514e6)), "{}", day["message"]);
}

#[test]
fn a_waiting_order_goes_when_a_jump_has_used_up_the_day() {
    let mut t = new();
    t.set_limits(json!({ "max_daily_loss_micros": 1_100_000_000 }));
    let mut bars = vec![[4000.0, 4000.5, 3999.5, 4000.0]; 60];
    bars.extend([[3980.0, 3980.5, 3979.5, 3980.0], [3980.0, 3980.5, 3974.0, 3976.0]]);
    let d = hand_made(&mut t, &bars);
    let id = t.session(&d, without_costs(0.0)).meta.id;
    for o in [market("buy", 1.0, 3995.0, "open"), resting(3975.0, 3970.0, "waits")] {
        let a = t.ok("session.order", json!({ "id": id, "order": o }));
        assert_eq!(a["accepted"], true, "{}", a["message"]);
        t.step(&id, 1);
    }
    // The price opens 20 dollars lower, far below the stop: 2,000 dollars instead of 500.
    let v = t.step(&id, 60);
    assert_eq!(v.trades.iter().map(|t| t.net_micros).collect::<Vec<_>>(), [-2_000_000_000]);
    let left = v.orders.iter().find(|o| o.client_key == "waits").unwrap();
    assert_eq!((left.state, v.positions.len()), (OrderState::Canceled, 0), "the day's limit of 1,100 was already broken");
    assert!(v.events.iter().any(|e| e.kind == "risk" && e.detail.contains("Today's loss")), "the reason is said");
    t.prove(&id);
}

#[test]
fn a_waiting_order_goes_when_the_peak_has_moved_away() {
    let mut t = new();
    t.set_limits(json!({ "max_drawdown_micros": 1_200_000_000 }));
    let mut bars = vec![[4000.0, 4000.5, 3999.5, 4000.0]; 60];
    bars.extend([[4000.0, 4010.0, 4000.0, 4010.0], [4010.0, 4010.0, 3996.0, 3996.0], [3996.0, 3996.0, 3989.0, 3989.0]]);
    let d = hand_made(&mut t, &bars);
    let id = t.session(&d, without_costs(0.0)).meta.id;
    for o in [market("buy", 1.0, 3995.0, "open"), resting(3990.0, 3985.0, "waits")] {
        let a = t.ok("session.order", json!({ "id": id, "order": o }));
        assert_eq!(a["accepted"], true, "{}", a["message"]);
        t.step(&id, 1);
    }
    // 1,000 dollars up on paper: from there both stops together lose 2,000 of the 1,200 allowed. No trade was closed.
    let mut v = t.get(&id);
    while v.market.price != Some(4010.0) {
        v = t.step(&id, 1);
    }
    assert_eq!((v.trades.len(), v.account.unrealized_micros), (0, 1_000_000_000));
    assert_eq!(v.orders.iter().find(|o| o.client_key == "waits").unwrap().state, OrderState::Canceled);
    assert!(v.events.iter().any(|e| e.kind == "risk" && e.detail.contains("The drawdown")), "the reason is said");
}

#[test]
fn the_kill_switch_reaches_a_waiting_order_however_old() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    let price = t.get(&id).market.price.unwrap();
    let low = (price - 1.0).floor();
    t.ok("session.order", json!({ "id": id, "order": resting(low, low - 40.0, "old") }));
    for i in 0..205 {
        let mut o = resting(low - 300.0, low - 301.0, &format!("n{i}"));
        o["qty"] = json!(0.01);
        let o = t.ok("session.order", json!({ "id": id, "order": o }));
        t.ok("session.cancel", json!({ "id": id, "target_id": o["order"]["id"], "qty": null }));
    }
    assert!(t.get(&id).orders.iter().any(|o| o.client_key == "old" && o.state.is_open()));
    t.ok("system.kill", json!({ "engage": true, "reason": "Enough." }));
    let v = t.step(&id, 1);
    assert!(!v.orders.iter().any(|o| o.state.is_open()), "nothing may wait while the kill switch is on");
}

#[test]
fn getting_out_always_works() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    t.buy(&id, 0.4, "a");
    let v = t.step(&id, 1);
    let position = v.positions[0].id.clone();
    // A resting order as well.
    let price = v.market.price.unwrap() - 20.0;
    let mut o = market("buy", 0.1, price - 5.0, "rest");
    o["kind"] = "limit".into();
    o["price"] = price.into();
    let rest: OrderOutcome = serde_json::from_value(t.ok("session.order", json!({ "id": id, "order": o }))).unwrap();
    assert!(rest.accepted, "{:?}", rest.risk.reasons);
    o["client_key"] = "other".into();
    let other = t.ok("session.order", json!({ "id": id, "order": o }))["order"]["id"].clone();
    let w = t.view("session.cancel", json!({ "id": id, "target_id": other }));
    assert_eq!(w.orders.iter().filter(|o| o.role == OrderRole::Entry && o.state.is_open()).count(), 1);
    t.ok("system.kill", json!({ "engage": true, "reason": "test" }));
    let refused = t.buy(&id, 0.1, "b");
    assert!(!refused.accepted && refused.risk.reasons.iter().any(|r| r.to_lowercase().contains("kill switch")), "{:?}", refused.risk.reasons);
    // Widening a stop adds risk, tightening it does not.
    let stop = v.positions[0].stop_loss.unwrap();
    t.no("session.modify", json!({ "id": id, "target_id": position, "stop_loss": stop - 30.0 }));
    t.ok("session.modify", json!({ "id": id, "target_id": position, "stop_loss": stop + 0.5 }));
    // The switch cancelled the waiting entry, because it would have opened risk later.
    let v = t.get(&id);
    let rest = rest.order.unwrap().id;
    assert_eq!(v.orders.iter().find(|o| o.id == rest).unwrap().state, OrderState::Canceled);
    assert!(v.events.iter().any(|e| e.kind == "risk" && e.ref_id.as_deref() == Some(rest.as_str())));
    t.ok("session.close", json!({ "id": id, "target_id": position, "qty": 0.1 }));
    let v = t.step(&id, 1);
    assert!((v.positions[0].qty - 0.3).abs() < 1e-9, "{}", v.positions[0].qty);
    t.ok("session.flatten", json!({ "id": id }));
    let v = t.step(&id, 1);
    assert!(v.positions.is_empty() && v.reconciliation.ok);
    assert_eq!(t.stored("trades"), v.trades.len());
    t.prove(&id);
}

#[test]
fn looking_changes_nothing() {
    let (mut t, d) = ready(45);
    let v = t.session(&d, json!({}));
    let id = v.meta.id.clone();
    t.get(&id);
    let before = t.dump();
    let price = v.market.price.unwrap();
    let r: RiskDecision = serde_json::from_value(t.ok("session.check", json!({ "id": id, "order": market("buy", 0.1, price - 5.0, "x") }))).unwrap();
    assert!(r.allowed, "{:?}", r.reasons);
    let z: SizeSuggestion = serde_json::from_value(t.ok("session.size", json!({ "id": id, "side": "buy", "entry": null, "stop_loss": price - 5.0, "risk_pct": 0.5 }))).unwrap();
    assert!(z.qty > 0.0 && z.risk_micros <= 500_000_000, "{z:?}");
    let e = t.no("session.size", json!({ "id": id, "side": "buy", "entry": null, "stop_loss": price + 5.0, "risk_pct": 0.5 }));
    assert!(e.message.contains("below"), "{}", e.message);
    t.ok("session.bars", json!({ "id": id, "tf": "M15" }));
    t.ok("session.overlays", json!({ "id": id, "tf": "M15", "from": 0 }));
    assert_eq!(before, t.dump());
    assert_eq!(t.get(&id).meta.state_hash, v.meta.state_hash);
}

#[test]
fn a_failed_request_changes_nothing() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    t.buy(&id, 0.1, "a");
    let hash = t.step(&id, 3).meta.state_hash;
    for (m, p) in [
        ("session.cancel", json!({ "id": id, "target_id": "nothing" })),
        ("session.close", json!({ "id": id, "target_id": "nothing" })),
        ("session.close", json!({ "id": id, "target_id": "nothing", "qty": -1.0 })),
        ("session.modify", json!({ "id": id, "target_id": "nothing", "stop_loss": 1.0 })),
        ("session.modify", json!({ "id": id, "target_id": "nothing" })),
        ("session.decide", json!({ "id": id, "proposal_id": "nothing", "approve": true })),
        ("session.step", json!({ "id": id, "bars": 0 })),
        ("session.step", json!({ "id": id, "bars": 20_001 })),
        ("session.get", json!({ "id": "nothing" })),
        ("session.bars", json!({ "id": id, "tf": "M15", "dataset_id": "other" })),
        ("session.order", json!({ "id": id, "order": market("buy", 0.1, 1.0, "proposal:x") })),
        ("session.create", json!({ "kind": "live", "dataset_id": d })),
        ("session.create", json!({ "kind": "replay", "dataset_id": "nothing" })),
        ("session.create", json!({ "kind": "replay", "dataset_id": d, "start_at": 5 })),
    ] {
        let e = t.no(m, p.clone());
        assert!(!e.message.is_empty(), "{m} {p}");
    }
    assert_eq!(t.get(&id).meta.state_hash, hash);
    t.prove(&id);
}

#[test]
fn finishing_settles_and_deleting_cleans_up() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    t.buy(&id, 0.1, "a");
    let v = t.step(&id, 2);
    let price = v.market.price.unwrap();
    let v = t.view("session.finish", json!({ "id": id }));
    assert_eq!(v.meta.status, SessionStatus::Finished);
    assert!(v.positions.is_empty());
    assert_eq!(v.trades.len(), 1);
    assert_eq!(v.trades[0].exit_reason, ExitReason::SessionEnd);
    assert!((v.trades[0].exit_price - price).abs() < 5.0);
    for (m, p) in [("session.step", json!({ "id": id, "bars": 1 })), ("session.flatten", json!({ "id": id })), ("session.finish", json!({ "id": id })), ("session.seek", json!({ "id": id, "to": 0 }))] {
        assert!(t.no(m, p).message.contains("finished"));
    }
    t.prove(&id);
    let mut t = t.restart();
    assert_eq!(t.get(&id).meta.state_hash, v.meta.state_hash);
    assert_eq!((t.stored("trades"), t.remembered()), (1, 1));
    t.ok("session.delete", json!({ "id": id }));
    for c in ["trades", "sessions", "session_logs", "session_inputs", "session_facts", "reviews"] {
        assert_eq!(t.stored(c), 0, "{c} is left behind");
    }
    assert_eq!((t.remembered(), t.ok("session.list", json!({}))), (0, json!([])));
}

#[test]
fn a_saved_strategy_makes_the_proposals() {
    let (mut t, d) = ready(60);
    let all = t.ok("strategy.list", json!({}));
    let mut made = 0;
    for s in all.as_array().unwrap() {
        let v = t.session(&d, json!({ "strategy_id": s["id"], "auto_paper": true }));
        let v = t.step(&v.meta.id, 20_000);
        made += v.proposals.len();
        for x in &v.proposals {
            assert!(x.status != ProposalStatus::Blocked || x.reason.is_some());
        }
        if !v.proposals.is_empty() {
            t.prove(&v.meta.id);
        }
    }
    assert!(made > 0, "no saved strategy gave a signal in 20,000 bars");
}

#[test]
fn no_entry_close_to_important_news() {
    let (mut t, d) = ready(45);
    t.set_limits(json!({ "news_blackout_min": 30 }));
    let v = t.session(&d, json!({}));
    let id = v.meta.id;
    // Away from the pause between two trading days.
    let at = t.step(&id, 300).meta.clock + 45 * MINUTE;
    let file = format!("date,time,currency,event,impact,actual,forecast,previous\n{},{},USD,Test release,high,,1,1\n", &iso_minute(at)[..10], &iso_minute(at)[11..16]);
    t.ok("news.import", json!({ "content": file, "file_name": "c.csv", "source": "Test", "source_url": null, "zone": "utc", "offset_min": null }));
    assert!(t.buy(&id, 0.1, "early").accepted);
    let v = t.step(&id, 20);
    assert!(v.blockers.iter().any(|b| b.to_lowercase().contains("news") || b.contains("release")), "{:?}", v.blockers);
    assert!(!t.buy(&id, 0.1, "close").accepted);
    // Leaving is allowed, and half an hour after the release so is entering.
    t.ok("session.flatten", json!({ "id": id }));
    let v = t.step(&id, 60);
    assert!(v.positions.is_empty() && v.blockers.is_empty(), "{:?}", v.blockers);
    t.prove(&id);
}

/// An account at a firm whose rules nobody has signed yet: first the rules, then the account.
fn at_a_firm(t: &mut T, daily_loss: i64) -> (serde_json::Value, serde_json::Value) {
    let mut p = t.ok("accounts.policies", json!({}))[0].clone();
    for (k, v) in [("daily_loss_micros", json!(daily_loss)), ("max_loss_micros", json!(10_000_000_000i64)), ("drawdown_kind", json!("static")), ("max_qty", json!(5.0)), ("news_window_min", json!(0)), ("stale_after_days", json!(30))] {
        p[k] = v;
    }
    let p = t.ok("accounts.save_policy", p);
    let a = t.ok("accounts.save", json!({ "id": "", "alias": "One", "policy_id": p["id"], "started_at": 1, "starting_balance_micros": 100_000_000_000i64, "note": "" }));
    (p, a)
}

#[test]
fn a_waiting_order_goes_when_a_jump_has_used_up_the_firms_day() {
    let mut t = new();
    t.limits();
    let mut bars = vec![[4000.0, 4000.5, 3999.5, 4000.0]; 60];
    bars.extend([[3980.0, 3980.5, 3979.5, 3980.0], [3980.0, 3980.5, 3974.0, 3976.0]]);
    let d = hand_made(&mut t, &bars);
    let (p, a) = at_a_firm(&mut t, 2_300_000_000);
    t.ok("accounts.sign_policy", json!({ "id": p["id"], "name": "Ann", "confirmed": true }));
    let mut c = without_costs(0.0);
    c["account_id"] = a["id"].clone();
    let id = t.session(&d, c).meta.id;
    for o in [market("buy", 1.0, 3995.0, "open"), resting(3975.0, 3970.0, "waits")] {
        let a = t.ok("session.order", json!({ "id": id, "order": o }));
        assert_eq!(a["accepted"], true, "{}", a["message"]);
        t.step(&id, 1);
    }
    // 2,000 of the firm's 2,300 dollars are gone, and the order that waits could lose 500 more.
    let v = t.step(&id, 60);
    assert_eq!((v.trades.len(), v.positions.len()), (1, 0));
    assert_eq!(v.orders.iter().find(|o| o.client_key == "waits").unwrap().state, OrderState::Canceled);
}

#[test]
fn a_firms_rules_that_grow_old_stop_a_session_that_is_open() {
    let (mut t, d) = ready(45);
    let (p, a) = at_a_firm(&mut t, 5_000_000_000);
    let id = t.session(&d, json!({ "account_id": a["id"] })).meta.id;
    let refused = |o: OrderOutcome| !o.accepted && o.risk.checks.iter().filter(|c| c.status != CheckStatus::Pass).all(|c| c.id == "policy") && o.risk.reasons[0].contains("not confirmed or out of date");
    assert!(refused(t.buy(&id, 0.1, "unsigned")));
    t.ok("accounts.sign_policy", json!({ "id": p["id"], "name": "Ann", "confirmed": true }));
    let o = t.buy(&id, 0.1, "signed");
    assert!(o.accepted, "{}", o.message);
    t.ctx.now += 31 * DAY;
    assert!(refused(t.buy(&id, 0.1, "old")), "nobody has looked at the firm's page for a month");
}
