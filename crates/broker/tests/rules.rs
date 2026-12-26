//! One test per rule, with numbers worked out by hand.
mod common;
use common::*;
use traddy_broker::*;
use traddy_domain::*;

const M: Tf = Tf::M1;

#[test]
fn gold_long_stopped_out_is_exactly_minus_one_r() {
    let mut b = broker(config(20, 2));
    let (o, dup) = b.submit(&market("a", Side::Buy, Some(1990.0), Some(2010.0)), T0).unwrap();
    assert!(!dup);
    assert_eq!(o.history.iter().map(|h| h.state).collect::<Vec<_>>(), [OrderState::Proposed, OrderState::Validated, OrderState::Accepted]);
    assert!(b.fills().is_empty());
    b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_050), M);
    // Bid 2000.00 + spread 0.20 + slippage 0.02.
    let p = b.positions()[0].clone();
    assert_eq!((p.avg_price, p.qty, p.opened_at), (2000.22, 0.1, T0));
    // To 1989.98 on 10 ounces is 102.40, plus 0.30 commission on each side.
    assert_eq!(p.risk_micros, Some(103_000_000));
    // Marked at the bid 2000.50: 0.28 on 10 ounces.
    assert_eq!((p.unrealized_micros, p.realized_micros), (2_800_000, -300_000));
    // Worst bid 1999.00, best 2001.00.
    assert_eq!((p.mae_micros, p.mfe_micros), (12_200_000, 7_800_000));
    let a = b.account();
    assert_eq!((a.balance_micros, a.equity_micros, a.trades_today), (9_999_700_000, 10_002_500_000, 1));
    // Mark 2000.50 down to 1989.98 on 10 ounces, plus one commission.
    assert_eq!(a.open_risk_micros, 105_200_000 + 300_000);
    assert_eq!(a.notional_micros, 20_005_000_000);
    let ev = b.on_bar(&bar(1, 199_500, 199_600, 198_950, 199_000), M);
    let t = &trades(&ev)[0];
    assert_eq!((t.exit_price, t.exit_reason, t.r), (1989.98, ExitReason::Stop, Some(-1.0)));
    assert_eq!((t.gross_micros, t.commission_micros, t.net_micros), (-102_400_000, 600_000, -103_000_000));
    assert_eq!((t.source, t.provenance, t.market_session), (TradeSource::Paper, Provenance::Paper, SessionName::London));
    // Nothing below the fill was experienced.
    assert_eq!(t.mae_r, Some(0.994175));
    assert_eq!(b.account().balance_micros, 9_897_000_000);
    assert!(b.positions().is_empty());
    let target = b.orders().iter().find(|o| o.role == OrderRole::TakeProfit).unwrap();
    assert_eq!(target.state, OrderState::Canceled);
}

#[test]
fn yen_short_reaches_its_target_and_converts_at_the_exit_price() {
    let mut b = PaperBroker::new(yen(), config(10, 1), 10_000_000_000);
    b.submit(&market("a", Side::Sell, Some(150.2), Some(149.5)), T0).unwrap();
    b.on_bar(&bar(0, 150_000, 150_050, 149_950, 150_000), M);
    assert_eq!(b.positions()[0].avg_price, 149.999);
    // Ask low is 149.500: touched, not through.
    assert!(trades(&b.on_bar(&bar(1, 149_900, 149_950, 149_490, 149_600), M)).is_empty());
    let t = trades(&b.on_bar(&bar(2, 149_600, 149_650, 149_489, 149_600), M)).remove(0);
    // 0.499 yen on 10,000 dollars is 4990 yen; at 149.500 that is 33.377926 dollars.
    assert_eq!((t.exit_price, t.net_micros, t.exit_reason), (149.5, 33_377_926, ExitReason::Target));
    assert_eq!(b.account().currency, "USD");
}

#[test]
fn spread_comes_from_config_then_bar_then_instrument() {
    for (fixed, own, want) in [(Some(5), 9, 2000.05), (None, 9, 2000.09), (None, 0, 2000.2)] {
        let mut b = broker(BrokerConfig { spread_ticks: fixed, slippage_ticks: 0, ..Default::default() });
        b.submit(&market("a", Side::Buy, None, None), T0).unwrap();
        b.on_bar(&Bar { s: own, ..bar(0, 200_000, 200_100, 199_900, 200_000) }, M);
        assert_eq!(b.fills()[0].price, want);
    }
}

