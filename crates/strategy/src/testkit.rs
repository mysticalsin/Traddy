//! Hand-made markets for tests.
use crate::view::MarketView;
use std::collections::BTreeMap;
use traddy_domain::*;
use traddy_signals::{SignalConfig, SignalEngine};

pub fn gold() -> Instrument {
    Instrument {
        id: "xauusd".into(),
        symbol: "XAUUSD".into(),
        name: "Gold".into(),
        kind: InstrumentKind::Cfd,
        underlying: "gold".into(),
        quote_ccy: "USD".into(),
        tick_size: 0.01,
        price_decimals: 2,
        qty_label: "lots".into(),
        qty_step: 0.01,
        min_qty: 0.01,
        max_qty: 100.0,
        tick_value_micros: 10_000,
        convert_by_price: false,
        commission_micros: 35_000,
        typical_spread_ticks: 20,
        hours: TradingHours { zone: Zone::NewYork, week_open_min: 1080, week_close_min: 1020, break_start_min: None, break_end_min: None },
        aliases: vec![],
        not_equivalent: vec![],
        verified_at: None,
        note: None,
    }
}

/// Monday 15 June 2026, 08:00 UTC: London is open, New York is not.
pub const MONDAY: Ms = 1_781_510_400_000;

pub fn bar(tf: Tf, i: i64, o: i64, h: i64, l: i64, c: i64) -> Bar {
    Bar { t: MONDAY + i * tf.ms(), o, h, l, c, v: 100, s: 0 }
}

/// Bars that open at the previous close, one per closing price.
pub fn closes(tf: Tf, cs: &[i64]) -> Vec<Bar> {
    let mut o = cs[0];
    cs.iter()
        .enumerate()
        .map(|(i, &c)| {
            let b = bar(tf, i as i64, o, o.max(c) + 1, o.min(c) - 1, c);
            o = c;
            b
        })
        .collect()
}

pub struct Fake {
    pub clock: Ms,
    pub bars: BTreeMap<Tf, Vec<Bar>>,
    pub swings: Vec<Swing>,
    pub levels: Vec<Level>,
    pub vwap: Option<f64>,
    pub wave: WaveSnapshot,
}

impl Fake {
    pub fn new(tf: Tf, bars: Vec<Bar>) -> Self {
        let clock = bars.last().map_or(0, |b| b.t + tf.ms());
        Self {
            clock,
            bars: BTreeMap::from([(tf, bars)]),
            swings: vec![],
            levels: vec![],
            vwap: None,
            wave: WaveSnapshot {
                state: WaveState::Unknown,
                direction: None,
                since: 0,
                leg: None,
                transitions: vec![],
                abstain_reasons: vec![],
                rejected: vec![],
                next: String::new(),
                unapproved_rules: vec![],
            },
        }
    }
    pub fn swing(mut self, kind: SwingKind, t: Ms, ticks: i64, confirmed_at: Ms) -> Self {
        self.swings.push(Swing { tf: Tf::M15, t, price: gold().to_price(ticks), kind, confirmed_at, label: String::new() });
        self
    }
    pub fn level(mut self, kind: LevelKind, ticks: i64, touch: Option<(Ms, TouchKind)>) -> Self {
        let price = gold().to_price(ticks);
        self.levels.push(Level {
            id: format!("l{}", self.levels.len()),
            kind,
            price,
            tf: None,
            created_at: 0,
            touches: touch.into_iter().map(|(at, kind)| LevelTouch { at, kind, price }).collect(),
            status: LevelStatus::Tested,
            invalidated_at: None,
            strength: 0.5,
            label: "test level".into(),
        });
        self
    }
}

impl MarketView for Fake {
    fn clock(&self) -> Ms {
        self.clock
    }
    fn bars(&self, tf: Tf) -> &[Bar] {
        self.bars.get(&tf).map_or(&[], Vec::as_slice)
    }
    fn swings(&self, _tf: Tf) -> &[Swing] {
        &self.swings
    }
    fn levels(&self) -> &[Level] {
        &self.levels
    }
    fn vwap(&self) -> Option<f64> {
        self.vwap
    }
    fn wave(&self) -> &WaveSnapshot {
        &self.wave
    }
    fn wave_atr(&self) -> Option<f64> {
        Some(0.10)
    }
}

pub fn rule(id: &str, when: Condition) -> Rule {
    Rule { id: id.into(), when, cite: None, note: None }
}

/// A plain valid strategy around one condition: next open, 2 ATR stop, 2R target.
pub fn spec(base_tf: Tf, when: Condition) -> StrategySpec {
    let mut s = crate::templates(0).remove(1);
    s.base_tf = base_tf;
    s.entry_when = rule("root", when);
    s.stop = StopRule::Atr { tf: base_tf, multiple: 2.0 };
    s.target = TargetRule::RMultiple { r: 2.0 };
    s.management = crate::templates::NO_MANAGEMENT;
    crate::seal(s, 0)
}

/// Seeded price path with trends, quiet spells, wicks and weekends. Made up, only for tests.
pub fn random_market(seed: u64, tf: Tf, n: usize) -> Vec<Bar> {
    let mut r = Rng::new(seed);
    let (mut t, mut p, mut drift, mut vol) = (MONDAY, 230_000i64, 0.0, 60.0);
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        if session_at(t) == SessionName::Closed {
            t += tf.ms();
            continue;
        }
        if r.below(60) == 0 {
            drift = (r.f64() - 0.5) * 40.0;
            vol = 20.0 + r.f64() * 120.0;
        }
        let o = p + (r.normal() * 2.0) as i64;
        let c = (o + (drift + r.normal() * vol) as i64).max(1_000);
        let (h, l) = (o.max(c) + (r.f64() * vol) as i64, o.min(c) - (r.f64() * vol) as i64);
        out.push(Bar { t, o, h, l, c, v: 1 + r.below(500) as i64, s: 20 });
        p = c;
        t += tf.ms();
    }
    out
}

/// The same market upside down.
pub fn mirror(bars: &[Bar]) -> Vec<Bar> {
    const K: i64 = 460_000;
    bars.iter().map(|b| Bar { o: K - b.o, h: K - b.l, l: K - b.h, c: K - b.c, ..*b }).collect()
}

/// Every signal the real engine and runner produce.
pub fn run(spec: &StrategySpec, tf: Tf, bars: &[Bar], news: &NewsIndex) -> Vec<StrategySignal> {
    let g = gold();
    let mut engine = SignalEngine::new(&g, tf, SignalConfig::draft());
    let mut runner = crate::StrategyRunner::new(spec.clone(), &g, tf).unwrap_or_else(|e| panic!("{e}"));
    bars.iter()
        .filter_map(|b| {
            engine.on_bar(b);
            runner.on_bar(b, &engine, news)
        })
        .collect()
}
