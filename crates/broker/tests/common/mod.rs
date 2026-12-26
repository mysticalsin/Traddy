#![allow(dead_code)]
use traddy_broker::*;
use traddy_domain::*;

/// Monday 15 June 2026, 08:00 UTC.
pub const T0: Ms = 1_781_510_400_000;

fn instrument(id: &str) -> Instrument {
    Instrument {
        id: id.into(),
        symbol: id.into(),
        name: id.into(),
        kind: InstrumentKind::Cfd,
        underlying: id.to_lowercase(),
        quote_ccy: "USD".into(),
        tick_size: 0.01,
        price_decimals: 2,
        qty_label: "lots".into(),
        qty_step: 0.01,
        min_qty: 0.01,
        max_qty: 100.0,
        tick_value_micros: 10_000,
        convert_by_price: false,
        commission_micros: 30_000,
        typical_spread_ticks: 20,
        hours: TradingHours { zone: Zone::NewYork, week_open_min: 1080, week_close_min: 1020, break_start_min: Some(1020), break_end_min: Some(1080) },
        aliases: vec![],
        not_equivalent: vec![],
        verified_at: None,
        note: None,
    }
}

/// 0.01 lot is 1 ounce, so a tick of 0.01 is worth 0.01 dollar. Commission 3 dollars per lot and side.
pub fn gold() -> Instrument {
    instrument("XAUUSD")
}
/// 0.01 lot is 1000 dollars, so a tick of 0.001 is worth 1 yen.
pub fn yen() -> Instrument {
    Instrument {
        quote_ccy: "JPY".into(),
        tick_size: 0.001,
        price_decimals: 3,
        tick_value_micros: 1_000_000,
        convert_by_price: true,
        commission_micros: 0,
        typical_spread_ticks: 10,
        ..instrument("USDJPY")
    }
}
pub fn config(spread: i64, slip: i64) -> BrokerConfig {
    BrokerConfig { spread_ticks: Some(spread), slippage_ticks: slip, ..BrokerConfig::default() }
}
/// 10,000 dollars.
pub fn broker(c: BrokerConfig) -> PaperBroker {
    PaperBroker::new(gold(), c, 10_000_000_000)
}
pub fn bar(n: i64, o: i64, h: i64, l: i64, c: i64) -> Bar {
    Bar { t: T0 + n * MINUTE, o, h, l, c, v: 0, s: 0 }
}
pub fn order(key: &str, side: Side, kind: OrderType, price: Option<f64>, stop: Option<f64>, target: Option<f64>) -> OrderRequest {
    OrderRequest {
        client_key: key.into(),
        side,
        kind,
        qty: 0.1,
        price,
        stop_loss: stop,
        take_profit: target,
        expires_bars: None,
        setup: None,
        note: None,
        proposal_id: None,
    }
}
pub fn market(key: &str, side: Side, stop: Option<f64>, target: Option<f64>) -> OrderRequest {
    order(key, side, OrderType::Market, None, stop, target)
}
pub fn trades(events: &[BrokerEvent]) -> Vec<Trade> {
    events.iter().filter_map(|e| if let BrokerEvent::Closed(t) = e { Some((**t).clone()) } else { None }).collect()
}
pub fn fills(events: &[BrokerEvent]) -> Vec<Fill> {
    events.iter().filter_map(|e| if let BrokerEvent::Fill(f) = e { Some(f.clone()) } else { None }).collect()
}
