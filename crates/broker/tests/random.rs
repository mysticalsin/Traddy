//! Thousands of random bars and orders. Whatever happens, these must hold.
mod common;
use common::*;
use std::collections::HashMap;
use traddy_broker::*;
use traddy_domain::*;

struct Run {
    broker: PaperBroker,
    config: BrokerConfig,
    trades: Vec<Trade>,
    bars: HashMap<Ms, Bar>,
}

/// Plays one seed. With `reload` the broker is saved to JSON and read back after every bar.
fn play(seed: u64, inst: &Instrument, bars: usize, reload: bool) -> Run {
    let mut r = Rng::new(seed);
    let config = BrokerConfig {
        spread_ticks: (r.below(2) == 0).then(|| r.below(30) as i64),
        slippage_ticks: r.below(4) as i64,
        latency_bars: r.below(4) as u32,
        volume_share: (r.below(2) == 0).then(|| r.f64() * 0.02),
        commission_factor: [0.0, 1.0, 1.37][r.below(3) as usize],
        ambiguous_bar: if r.below(2) == 0 { AmbiguousBar::StopFirst } else { AmbiguousBar::TargetFirst },
        seed,
    };
    let mut b = PaperBroker::new(inst.clone(), config.clone(), 10_000_000_000);
    let mut out = Run { broker: b.clone(), config: config.clone(), trades: vec![], bars: HashMap::new() };
    let (mut t, mut px) = (T0, 180_000i64);
    let mut accepted: HashMap<String, (Ms, u32)> = HashMap::new();
    for n in 0..bars {
        for k in 0..r.below(3) {
            let dir = if r.below(2) == 0 { 1 } else { -1 };
            let kind = [OrderType::Market, OrderType::Limit, OrderType::Stop][r.below(3) as usize];
            let base = if kind == OrderType::Market { px + if dir < 0 { 40 } else { 0 } } else { px + r.below(120) as i64 - 60 };
            let price = |x: i64| Some(inst.to_price(x));
            let req = OrderRequest {
                qty: inst.to_qty(1 + r.below(40) as i64),
                price: price(base),
                stop_loss: if r.below(5) > 0 { price(base - dir * (1 + r.below(100) as i64)) } else { None },
                take_profit: if r.below(3) > 0 { price(base + dir * (1 + r.below(150) as i64)) } else { None },
                expires_bars: (r.below(2) == 0).then(|| 1 + r.below(5) as u32),
                ..order(&format!("{n}-{k}"), if dir > 0 { Side::Buy } else { Side::Sell }, kind, None, None, None)
            };
            if let Ok((o, dup)) = b.submit(&req, t) {
                assert!(!dup);
                accepted.insert(o.id.clone(), (t, config.latency_bars.max(1)));
                let count = b.orders().len();
                assert!(b.submit(&req, t).unwrap().1 && b.orders().len() == count);
            }
        }
        if let Some(p) = b.positions().first().cloned() {
            match r.below(12) {
                0 => drop(b.close(&p.id, None, ExitReason::Manual, t)),
                1 => drop(b.close(&p.id, Some(inst.qty_step), ExitReason::Manual, t)),
                2 => drop(b.modify(&p.id, None, Some(inst.to_price(px - 50)), None, t)),
                3 => drop(b.modify(&p.id, None, None, Some(inst.to_price(px + 50)), t)),
                4 if r.below(10) == 0 => drop(b.flatten(ExitReason::KillSwitch, t)),
                _ => {}
            }
        }
        if let Some(o) = b.orders().iter().rev().find(|o| o.state.is_open()).map(|o| o.id.clone())
            && r.below(15) == 0
        {
            let _ = b.cancel(&o, t);
        }
        t += if r.below(50) == 0 { 63 * HOUR } else { MINUTE };
        // Gaps between bars and wide bars, so everything gets hit.
        let open = (px + r.below(41) as i64 - 20).max(1000);
        let close = (open + r.below(81) as i64 - 40).max(1000);
        let bar = Bar {
            t: t - MINUTE,
            o: open,
            c: close,
            h: open.max(close) + r.below(60) as i64,
            l: open.min(close) - r.below(60) as i64,
            v: r.below(40) as i64,
            s: r.below(25) as i32,
        };
        px = close;
        out.bars.insert(bar.t, bar);
        let known = b.fills().len();
        let ev = b.on_bar(&bar, Tf::M1);
        out.trades.extend(trades(&ev));
        for f in &b.fills()[known..] {
            check_fill(f, &bar, inst, &config);
            if let Some((created, wait)) = accepted.get(&f.order_id) {
                assert!(bar.t >= *created && f.at >= *created, "no fill before the order existed");
                let seen = out.bars.keys().filter(|x| **x >= *created).count();
                assert!(seen >= *wait as usize, "no fill before the latency is over");
            }
        }
        check_state(&b, &out.trades, inst);
        if reload {
            let text = serde_json::to_string(&b).unwrap();
            let back: PaperBroker = serde_json::from_str(&text).unwrap();
            assert_eq!(back, b);
            b = back;
        }
    }
    out.trades.extend(trades(&b.settle(ExitReason::SessionEnd)));
    assert!(b.positions().is_empty());
    check_state(&b, &out.trades, inst);
    out.broker = b;
    out
}

