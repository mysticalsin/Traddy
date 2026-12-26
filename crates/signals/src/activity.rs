//! How busy the market is compared with its own recent past: volatility rank and volume for the time of day.
use std::collections::VecDeque;
use traddy_domain::*;

const DAYS: usize = 20;
const MIN_DAYS: usize = 5;
/// Bars of a trailing day at 15 minutes. Comparing whole days with whole days keeps a quiet Asian morning from
/// looking like a quiet market.
const TRAILING: usize = 92;

pub(crate) struct Activity {
    prev_close: Option<i64>,
    trailing: VecDeque<f64>,
    trailing_sum: f64,
    day: Ms,
    day_sum: f64,
    day_bars: u32,
    /// Mean true range of finished trading days.
    days: VecDeque<f64>,
    /// Average volume by quarter hour of the trading day, and how many days it is based on.
    by_slot: Vec<(f64, u32)>,
    volume_ratio: Option<f64>,
}

impl Activity {
    pub fn new() -> Self {
        Self {
            prev_close: None,
            trailing: VecDeque::with_capacity(TRAILING + 1),
            trailing_sum: 0.0,
            day: Ms::MIN,
            day_sum: 0.0,
            day_bars: 0,
            days: VecDeque::with_capacity(DAYS + 1),
            by_slot: vec![(0.0, 0); 101],
            volume_ratio: None,
        }
    }

    pub fn on_bar(&mut self, b: &Bar, day_start: Ms) {
        let p = self.prev_close.unwrap_or(b.c);
        let tr = (b.h.max(p) - b.l.min(p)) as f64;
        self.prev_close = Some(b.c);
        if day_start != self.day {
            // A day with only a handful of bars is a holiday or a hole, not a sample of a day.
            if self.day_bars as usize >= TRAILING / 4 {
                self.days.push_back(self.day_sum / self.day_bars as f64);
                if self.days.len() > DAYS {
                    self.days.pop_front();
                }
            }
            (self.day, self.day_sum, self.day_bars) = (day_start, 0.0, 0);
        }
        self.day_sum += tr;
        self.day_bars += 1;
        self.trailing.push_back(tr);
        self.trailing_sum += tr;
        if self.trailing.len() > TRAILING {
            self.trailing_sum -= self.trailing.pop_front().unwrap_or(0.0);
        }
        let slot = (((b.t - day_start) / (15 * MINUTE)).max(0) as usize).min(self.by_slot.len() - 1);
        let (avg, n) = &mut self.by_slot[slot];
        self.volume_ratio = (b.v > 0 && *n >= 3 && *avg > 0.0).then_some(b.v as f64 / *avg);
        if b.v > 0 {
            *n = (*n + 1).min(DAYS as u32);
            *avg += (b.v as f64 - *avg) / *n as f64;
        }
    }

    pub fn volume_ratio(&self) -> Option<f64> {
        self.volume_ratio
    }

    pub fn volatility(&self, atr: Option<f64>) -> Volatility {
        if self.days.len() < MIN_DAYS || self.trailing.len() < TRAILING / 4 {
            return Volatility { atr, rank_pct: None, regime: VolRegime::Unknown };
        }
        let now = self.trailing_sum / self.trailing.len() as f64;
        let n = self.days.len() as f64;
        let below = self.days.iter().filter(|d| **d < now).count() as f64;
        let equal = self.days.iter().filter(|d| **d == now).count() as f64;
        let rank = 100.0 * (below + equal / 2.0) / n;
        let mean = self.days.iter().sum::<f64>() / n;
        let regime = match rank {
            r if r < 20.0 => VolRegime::Quiet,
            r if r <= 80.0 => VolRegime::Normal,
            // The top rank alone happens every few weeks; extreme also means clearly larger than usual.
            r if r >= 95.0 && now > 1.5 * mean => VolRegime::Extreme,
            _ => VolRegime::Elevated,
        };
        Volatility { atr, rank_pct: Some(rank), regime }
    }
}
