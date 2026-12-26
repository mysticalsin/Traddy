//! Confidence intervals: a circular block bootstrap for means and Wilson's score interval for shares.
use traddy_domain::*;

const MAX_RESAMPLES: usize = 2_000;
const MIN_RESAMPLES: usize = 400;
/// Random draws allowed per interval. Very long samples use fewer resamples: their interval is narrow anyway.
const DRAW_BUDGET: usize = 4_000_000;

/// Customary block length, the cube root of the sample size: long enough to keep short streaks together.
pub fn block_length(n: usize) -> usize {
    (math::cbrt(n as f64).ceil() as usize).max(1)
}

/// Means of resampled series, in draw order. Blocks start anywhere and wrap around, so every value is equally
/// likely to be drawn. Prefix sums make one resample cost n / block instead of n.
pub fn bootstrap_means(xs: &[f64], block: usize, resamples: usize, seed: u64) -> Vec<f64> {
    let n = xs.len();
    if n == 0 {
        return Vec::new();
    }
    let block = block.clamp(1, n);
    let mut prefix = Vec::with_capacity(2 * n + 1);
    prefix.push(0.0);
    let mut sum = 0.0;
    for x in xs.iter().chain(xs) {
        sum += x;
        prefix.push(sum);
    }
    let mut rng = Rng::new(seed);
    (0..resamples)
        .map(|_| {
            let (mut total, mut left) = (0.0, n);
            while left > 0 {
                let take = block.min(left);
                let at = rng.below(n as u64) as usize;
                total += prefix[at + take] - prefix[at];
                left -= take;
            }
            total / n as f64
        })
        .collect()
}

/// Mean with a 95 percent interval from a block bootstrap (blocks keep streaks together). `None` when empty;
/// with fewer than 2 values the interval is the value itself and the method says so.
pub fn mean_ci(xs: &[f64], block: usize, seed: u64) -> Option<Estimate> {
    let xs: Vec<f64> = xs.iter().copied().filter(|x| x.is_finite()).collect();
    let n = xs.len();
    if n == 0 {
        return None;
    }
    let value = xs.iter().sum::<f64>() / n as f64;
    if n < 2 {
        return Some(Estimate { value, low: value, high: value, n: 1, method: "Single value, no interval possible".into() });
    }
    // A block close to the sample length would only rotate the series and fake certainty.
    let block = block.clamp(1, n.div_ceil(2));
    let resamples = (DRAW_BUDGET / n.div_ceil(block)).clamp(MIN_RESAMPLES, MAX_RESAMPLES);
    let mut means = bootstrap_means(&xs, block, resamples, seed);
    means.sort_by(f64::total_cmp);
    let at = |q: f64| means[((q * resamples as f64) as usize).min(resamples - 1)];
    Some(Estimate {
        value,
        low: at(0.025).min(value),
        high: at(0.975).max(value),
        n: n as u32,
        method: format!("Block bootstrap, {resamples} resamples, blocks of {block}"),
    })
}

/// Share (as a percentage) with a 95 percent Wilson interval.
pub fn share_ci(hits: u32, n: u32) -> Option<Estimate> {
    if n == 0 {
        return None;
    }
    let hits = hits.min(n);
    let (z, nf) = (1.959_963_984_540_054_f64, n as f64);
    let p = hits as f64 / nf;
    let z2 = z * z;
    let mid = (p + z2 / (2.0 * nf)) / (1.0 + z2 / nf);
    let half = z / (1.0 + z2 / nf) * (p * (1.0 - p) / nf + z2 / (4.0 * nf * nf)).sqrt();
    Some(Estimate {
        value: p * 100.0,
        low: ((mid - half).max(0.0) * 100.0).min(p * 100.0),
        high: ((mid + half).min(1.0) * 100.0).max(p * 100.0),
        n,
        method: "Wilson score interval".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilson_matches_the_published_value() {
        // 8 of 10: Wilson 95 percent interval is 49.02 to 94.33 percent.
        let e = share_ci(8, 10).unwrap();
        assert!((e.value - 80.0).abs() < 1e-9);
        assert!((e.low - 49.02).abs() < 0.01 && (e.high - 94.33).abs() < 0.01, "{e:?}");
        assert!(share_ci(0, 0).is_none());
        let none = share_ci(0, 10).unwrap();
        assert!(none.low == 0.0 && none.high > 20.0, "no hits is not certainty: {none:?}");
        assert_eq!(share_ci(12, 10).unwrap().value, 100.0);
    }

    #[test]
    fn mean_interval_agrees_with_theory_on_independent_values() {
        let mut r = Rng::new(3);
        let xs: Vec<f64> = (0..400).map(|_| r.normal()).collect();
        let e = mean_ci(&xs, 1, 9).unwrap();
        // Standard error 1/20, so the interval is about 0.196 wide.
        assert!(((e.high - e.low) - 0.196).abs() < 0.03, "{e:?}");
        assert!(e.low < e.value && e.value < e.high);
        assert_eq!(e, mean_ci(&xs, 1, 9).unwrap());
        assert_ne!(e.low, mean_ci(&xs, 1, 10).unwrap().low);
    }

    #[test]
    fn blocks_widen_the_interval_when_streaks_exist() {
        // Runs of ten equal values carry far less information than the count suggests.
        let xs: Vec<f64> = (0..400).map(|i| if (i / 10) % 2 == 0 { 1.0 } else { -1.0 } + (i / 40) as f64 * 0.1).collect();
        let (one, ten) = (mean_ci(&xs, 1, 1).unwrap(), mean_ci(&xs, 15, 1).unwrap());
        assert!(ten.high - ten.low > 1.15 * (one.high - one.low), "{one:?} {ten:?}");
    }

    #[test]
    fn degenerate_samples() {
        assert!(mean_ci(&[], 5, 1).is_none());
        assert!(mean_ci(&[f64::NAN, f64::INFINITY], 5, 1).is_none());
        let one = mean_ci(&[2.0], 5, 1).unwrap();
        assert!(one.low == 2.0 && one.high == 2.0 && one.n == 1 && one.method.contains("Single"));
        let two = mean_ci(&[1.0, 3.0], 0, 1).unwrap();
        assert!(two.value == 2.0 && two.low == 1.0 && two.high == 3.0);
        // An oversized block must not collapse the interval.
        let e = mean_ci(&[1.0, 3.0, 1.0, 9.0], 1_000, 1).unwrap();
        assert!(e.high > e.low);
    }
}
