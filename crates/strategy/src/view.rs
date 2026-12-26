//! What the interpreter needs to see of a market. Production code passes the signal engine; tests can pass
//! hand-made swings, levels and waves, which no price series would produce on demand.
use traddy_domain::*;
use traddy_signals::SignalEngine;

pub trait MarketView {
    fn clock(&self) -> Ms;
    fn bars(&self, tf: Tf) -> &[Bar];
    fn swings(&self, tf: Tf) -> &[Swing];
    fn levels(&self) -> &[Level];
    fn vwap(&self) -> Option<f64>;
    fn wave(&self) -> &WaveSnapshot;
    /// Average true range, in price, of the bar length waves are measured on. The strategy itself may not use
    /// that length, so the runner has no value of its own for it.
    fn wave_atr(&self) -> Option<f64>;
}

impl MarketView for SignalEngine {
    fn clock(&self) -> Ms {
        self.clock()
    }
    fn bars(&self, tf: Tf) -> &[Bar] {
        self.bars(tf)
    }
    fn swings(&self, tf: Tf) -> &[Swing] {
        self.swings(tf)
    }
    fn levels(&self) -> &[Level] {
        self.levels()
    }
    fn vwap(&self) -> Option<f64> {
        self.vwap()
    }
    fn wave(&self) -> &WaveSnapshot {
        self.wave()
    }
    fn wave_atr(&self) -> Option<f64> {
        self.atr(self.config().structure_tf)
    }
}
