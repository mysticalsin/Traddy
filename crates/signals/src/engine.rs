//! One engine per market: takes closed base bars in order and keeps every part up to date.
use crate::activity::Activity;
use crate::config::SignalConfig;
use crate::indicators::Vwap;
use crate::levels::LevelBook;
use crate::series::{Series, unknown_structure};
use crate::wave::WaveTracker;
use traddy_domain::*;
use traddy_market::calendar;
use traddy_market::resample::{Resampler, period_end};

pub struct SignalEngine {
    pub(crate) inst: Instrument,
    pub(crate) base: Tf,
    pub(crate) cfg: SignalConfig,
    /// One slot per bar length, empty for lengths shorter than the data.
    series: [Option<Series>; 7],
    resamplers: Vec<Resampler>,
    pub(crate) wave: WaveTracker,
    pub(crate) book: LevelBook,
    pub(crate) activity: Activity,
    vwap: Vwap,
    clock: Ms,
    last: Option<Bar>,
    day: (Ms, Ms),
    waves_possible: bool,
    /// Bars still needed after a hole in data that is too coarse for waves. The wave tracker counts its own.
    unsettled: u32,
    /// Structure bars that built levels. Coarse data uses its own bars.
    level_tf: Tf,
    closed: Vec<(Ms, Tf, Bar)>,
}

/// Bars outside these years come from a broken time column.
const TIME_LIMIT: Ms = 200 * 366 * DAY;
/// Bigger prices would lose whole ticks in floating point.
const TICK_LIMIT: i64 = 1 << 50;

impl SignalEngine {
    pub fn new(instrument: &Instrument, base_tf: Tf, config: SignalConfig) -> Self {
        let cfg = config.sane();
        let waves_possible = base_tf <= cfg.confirm_tf && cfg.confirm_tf < cfg.structure_tf;
        Self {
            inst: instrument.clone(),
            base: base_tf,
            series: Tf::ALL.map(|tf| (tf >= base_tf).then(|| Series::new(tf, &cfg))),
            resamplers: Tf::ALL.into_iter().filter(|tf| *tf > base_tf).map(|tf| Resampler::new(base_tf, tf)).collect(),
            wave: WaveTracker::new(instrument, &cfg, waves_possible),
            book: LevelBook::new(),
            activity: Activity::new(),
            vwap: Vwap::default(),
            clock: 0,
            last: None,
            day: (0, 0),
            waves_possible,
            unsettled: 0,
            level_tf: base_tf.max(cfg.structure_tf),
            closed: Vec::with_capacity(8),
            cfg,
        }
    }

    /// Next closed base bar. Returns wave transitions it caused. A bar that is damaged, or not newer than the
    /// last one, is ignored: feeding the same bar twice changes nothing.
    pub fn on_bar(&mut self, bar: &Bar) -> Vec<WaveTransition> {
        if !bar.is_valid() || bar.h > TICK_LIMIT || !(-TIME_LIMIT..=TIME_LIMIT).contains(&bar.t) || self.last.is_some_and(|l| bar.t <= l.t) {
            return Vec::new();
        }
        let prev_clock = self.clock;
        let gap = self.last.is_some() && self.is_gap(prev_clock, bar.t);
        self.clock = period_end(self.base, bar.t).max(bar.t);
        self.last = Some(*bar);
        self.roll_day(bar.t);
        // Yesterday's high and low are known from the first bar of today, not a quarter of an hour later.
        self.book.on_base(bar, self.clock, self.day.0);
        self.vwap.update((bar.h as f64 + bar.l as f64 + bar.c as f64) / 3.0, bar.v as f64);

        let mut closed = std::mem::take(&mut self.closed);
        closed.clear();
        for r in &mut self.resamplers {
            let tf = r.to;
            closed.extend(r.push(bar).into_iter().map(|b| (period_end(tf, b.t), tf, b)));
        }
        closed.push((self.clock, self.base, *bar));
        // Oldest close first; at the same instant the faster bar first, so that a wave sees its 5-minute close
        // before the 15-minute close that contains it.
        closed.sort_by_key(|(end, tf, _)| (*end, *tf));

        if gap {
            // Bars cut short by the hole are kept for the charts and averages, and prove nothing.
            for (_, tf, b) in closed.iter().filter(|(end, ..)| *end <= bar.t) {
                if let Some(s) = &mut self.series[*tf as usize] {
                    s.push(b, self.clock, &self.inst);
                }
            }
            closed.retain(|(end, ..)| *end > bar.t);
            for s in self.series.iter_mut().flatten().take(self.cfg.structure_tf as usize + 1) {
                s.reset_swing_window();
            }
            if self.waves_possible {
                self.wave.on_gap(prev_clock, bar.t, self.clock);
            } else {
                self.unsettled = self.cfg.swing_left + self.cfg.swing_right + 1;
            }
        } else {
            self.unsettled = self.unsettled.saturating_sub(1);
        }
        for (_, tf, b) in &closed {
            self.on_closed(*tf, b);
        }
        self.closed = closed;
        let atr = self.atr_ticks(self.level_tf);
        self.book.publish(self.clock, atr, &self.inst);
        self.wave.drain()
    }