#[test]
fn latency_and_bars_that_opened_before_the_order() {
    for (latency, bars) in [(0, 1), (1, 1), (2, 2), (3, 3)] {
        let mut b = broker(BrokerConfig { latency_bars: latency, ..config(0, 0) });
        b.on_bar(&bar(0, 200_000, 200_000, 200_000, 200_000), M);
        b.submit(&market("a", Side::Buy, None, None), T0 + MINUTE).unwrap();
        for n in 1..=bars {
            assert!(b.fills().is_empty(), "latency {latency}, bar {n}");
            b.on_bar(&bar(n, 200_000, 200_000, 200_000, 200_000), M);
        }
        assert_eq!(b.fills()[0].at, T0 + bars * MINUTE);
    }
    let mut b = broker(config(0, 0));
    b.submit(&market("a", Side::Buy, None, None), T0 + 1).unwrap();
    b.on_bar(&bar(0, 200_000, 200_000, 200_000, 200_000), M);
    assert!(b.fills().is_empty(), "a bar that was already open must not fill the order");
}

#[test]
fn limits_need_one_tick_through_and_never_improve() {
    let mut b = broker(config(10, 5));
    b.submit(&order("a", Side::Buy, OrderType::Limit, Some(1999.0), None, None), T0).unwrap();
    b.submit(&order("s", Side::Sell, OrderType::Limit, Some(2003.0), None, None), T0).unwrap();
    // Ask low 1999.00 and bid high 2003.00: touched only.
    b.on_bar(&bar(0, 200_000, 200_300, 199_890, 200_000), M);
    assert!(b.fills().is_empty());
    b.on_bar(&bar(1, 200_000, 200_301, 199_889, 200_000), M);
    assert_eq!(b.fills().iter().map(|f| (f.price, f.slippage_ticks)).collect::<Vec<_>>(), [(1999.0, 0), (2003.0, 0)]);
    // A gap through the limit still pays the limit.
    b.submit(&order("g", Side::Buy, OrderType::Limit, Some(1999.0), None, None), T0).unwrap();
    b.on_bar(&bar(2, 199_000, 199_100, 198_900, 199_000), M);
    assert_eq!(b.fills()[2].price, 1999.0);
}

#[test]
fn stop_entries_trigger_on_touch_and_pay_the_gap() {
    let mut b = broker(config(10, 5));
    b.submit(&order("a", Side::Buy, OrderType::Stop, Some(2001.0), None, None), T0).unwrap();
    b.submit(&order("s", Side::Sell, OrderType::Stop, Some(1999.0), None, None), T0).unwrap();
    // Ask high 2000.99, bid low 1999.01: neither touched.
    b.on_bar(&bar(0, 200_000, 200_089, 199_901, 200_000), M);
    assert!(b.fills().is_empty());
    b.on_bar(&bar(1, 200_000, 200_090, 199_900, 200_000), M);
    assert_eq!(b.fills().iter().map(|f| f.price).collect::<Vec<_>>(), [2001.05, 1998.95]);
    b.submit(&order("g", Side::Buy, OrderType::Stop, Some(2001.0), None, None), T0).unwrap();
    b.on_bar(&bar(2, 200_500, 200_600, 200_400, 200_500), M);
    assert_eq!(b.fills()[2].price, 2005.15);
}

