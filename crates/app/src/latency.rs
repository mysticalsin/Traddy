//! Keeps the most recent timings of each engine stage.
use std::collections::BTreeMap;
use traddy_domain::StageLatency;

const KEEP: usize = 2_000;

#[derive(Default)]
pub(crate) struct Latency {
    stages: BTreeMap<&'static str, (Vec<f64>, usize, u32)>,
}

impl Latency {
    pub fn record(&mut self, stage: &'static str, micros: f64) {
        let (ring, next, count) = self.stages.entry(stage).or_default();
        if ring.len() < KEEP {
            ring.push(micros);
        } else {
            ring[*next] = micros;
            *next = (*next + 1) % KEEP;
        }
        *count = count.saturating_add(1);
    }

    pub fn view(&self) -> Vec<StageLatency> {
        self.stages
            .iter()
            .map(|(stage, (ring, _, count))| {
                let mut v = ring.clone();
                v.sort_by(f64::total_cmp);
                let at = |p: f64| v.get(((v.len() as f64 * p).ceil() as usize).saturating_sub(1)).copied().unwrap_or(0.0);
                StageLatency { stage: (*stage).into(), p50_us: at(0.50), p95_us: at(0.95), p99_us: at(0.99), samples: *count }
            })
            .collect()
    }
}