fn check_fill(f: &Fill, bar: &Bar, inst: &Instrument, c: &BrokerConfig) {
    let px = inst.to_ticks(f.price);
    let spread = c.spread_ticks.unwrap_or(if bar.s > 0 { bar.s as i64 } else { inst.typical_spread_ticks });
    assert_eq!(f.spread_ticks, spread);
    let buy = f.side == Side::Buy;
    let (lo, hi) = if buy { (bar.l + spread, bar.h + spread + c.slippage_ticks) } else { (bar.l - c.slippage_ticks, bar.h) };
    // Nobody ever gets a better price than the bar had. Only a limit may pay a worse one: its own price.
    let limit = f.slippage_ticks == 0 && (f.reason.contains("limit") || f.role == OrderRole::TakeProfit);
    if buy {
        assert!(px >= lo && (limit || px <= hi), "{f:?} {bar:?}");
    } else {
        assert!(px <= hi && (limit || px >= lo), "{f:?} {bar:?}");
    }
    assert!((bar.t..bar.t + MINUTE).contains(&f.at));
}

fn check_state(b: &PaperBroker, trades: &[Trade], inst: &Instrument) {
    let r = b.reconcile(0);
    assert!(r.ok && b.halted().is_none(), "{:?}", r.issues);
    assert_eq!(r.ledger_cash_micros, b.account().balance_micros);
    let steps = |q: f64| (q / inst.qty_step).round() as i64;
    let a = b.account();
    // Cash is the start plus what closed trades netted plus what open positions already booked.
    let booked: i64 = trades.iter().map(|t| t.net_micros).chain(b.positions().iter().map(|p| p.realized_micros)).sum();
    assert_eq!(a.balance_micros, a.starting_balance_micros + booked);
    assert_eq!(a.commissions_micros, b.fills().iter().map(|f| f.commission_micros).sum::<i64>());
    assert_eq!(a.equity_micros, a.balance_micros + a.unrealized_micros);
    assert!(a.peak_equity_micros >= a.equity_micros && a.drawdown_micros == a.peak_equity_micros - a.equity_micros);
    // In minus out is what is open.
    let net: i64 = b.fills().iter().map(|f| if f.role == OrderRole::Entry { steps(f.qty) } else { -steps(f.qty) }).sum();
    assert_eq!(net, b.positions().iter().map(|p| steps(p.qty)).sum::<i64>());
    for p in b.positions() {
        assert!(p.qty > 0.0 && p.mae_micros >= 0 && p.mfe_micros >= 0);
        for (role, price) in [(OrderRole::StopLoss, p.stop_loss), (OrderRole::TakeProfit, p.take_profit)] {
            let mut live = b.orders().iter().filter(|o| o.position_id.as_ref() == Some(&p.id) && o.role == role && o.state.is_open());
            match price {
                Some(x) => {
                    let o = live.next().expect("a protective order for every level");
                    assert_eq!((steps(o.qty) - steps(o.filled_qty), o.price), (steps(p.qty), Some(x)));
                }
                None => assert!(live.next().is_none()),
            }
        }
    }
    for o in b.orders() {
        assert!(o.filled_qty <= o.qty + 1e-9 && o.history.last().unwrap().state == o.state);
        if o.state.is_open() && o.role != OrderRole::Entry {
            assert!(b.positions().iter().any(|p| Some(&p.id) == o.position_id.as_ref()), "no protective order without a position");
        }
    }
}

#[test]
fn books_always_balance() {
    let (mut fills, mut partial, mut trailed) = (0, 0, 0);
    for seed in 0..60 {
        let inst = if seed % 2 == 0 { gold() } else { yen() };
        let run = play(seed, &inst, 150, false);
        fills += run.broker.fills().len();
        partial += run.broker.orders().iter().filter(|o| o.history.iter().any(|h| h.state == OrderState::Partial)).count();
        trailed += run.trades.iter().filter(|t| t.exit_reason == ExitReason::Trail).count();
        for t in &run.trades {
            assert_eq!(t.net_micros, t.gross_micros - t.commission_micros);
            assert!(t.exit_at >= t.entry_at);
            if let (Some(r), Some(mae), Some(mfe)) = (t.r, t.mae_r, t.mfe_r) {
                let gross = t.gross_micros as f64 / t.risk_micros.unwrap() as f64;
                assert!(r <= mfe + 1e-6 && gross >= -mae - 1e-6, "{t:?}");
            }
        }
        assert_eq!(run.config, *run.broker.config());
    }
    // The run must really exercise the engine.
    assert!(fills > 5_000 && partial > 200 && trailed > 5, "{fills} {partial} {trailed}");
}

#[test]
fn a_saved_session_continues_exactly() {
    for seed in 100..112 {
        let inst = if seed % 2 == 0 { gold() } else { yen() };
        let (a, b) = (play(seed, &inst, 120, false), play(seed, &inst, 120, true));
        assert_eq!(a.broker, b.broker);
        assert_eq!(a.trades, b.trades);
    }
}
