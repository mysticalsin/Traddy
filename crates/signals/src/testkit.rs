//! Prices built by hand for tests.
use crate::*;

pub fn gold() -> Instrument {
    let mut all = traddy_market::registry::built_in();
    let i = all.iter().position(|i| i.underlying == "gold" && i.price_decimals == 2).expect("a gold instrument");
    all.swap_remove(i)
}

/// All prices on a tape are offsets from this, in ticks: 4,000.00.
pub const BASE: i64 = 400_000;

/// Five-minute bars drawn as straight legs with a wick of 5 ticks on both sides.
pub struct Tape {
    pub bars: Vec<Bar>,
    pub t: Ms,
    at: i64,
}

impl Tape {
    pub fn new() -> Self {
        // Tuesday 01:00 UTC, far from the daily break.
        Self { bars: Vec::new(), t: utc(2026, 6, 2, 1, 0), at: BASE }
    }
    pub fn bar(&mut self, h: i64, l: i64, c: i64) {
        let (o, c) = (self.at, BASE + c);
        self.bars.push(Bar { t: self.t, o, h: BASE + h, l: BASE + l, c, v: 100, s: 0 });
        self.t += 5 * MINUTE;
        self.at = c;
    }
    pub fn leg(&mut self, to: i64, bars: i64) {
        let from = self.at - BASE;
        for i in 1..=bars {
            let c = from + (to - from) * i / bars;
            let o = self.at - BASE;
            self.bar(o.max(c) + 5, o.min(c) - 5, c);
        }
    }
    /// Six hours between 0 and 1,000 with swing highs at 1,005 and swing lows at -5.
    pub fn range(mut self) -> Self {
        for _ in 0..4 {
            self.leg(1_000, 9);
            self.leg(0, 9);
        }
        self
    }
    /// Range, then a 15-minute body beyond the swing high. The leg runs from -5 to 1,305.
    pub fn indication(self) -> Self {
        let mut t = self.range();
        t.leg(900, 9);
        t.leg(1_300, 3);
        t
    }
    /// Indication, 31% correction, a lower high at 1,015 and a second dip to 795.
    pub fn correction(self) -> Self {
        let mut t = self.indication();
        t.leg(900, 4);
        t.leg(1_010, 2);
        t.leg(800, 3);
        t
    }
    pub fn textbook(self) -> Self {
        let mut t = self.correction();
        t.leg(1_100, 3);
        t
    }
    /// The same tape turned upside down.
    pub fn mirrored(&self) -> Vec<Bar> {
        let m = |p: i64| 2 * BASE - p;
        self.bars.iter().map(|b| Bar { o: m(b.o), h: m(b.l), l: m(b.h), c: m(b.c), ..*b }).collect()
    }
}

pub fn approved() -> SignalConfig {
    let mut cards = SignalConfig::default_cards(0);
    cards.iter_mut().for_each(|c| c.status = CardStatus::Approved);
    SignalConfig::from_cards(&cards)
}

pub fn run(bars: &[Bar], cfg: SignalConfig) -> (SignalEngine, Vec<WaveTransition>) {
    let mut e = SignalEngine::new(&gold(), Tf::M5, cfg);
    let t = bars.iter().flat_map(|b| e.on_bar(b)).collect();
    (e, t)
}

pub fn ctx(now: Ms) -> StateContext {
    StateContext {
        dataset_id: "d".into(),
        provenance: Provenance::Imported,
        now,
        live: false,
        max_quote_age_ms: None,
        news: NewsContext { next: None, last: None, blackout: false, note: "No high-impact release is close.".into(), calendar_covers: true },
        correlations: vec![],
        blockers: vec![],
    }
}
