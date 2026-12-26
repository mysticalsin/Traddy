//! Stops new entries after a bad run, until the next trading day.
use traddy_domain::*;

const LIMIT: u32 = 3;

/// Trips after consecutive losses or repeated faults and stays tripped until the next trading day.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Breaker {
    pub consecutive_losses: u32,
    pub faults: u32,
    pub state: Option<CircuitBreaker>,
    /// Trading day the counts belong to.
    #[serde(default)]
    pub day: Option<Ms>,
}

impl Breaker {
    /// Call for every closed trade. A win ends a losing run; a trade that made exactly nothing neither ends nor
    /// extends it.
    pub fn on_trade(&mut self, net_micros: i64, now: Ms) {
        self.roll(now);
        if net_micros < 0 {
            self.consecutive_losses = self.consecutive_losses.saturating_add(1);
        } else if net_micros > 0 {
            self.consecutive_losses = 0;
        }
        if self.consecutive_losses >= LIMIT {
            self.trip(format!("{} losing trades in a row today.", self.consecutive_losses), now);
        }
    }

    pub fn on_fault(&mut self, what: &str, now: Ms) {
        self.roll(now);
        self.faults = self.faults.saturating_add(1);
        if self.faults >= LIMIT {
            self.trip(format!("{} faults today, the last one: {what}", self.faults), now);
        }
    }

    pub fn view(&self, now: Ms) -> CircuitBreaker {
        match &self.state {
            Some(s) if s.tripped && s.until.is_none_or(|u| now < u) => s.clone(),
            _ => CircuitBreaker { tripped: false, reason: None, until: None },
        }
    }

    /// Counts start again on a new trading day. A clock that jumps back does not reset them.
    fn roll(&mut self, now: Ms) {
        let day = trading_day_start(now);
        if self.day.is_none_or(|d| day > d) {
            *self = Breaker { day: Some(day), ..Breaker::default() };
        }
    }

    /// The first reason stays: that is what stopped trading.
    fn trip(&mut self, reason: String, now: Ms) {
        if self.view(now).tripped {
            return;
        }
        // Trading days last 23 to 25 hours, so 26 hours after a start is always inside the next one.
        let until = trading_day_start(self.day.unwrap_or_else(|| trading_day_start(now)) + 26 * HOUR);
        self.state = Some(CircuitBreaker { tripped: true, reason: Some(reason), until: Some(until) });
    }
}
