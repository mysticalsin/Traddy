//! At most so many calls a minute.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use traddy_domain::{ApiError, ApiResult};

const WINDOW: Duration = Duration::from_secs(60);

pub struct Limiter {
    max: usize,
    recent: Mutex<VecDeque<Instant>>,
}

impl Limiter {
    pub fn per_minute(max: usize) -> Limiter {
        Limiter { max, recent: Mutex::new(VecDeque::new()) }
    }

    /// Counts one call, or says how long to wait. Refused calls are not counted.
    pub fn pass(&self) -> ApiResult<()> {
        self.pass_at(Instant::now())
    }

    fn pass_at(&self, now: Instant) -> ApiResult<()> {
        let mut q = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        while q.front().is_some_and(|t| now.duration_since(*t) >= WINDOW) {
            q.pop_front();
        }
        if q.len() < self.max {
            q.push_back(now);
            return Ok(());
        }
        let wait = q.front().map_or(WINDOW, |t| WINDOW.saturating_sub(now.duration_since(*t)));
        Err(ApiError::new("rate_limited", format!("That is more than {} calls in a minute.", self.max))
            .hint(format!("Wait {} seconds, then try again.", wait.as_secs() + 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_over_a_sliding_minute() {
        let (l, t) = (Limiter::per_minute(3), Instant::now());
        let at = |s: u64| l.pass_at(t + Duration::from_secs(s));
        assert!(at(0).is_ok() && at(10).is_ok() && at(20).is_ok());
        assert_eq!(at(30).unwrap_err().hint.unwrap(), "Wait 31 seconds, then try again.");
        assert!(at(60).is_ok());
        assert!(at(61).is_err() && at(70).is_ok());
    }
}