    fn on_closed(&mut self, tf: Tf, b: &Bar) {
        let now = self.clock;
        let Some(series) = &mut self.series[tf as usize] else { return };
        let swings = series.push(b, now, &self.inst);
        if self.waves_possible && tf == self.cfg.confirm_tf {
            self.wave.on_confirm(b, &swings, now);
        }
        if self.waves_possible && tf == self.cfg.structure_tf {
            self.wave.on_structure(b, &swings, series_bars(&self.series, tf), series_bars(&self.series, self.cfg.confirm_tf), now);
        }
        if tf == self.level_tf {
            let atr = self.atr_ticks(tf);
            let day = trading_day_start(b.t);
            self.book.on_bar(b, now, atr, &self.inst);
            self.activity.on_bar(b, day);
        }
        if matches!(tf, Tf::M15 | Tf::H1) {
            self.book.on_swings(tf, &swings, now);
        }
    }

    /// True when bars worth at least one confirm bar are missing while the market was open.
    fn is_gap(&self, from: Ms, to: Ms) -> bool {
        let limit = self.cfg.confirm_tf.ms().max(self.base.ms());
        if to - from < limit {
            return false;
        }
        // Longer than any holiday closure, and too long to be worth counting.
        if to - from > 10 * DAY {
            return true;
        }
        calendar::expected_bars(&self.inst.hours, self.base, from, to) as i64 * self.base.ms() >= limit
    }

    fn roll_day(&mut self, t: Ms) {
        if t >= self.day.1 || t < self.day.0 {
            let start = trading_day_start(t);
            // 26 hours in is always the next trading day, also when the clocks change.
            self.day = (start, trading_day_start(start + 26 * HOUR));
            self.vwap.reset();
        }
    }

    pub(crate) fn atr_ticks(&self, tf: Tf) -> Option<f64> {
        self.series[tf as usize].as_ref().and_then(|s| s.atr_ticks())
    }
    pub(crate) fn last_bar(&self) -> Option<&Bar> {
        self.last.as_ref()
    }
    /// True for some bars after a hole in the data.
    pub(crate) fn in_gap(&self) -> bool {
        self.unsettled > 0 || self.wave.in_gap()
    }
    pub(crate) fn waves_possible(&self) -> bool {
        self.waves_possible
    }

    /// Close time of the last bar fed.
    pub fn clock(&self) -> Ms {
        self.clock
    }
    pub fn last_price(&self) -> Option<f64> {
        self.last.map(|b| self.inst.to_price(b.c))
    }
    pub fn wave(&self) -> &WaveSnapshot {
        self.wave.snapshot()
    }
    /// Waves confirmed so far, oldest first, at most 200.
    pub fn confirmed_waves(&self) -> &[WaveLeg] {
        self.wave.confirmed()
    }
    pub fn config(&self) -> &SignalConfig {
        &self.cfg
    }
    pub fn instrument(&self) -> &Instrument {
        &self.inst
    }
    /// Closed bars kept for a bar length, oldest first. At least the last 500.
    pub fn bars(&self, tf: Tf) -> &[Bar] {
        series_bars(&self.series, tf)
    }
    /// Confirmed swings, oldest first, at most the last 200.
    pub fn swings(&self, tf: Tf) -> &[Swing] {
        self.series[tf as usize].as_ref().map_or(&[], |s| s.swings())
    }
    pub fn levels(&self) -> &[Level] {
        self.book.levels()
    }
    /// Average true range over 14 bars, in price.
    pub fn atr(&self, tf: Tf) -> Option<f64> {
        self.atr_ticks(tf).map(|a| a * self.inst.tick_size)
    }
    pub fn structure(&self, tf: Tf) -> TfStructure {
        self.series[tf as usize].as_ref().map_or_else(|| unknown_structure(tf), |s| s.structure(&self.inst))
    }
    pub fn volatility(&self) -> Volatility {
        self.activity.volatility(self.atr(self.level_tf))
    }
    /// Volume-weighted average price since the trading day began. Empty without volume.
    pub fn vwap(&self) -> Option<f64> {
        self.vwap.value().map(|v| v * self.inst.tick_size)
    }
    /// Records that a proposal was made for the confirmed wave. Refused while a rule card lacks approval.
    pub fn mark_proposed(&mut self) -> Option<WaveTransition> {
        self.wave.mark_proposed()
    }
}

fn series_bars(all: &[Option<Series>; 7], tf: Tf) -> &[Bar] {
    all[tf as usize].as_ref().map_or(&[], |s| s.bars())
}