#[test]
fn a_gap_beyond_the_stop_fills_at_the_open() {
    let mut b = broker(config(10, 5));
    b.submit(&market("a", Side::Sell, Some(2005.0), None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
    let t = trades(&b.on_bar(&bar(1, 201_000, 201_100, 200_900, 201_000), M)).remove(0);
    assert_eq!((t.exit_price, t.exit_at), (2010.15, T0 + MINUTE));
    assert!(t.r.unwrap() < -1.9);
}

#[test]
fn shorts_are_stopped_on_the_ask() {
    let mut b = broker(config(10, 0));
    b.submit(&market("a", Side::Sell, Some(2005.0), None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_489, 199_900, 200_000), M);
    assert_eq!(b.positions().len(), 1);
    // Bid high 2004.90 is ask 2005.00.
    assert_eq!(trades(&b.on_bar(&bar(1, 200_000, 200_490, 199_900, 200_000), M))[0].exit_price, 2005.0);
}

#[test]
fn one_bar_reaching_both_follows_the_setting_and_says_so() {
    for (rule, price) in [(AmbiguousBar::StopFirst, 1990.0), (AmbiguousBar::TargetFirst, 2010.0)] {
        let mut b = broker(BrokerConfig { ambiguous_bar: rule, ..config(0, 0) });
        b.submit(&market("a", Side::Buy, Some(1990.0), Some(2010.0)), T0).unwrap();
        b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
        let ev = b.on_bar(&bar(1, 200_000, 201_100, 198_900, 200_000), M);
        assert_eq!(trades(&ev)[0].exit_price, price);
        assert!(fills(&ev)[0].reason.contains("assumed first"), "{}", fills(&ev)[0].reason);
    }
    // Opening beyond the stop is not ambiguous.
    let mut b = broker(BrokerConfig { ambiguous_bar: AmbiguousBar::TargetFirst, ..config(0, 0) });
    b.submit(&market("a", Side::Buy, Some(1990.0), Some(2010.0)), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
    assert_eq!(trades(&b.on_bar(&bar(1, 198_500, 201_100, 198_400, 200_000), M))[0].exit_price, 1985.0);
}

#[test]
fn entry_bar_credits_targets_only_to_market_entries() {
    let wide = bar(0, 200_000, 201_500, 199_500, 200_200);
    let mut b = broker(config(0, 0));
    b.submit(&market("a", Side::Buy, Some(1990.0), Some(2010.0)), T0).unwrap();
    assert_eq!(trades(&b.on_bar(&wide, M))[0].exit_reason, ExitReason::Target);

    let mut b = broker(BrokerConfig { ambiguous_bar: AmbiguousBar::TargetFirst, ..config(0, 0) });
    b.submit(&market("a", Side::Buy, Some(1996.0), Some(2010.0)), T0).unwrap();
    assert_eq!(trades(&b.on_bar(&wide, M))[0].exit_reason, ExitReason::Stop, "the stop was touched, so no target");

    let mut b = broker(config(0, 0));
    b.submit(&order("l", Side::Buy, OrderType::Limit, Some(1998.0), Some(1990.0), Some(2010.0)), T0).unwrap();
    b.submit(&order("s", Side::Buy, OrderType::Stop, Some(2002.0), Some(1990.0), Some(2010.0)), T0).unwrap();
    assert!(trades(&b.on_bar(&wide, M)).is_empty());
    // The limit is only sure of the close; the touched stop entry certainly saw the way up, to its target.
    assert_eq!(b.positions()[0].mfe_micros, 40_000_000);
    assert_eq!(b.positions()[1].mfe_micros, 80_000_000);
    let mut b = broker(config(0, 0));
    b.submit(&order("l", Side::Buy, OrderType::Limit, Some(1998.0), Some(1996.0), None), T0).unwrap();
    let t = trades(&b.on_bar(&wide, M)).remove(0);
    assert_eq!((t.exit_price, t.mfe_r, t.r), (1996.0, Some(0.0), Some(-1.0)));
}

#[test]
fn volume_share_fills_in_parts_that_average() {
    let mut b = broker(BrokerConfig { volume_share: Some(0.01), ..config(0, 0) });
    let v = |n, o: i64, v| Bar { v, ..bar(n, o, o + 10, o - 10, o) };
    b.submit(&market("a", Side::Buy, Some(1990.0), None), T0).unwrap();
    b.on_bar(&v(0, 200_000, 4), M); // one hundredth of 4 lots: 4 steps
    assert_eq!((b.orders()[0].state, b.orders()[0].filled_qty), (OrderState::Partial, 0.04));
    b.on_bar(&v(1, 200_100, 0), M); // no volume data: no limit
    let p = &b.positions()[0];
    assert_eq!((b.orders()[0].state, p.qty, p.avg_price), (OrderState::Filled, 0.1, 2000.6));
    assert_eq!(b.positions().len(), 1);
    // The stop is hit but only 3 steps trade; the rest leaves at the next open.
    b.on_bar(&Bar { v: 3, ..bar(2, 199_500, 199_500, 198_900, 198_950) }, M);
    let stop = b.orders().iter().find(|o| o.role == OrderRole::StopLoss).unwrap();
    assert_eq!((stop.state, stop.qty, stop.filled_qty, b.positions()[0].qty), (OrderState::Partial, 0.1, 0.03, 0.07));
    let t = trades(&b.on_bar(&bar(3, 199_200, 199_300, 199_100, 199_200), M)).remove(0);
    // 3 at 1990 and 7 at 1992.
    assert_eq!((t.exit_price, t.qty, t.gross_micros), (1991.4, 0.1, -92_000_000));
}

#[test]
fn expiry_cancels_the_rest() {
    let mut b = broker(BrokerConfig { volume_share: Some(0.01), ..config(0, 0) });
    let req = OrderRequest { expires_bars: Some(2), ..market("a", Side::Buy, None, None) };
    b.submit(&req, T0).unwrap();
    for n in 0..4 {
        b.on_bar(&Bar { v: 2, ..bar(n, 200_000, 200_010, 199_990, 200_000) }, M);
    }
    assert_eq!((b.orders()[0].state, b.orders()[0].filled_qty, b.positions()[0].qty), (OrderState::Expired, 0.04, 0.04));
    assert_eq!(b.entry_counts(), (1, 1));
}

#[test]
fn the_same_key_never_makes_a_second_order() {
    let mut b = broker(config(0, 0));
    let first = b.submit(&market("a", Side::Buy, None, None), T0).unwrap().0;
    assert_eq!(b.submit(&market("a", Side::Buy, None, None), T0 + 5).unwrap(), (first.clone(), true));
    let (again, dup) = b.submit(&market("a", Side::Sell, None, None), T0 + 5).unwrap();
    assert!(dup && again.id == first.id && again.side == Side::Buy);
    assert!(again.note.unwrap().contains("already used"));
    assert_eq!(b.orders().len(), 1);
}

#[test]
fn bad_orders_are_refused_in_words_and_recorded() {
    let ok = market("k", Side::Buy, Some(1990.0), Some(2010.0));
    let limit = |p| OrderRequest { kind: OrderType::Limit, price: p, ..ok.clone() };
    let bad = [
        OrderRequest { qty: 0.0, ..ok.clone() },
        OrderRequest { qty: -0.1, ..ok.clone() },
        OrderRequest { qty: 0.015, ..ok.clone() },
        OrderRequest { qty: 100.01, ..ok.clone() },
        OrderRequest { qty: f64::NAN, ..ok.clone() },
        OrderRequest { qty: 1e300, ..ok.clone() },
        OrderRequest { stop_loss: Some(2001.0), ..ok.clone() },
        OrderRequest { take_profit: Some(1999.0), ..ok.clone() },
        OrderRequest { stop_loss: Some(1990.005), ..ok.clone() },
        OrderRequest { stop_loss: Some(-5.0), ..ok.clone() },
        OrderRequest { stop_loss: Some(f64::INFINITY), ..ok.clone() },
        OrderRequest { expires_bars: Some(0), ..ok.clone() },
        limit(None),
        limit(Some(0.0)),
        limit(Some(1980.0)),
        limit(Some(1e300)),
    ];
    let mut b = broker(config(20, 0));
    b.on_bar(&bar(0, 200_000, 200_000, 200_000, 200_000), M);
    assert!(b.submit(&OrderRequest { client_key: " ".into(), ..ok.clone() }, T0).is_err());
    for (i, req) in bad.iter().enumerate() {
        let e = b.submit(&OrderRequest { client_key: format!("k{i}"), ..req.clone() }, T0 + MINUTE).unwrap_err();
        assert!(e.message.ends_with('.') && e.hint.is_some(), "{e:?}");
        let o = b.orders().last().unwrap();
        assert_eq!((o.state, o.reject_reason.as_ref()), (OrderState::Rejected, Some(&e.message)));
    }
    b.on_bar(&bar(1, 200_000, 200_000, 200_000, 200_000), M);
    assert!(b.fills().is_empty());
    assert_eq!(b.entry_counts(), (0, 0));
    let mut broken = PaperBroker::new(Instrument { tick_size: 0.0, ..gold() }, config(0, 0), 1);
    assert!(broken.submit(&ok, T0).is_err());
    assert_eq!(broken.estimate_cost(1.0, 2000.0), 0);
}

#[test]
fn moving_a_stop_keeps_the_original_risk_and_leaves_a_trace() {
    let mut b = broker(config(0, 0));
    b.submit(&market("a", Side::Buy, Some(1990.0), None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
    let risk = b.positions()[0].risk_micros;
    b.modify("P1", None, Some(1980.0), None, T0 + MINUTE).unwrap();
    assert_eq!((b.positions()[0].risk_micros, b.positions()[0].stop_loss), (risk, Some(1980.0)));
    for role in [OrderRole::Entry, OrderRole::StopLoss] {
        let o = b.orders().iter().find(|o| o.role == role).unwrap();
        assert_eq!(o.history.last().unwrap().note, "Stop widened from 1990 to 1980.");
    }
    assert!(b.modify("P1", None, Some(2001.0), None, T0).is_err(), "a stop above the market closes at once");
    assert!(b.modify("P1", Some(1.0), None, None, T0).is_err());
    assert!(b.modify("P1", None, None, None, T0).is_err());
    assert!(b.modify("P9", None, Some(1.0), None, T0).is_err());
    assert!(b.modify("O999999999999999999999", None, Some(1.0), None, T0).is_err());
    b.modify("P1", None, None, Some(2020.0), T0).unwrap();
    assert!(b.orders().iter().any(|o| o.role == OrderRole::TakeProfit && o.qty == 0.1));
    let t = trades(&b.on_bar(&bar(1, 199_500, 199_500, 197_900, 198_000), M)).remove(0);
    // 20 dollars against a planned 10, with commission: 200.60 / 100.60.
    assert_eq!((t.exit_price, t.stop_loss, t.r), (1980.0, Some(1990.0), Some(-1.994036)));
}

#[test]
fn a_stop_moved_into_profit_exits_as_a_trail() {
    let mut b = broker(config(0, 0));
    b.submit(&market("a", Side::Sell, Some(2010.0), None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_100, 198_000, 198_000), M);
    let stop = b.orders().iter().find(|o| o.role == OrderRole::StopLoss).unwrap().id.clone();
    assert!(b.cancel(&stop, T0).is_err(), "protection cannot be cancelled");
    b.modify(&stop, Some(1985.0), None, None, T0).unwrap();
    let t = trades(&b.on_bar(&bar(1, 198_100, 198_600, 198_000, 198_500), M)).remove(0);
    assert_eq!((t.exit_reason, t.exit_price), (ExitReason::Trail, 1985.0));
}

#[test]
fn pending_orders_can_be_moved_and_cancelled() {
    let mut b = broker(config(0, 0));
    b.submit(&order("a", Side::Buy, OrderType::Limit, Some(1990.0), Some(1980.0), None), T0).unwrap();
    assert!(b.modify("O1", Some(1979.0), None, None, T0).is_err(), "the price would be below the stop");
    b.modify("O1", Some(1995.0), Some(1985.0), Some(2000.0), T0).unwrap();
    let o = &b.orders()[0];
    assert_eq!((o.price, o.stop_loss, o.take_profit), (Some(1995.0), Some(1985.0), Some(2000.0)));
    b.on_bar(&bar(0, 199_600, 199_700, 199_400, 199_600), M);
    assert_eq!(b.positions()[0].avg_price, 1995.0);
    assert!(b.cancel("O1", T0).is_err());
    b.submit(&order("b", Side::Buy, OrderType::Limit, Some(1990.0), None, None), T0).unwrap();
    let id = b.orders().last().unwrap().id.clone();
    assert_eq!(b.cancel(&id, T0).unwrap().state, OrderState::Canceled);
    assert!(b.cancel(&id, T0).is_err() && b.cancel("nope", T0).is_err());
    b.on_bar(&bar(1, 198_600, 198_700, 198_600, 198_600), M);
    assert_eq!(b.positions().len(), 1);
}

#[test]
fn closing_in_parts_reports_one_trade() {
    let mut b = broker(config(0, 0));
    b.submit(&market("a", Side::Buy, Some(1990.0), None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
    assert!(b.close("P1", Some(0.2), ExitReason::Manual, T0).is_err());
    assert!(b.close("P1", Some(f64::NAN), ExitReason::Manual, T0).is_err());
    b.close("P1", Some(0.04), ExitReason::Manual, T0).unwrap();
    let rest = b.close("P1", None, ExitReason::Manual, T0).unwrap();
    assert_eq!((rest.qty, b.close("P1", None, ExitReason::Manual, T0).unwrap().id), (0.06, rest.id.clone()));
    b.cancel(&rest.id, T0).unwrap();
    assert!(trades(&b.on_bar(&bar(1, 200_500, 200_500, 200_500, 200_500), M)).is_empty());
    let p = &b.positions()[0];
    // 4 ounces won 5 dollars each; commissions for 10 in and 4 out.
    assert_eq!((p.qty, p.realized_micros), (0.06, 20_000_000 - 420_000));
    let ev = b.settle(ExitReason::SessionEnd);
    let t = &trades(&ev)[0];
    assert_eq!((t.qty, t.exit_price, t.net_micros, t.exit_reason), (0.1, 2005.0, 49_400_000, ExitReason::SessionEnd));
    assert_eq!(b.account().equity_micros, b.account().balance_micros);
}

#[test]
fn flatten_and_settle_clear_everything() {
    let mut b = broker(config(10, 1));
    assert!(b.settle(ExitReason::SessionEnd).is_empty() && b.flatten(ExitReason::Manual, T0).is_empty());
    b.submit(&market("a", Side::Buy, None, None), T0).unwrap();
    b.submit(&market("b", Side::Sell, None, None), T0).unwrap();
    b.submit(&order("c", Side::Buy, OrderType::Limit, Some(1000.0), None, None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
    assert_eq!(b.flatten(ExitReason::KillSwitch, T0 + MINUTE).len(), 3);
    assert!(b.flatten(ExitReason::KillSwitch, T0 + MINUTE).is_empty(), "asking twice queues nothing new");
    let t = trades(&b.on_bar(&bar(1, 200_000, 200_100, 199_900, 200_000), M));
    assert_eq!(t.iter().map(|t| (t.exit_price, t.exit_reason, t.risk_micros, t.r)).collect::<Vec<_>>(),
        [(1999.99, ExitReason::KillSwitch, None, None), (2000.11, ExitReason::KillSwitch, None, None)]);
}

#[test]
fn a_difference_with_the_ledger_stops_new_orders_but_not_closing() {
    for (cash, steps) in [(5, 0), (0, 1), (0, -3), (0, -10)] {
        let mut b = broker(config(0, 0));
        b.submit(&market("a", Side::Buy, None, None), T0).unwrap();
        b.submit(&order("wait", Side::Buy, OrderType::Limit, Some(1000.0), None, None), T0).unwrap();
        b.on_bar(&bar(0, 200_000, 200_100, 199_900, 200_000), M);
        assert!(b.reconcile(T0).ok);
        b.corrupt_for_test(cash, steps);
        let r = b.reconcile(T0);
        assert!(!r.ok && !r.issues.is_empty());
        let e = b.submit(&market("b", Side::Buy, None, None), T0 + MINUTE).unwrap_err();
        assert_eq!(e.code, "refused");
        let ev = b.on_bar(&bar(1, 200_000, 200_100, 199_900, 200_000), M);
        assert_eq!(ev.iter().filter(|e| matches!(e, BrokerEvent::Halted(_))).count(), 1);
        assert_eq!(b.orders()[1].state, OrderState::Unknown);
        let ev = b.on_bar(&bar(2, 200_000, 200_100, 199_900, 200_000), M);
        assert!(!ev.iter().any(|e| matches!(e, BrokerEvent::Halted(_))), "said once");
        if steps > -10 {
            b.close("P1", None, ExitReason::Manual, T0 + 3 * MINUTE).unwrap();
            assert_eq!(trades(&b.on_bar(&bar(3, 200_000, 200_100, 199_900, 200_000), M)).len(), 1);
        }
        b.settle(ExitReason::SessionEnd);
        assert!(b.submit(&market("c", Side::Buy, None, None), T0 + 9 * MINUTE).is_err());
    }
    let mut b = broker(config(0, 0));
    b.corrupt_for_test(5, 0);
    assert!(b.submit(&market("a", Side::Buy, None, None), T0).is_err());
    b.corrupt_for_test(-5, 0);
    assert!(b.submit(&market("b", Side::Buy, None, None), T0).is_ok(), "agreeing again lifts the stop");
}

#[test]
fn the_day_resets_at_five_pm_new_york_in_winter_and_summer() {
    // 21:00 UTC in summer; 22:00 UTC in winter. The clocks change on 8 March 2026.
    for (from, roll) in [(utc(2026, 6, 15, 20, 0), utc(2026, 6, 15, 21, 0)), (utc(2026, 3, 6, 21, 0), utc(2026, 3, 6, 22, 0)), (utc(2026, 3, 9, 20, 0), utc(2026, 3, 9, 21, 0))] {
        let mut b = broker(config(100, 0));
        b.submit(&market("a", Side::Buy, None, None), from).unwrap();
        let at = |t| Bar { t, ..bar(0, 200_000, 200_000, 200_000, 200_000) };
        b.on_bar(&at(from), M);
        b.on_bar(&at(roll - MINUTE), M);
        assert_eq!((b.account().trades_today, b.account().day_pnl_micros), (1, -10_300_000));
        b.on_bar(&at(roll), M);
        assert_eq!((b.account().trades_today, b.account().day_pnl_micros), (0, 0));
        assert_eq!(b.account().drawdown_micros, 10_300_000);
    }
}

#[test]
fn broken_repeated_and_extreme_bars_are_ignored() {
    let mut b = broker(config(0, 0));
    b.on_bar(&bar(5, 200_000, 200_000, 200_000, 200_000), M);
    let before = b.clone();
    let good = bar(6, 200_000, 200_000, 200_000, 200_000);
    for bad in [
        bar(5, 1, 1, 1, 1),
        bar(4, 1, 1, 1, 1),
        Bar { h: 1, ..good },
        Bar { l: 0, ..good },
        Bar { h: i64::MAX, ..good },
        Bar { t: i64::MAX, ..good },
        Bar { t: i64::MIN, ..good },
    ] {
        assert!(b.on_bar(&bad, M).is_empty());
        assert_eq!(b, before);
    }
}

#[test]
fn estimated_cost_is_what_a_round_trip_costs() {
    let mut b = broker(config(20, 2));
    // (20 + 2 + 2) ticks on 10 ounces is 2.40, plus 0.60 commission.
    assert_eq!(b.estimate_cost(0.1, 2000.0), 3_000_000);
    assert_eq!((b.estimate_cost(f64::NAN, 2000.0), b.estimate_cost(0.1, f64::NAN), b.estimate_cost(-1.0, 2000.0)), (0, 0, 0));
    b.submit(&market("a", Side::Buy, None, None), T0).unwrap();
    b.on_bar(&bar(0, 200_000, 200_000, 200_000, 200_000), M);
    b.settle(ExitReason::SessionEnd);
    assert_eq!(b.account().balance_micros, 10_000_000_000 - 3_000_000);
}

#[test]
fn nonsense_settings_are_made_harmless() {
    let b = broker(BrokerConfig { spread_ticks: Some(-5), slippage_ticks: -9, volume_share: Some(f64::NAN), commission_factor: f64::NAN, ..Default::default() });
    let c = b.config();
    assert_eq!((c.spread_ticks, c.slippage_ticks, c.volume_share, c.commission_factor), (Some(0), 0, Some(0.0), 1.0));
}
