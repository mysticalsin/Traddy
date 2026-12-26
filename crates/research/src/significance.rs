//! How likely is luck? Differences between runs, and corrections for the number of things tried.
use traddy_domain::*;
use traddy_stats::{block_length, bootstrap_means};

/// Difference of two average R values (first minus second) with a 95 percent interval. The two samples are
/// resampled independently, which is right for unrelated runs and cautious for runs that share trades.
pub fn difference(a: &[f64], b: &[f64], seed: u64) -> Option<Estimate> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let mean = |x: &[f64]| x.iter().sum::<f64>() / x.len() as f64;
    let value = mean(a) - mean(b);
    if a.len() < 2 || b.len() < 2 {
        return Some(Estimate { value, low: value, high: value, n: a.len() as u32, method: "Too few trades for an interval".into() });
    }
    const RUNS: usize = 1_000;
    let x = bootstrap_means(a, block_length(a.len()), RUNS, seed);
    let y = bootstrap_means(b, block_length(b.len()), RUNS, seed ^ 0x5bd1_e995);
    let mut d: Vec<f64> = x.iter().zip(&y).map(|(x, y)| x - y).collect();
    d.sort_by(f64::total_cmp);
    Some(Estimate {
        value,
        low: d[RUNS * 25 / 1_000].min(value),
        high: d[RUNS * 975 / 1_000].max(value),
        n: a.len() as u32,
        method: format!("Difference of block bootstrap means, {RUNS} resamples"),
    })
}

/// Standard normal distribution function (Abramowitz and Stegun 26.2.17, error below 1e-7).
pub fn normal_cdf(x: f64) -> f64 {
    if x < 0.0 {
        return 1.0 - normal_cdf(-x);
    }
    let t = 1.0 / (1.0 + 0.231_641_9 * x);
    let poly = t * (0.319_381_530 + t * (-0.356_563_782 + t * (1.781_477_937 + t * (-1.821_255_978 + t * 1.330_274_429))));
    1.0 - math::exp(-x * x / 2.0) / std::f64::consts::TAU.sqrt() * poly
}

/// Inverse of `normal_cdf`, by bisection: slow, short and exact enough for the two calls it gets.
pub fn normal_quantile(p: f64) -> f64 {
    let (mut lo, mut hi) = (-10.0, 10.0);
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if normal_cdf(mid) < p { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

/// Sidak: chance that at least one of `trials` independent tries looks this good by luck.
pub fn sidak(p: f64, trials: f64) -> f64 {
    -math::exp_m1(trials.max(1.0) * math::ln_1p(-p.clamp(0.0, 1.0)))
}

/// p-value of a column's average against the BEST of all columns under no edge anywhere.
///
/// `days[c][d]` is the R that combination `c` earned on day `d`. Days are drawn in blocks, the same days for all
/// combinations, so their similarity is kept (neighbouring settings are not separate tries). Each combination is
/// centred on its own average, which creates the world without an edge, and the largest studentised average
/// over all combinations is compared with what the chosen one achieved.
pub fn max_statistic_p(days: &[Vec<f64>], chosen: usize, seed: u64) -> Option<f64> {
    const RUNS: usize = 1_000;
    let n = days.first()?.len();
    // Resampling a handful of days cannot say anything about rare luck.
    if n < 20 {
        return None;
    }
    let scale: Vec<(f64, f64)> = days
        .iter()
        .map(|d| {
            let m = d.iter().sum::<f64>() / n as f64;
            let sd = (d.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
            (m, sd / (n as f64).sqrt())
        })
        .collect();
    let (m, se) = scale[chosen];
    if se <= 0.0 {
        return None;
    }
    let observed = m / se;
    // One day per row, all combinations side by side: one resample then walks memory in order.
    let width = days.len();
    let z: Vec<f64> = (0..n)
        .flat_map(|d| days.iter().zip(&scale).map(move |(c, (m, se))| if *se > 0.0 { (c[d] - m) / se / n as f64 } else { 0.0 }))
        .collect();
    let block = block_length(n);
    let mut rng = Rng::new(seed);
    let mut beaten = 0;
    let mut sum = vec![0.0; width];
    for _ in 0..RUNS {
        sum.fill(0.0);
        let mut left = n;
        while left > 0 {
            let start = rng.below(n as u64) as usize;
            for k in 0..block.min(left) {
                let row = (start + k) % n * width;
                for (s, x) in sum.iter_mut().zip(&z[row..row + width]) {
                    *s += x;
                }
            }
            left -= block.min(left);
        }
        beaten += usize::from(sum.iter().copied().fold(f64::MIN, f64::max) >= observed);
    }
    Some((beaten + 1) as f64 / (RUNS + 1) as f64)
}

/// Deflated Sharpe ratio (Bailey and Lopez de Prado, 2014): the PROBABILITY, 0 to 1, that the true Sharpe ratio
/// is above what the best of `trials` worthless strategies would show.
///
/// ```text
/// DSR = Phi( (SR - SR0) * sqrt(T - 1) / sqrt(1 - skew * SR + (kurt - 1) / 4 * SR^2) )
/// SR0 = sqrt(V) * ( (1 - g) * Phi^-1(1 - 1/N) + g * Phi^-1(1 - 1/(N e)) )
/// ```
/// SR is per trade (mean R over its deviation, not annualised), T the number of trades, `kurt` is 3 for a normal
/// distribution, V the variance of SR over the combinations tried, N the trials and g = 0.5772 (Euler-Mascheroni).
pub fn deflated_sharpe(rs: &[f64], all_sharpes: &[f64], trials: u32) -> Option<f64> {
    let t = rs.len() as f64;
    let sr = sharpe(rs)?;
    let mean = rs.iter().sum::<f64>() / t;
    let moment = |k: i32| rs.iter().map(|x| (x - mean).powi(k)).sum::<f64>() / t;
    let m2 = moment(2);
    let (skew, kurt) = (moment(3) / math::pow(m2, 1.5), moment(4) / (m2 * m2));
    let mut luck = 0.0;
    if trials > 1 && all_sharpes.len() > 1 {
        let k = all_sharpes.len() as f64;
        let m = all_sharpes.iter().sum::<f64>() / k;
        let v = all_sharpes.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (k - 1.0);
        const G: f64 = 0.577_215_664_901_532_9;
        let n = trials as f64;
        luck = v.sqrt() * ((1.0 - G) * normal_quantile(1.0 - 1.0 / n) + G * normal_quantile(1.0 - 1.0 / (n * std::f64::consts::E)));
    }
    let spread = 1.0 - skew * sr + (kurt - 1.0) / 4.0 * sr * sr;
    let z = (sr - luck) * (t - 1.0).sqrt() / spread.sqrt();
    z.is_finite().then(|| normal_cdf(z))
}

/// Average R over its sample deviation.
pub fn sharpe(rs: &[f64]) -> Option<f64> {
    if rs.len() < 2 {
        return None;
    }
    let n = rs.len() as f64;
    let m = rs.iter().sum::<f64>() / n;
    let sd = (rs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    (sd > 1e-12).then_some(m / sd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_functions_match_the_tables() {
        for (x, p) in [(0.0, 0.5), (1.0, 0.841_344_7), (1.959_964, 0.975), (-2.326_348, 0.01)] {
            assert!((normal_cdf(x) - p).abs() < 1e-6);
            assert!((normal_quantile(p) - x).abs() < 1e-4);
        }
    }

    #[test]
    fn sidak_by_hand() {
        assert!((sidak(0.05, 1.0) - 0.05).abs() < 1e-12);
        assert!((sidak(0.01, 10.0) - (1.0 - 0.99f64.powi(10))).abs() < 1e-12);
        assert_eq!(sidak(1.0, 5.0), 1.0);
    }

    #[test]
    fn deflated_sharpe_reproduces_the_paper_example() {
        // The published example: SR 2.5 a year, T 1250 days, N 100, V 1/2 (yearly), skew -3, kurtosis 10 gives
        // 0.90. The formula is checked here on its closed form because the example gives moments, not returns.
        let (sr, v, t) = (2.5 / 250f64.sqrt(), 0.5f64 / 250.0, 1250.0f64);
        let g = 0.577_215_664_901_532_9;
        let luck = v.sqrt() * ((1.0 - g) * normal_quantile(0.99) + g * normal_quantile(1.0 - 1.0 / (100.0 * std::f64::consts::E)));
        assert!((luck - 0.1132).abs() < 5e-4, "{luck}");
        let z = (sr - luck) * (t - 1.0).sqrt() / (1.0f64 + 3.0 * sr + 9.0 / 4.0 * sr * sr).sqrt();
        assert!((normal_cdf(z) - 0.9004).abs() < 1e-3, "{}", normal_cdf(z));
    }

    #[test]
    fn more_trials_deflate_more() {
        let mut r = Rng::new(5);
        let xs: Vec<f64> = (0..200).map(|_| r.normal() + 0.15).collect();
        let others: Vec<f64> = (0..20).map(|_| r.normal() * 0.08).collect();
        let at = |n| deflated_sharpe(&xs, &others, n).unwrap();
        assert!(at(1) > at(20) && at(20) > at(400));
        assert!(deflated_sharpe(&[1.0], &others, 20).is_none());
        assert!(deflated_sharpe(&[1.0; 30], &others, 20).is_none(), "no variation, no ratio");
    }

    #[test]
    fn the_best_of_many_lucky_columns_is_not_significant() {
        let mut r = Rng::new(11);
        let mut days: Vec<Vec<f64>> = (0..60).map(|_| (0..150).map(|_| r.normal()).collect()).collect();
        let mean = |d: &Vec<f64>| d.iter().sum::<f64>();
        let best = (0..60).max_by(|a, b| mean(&days[*a]).total_cmp(&mean(&days[*b]))).unwrap();
        let alone = max_statistic_p(&days[best..=best], 0, 3).unwrap();
        let among = max_statistic_p(&days, best, 3).unwrap();
        assert!(alone < 0.05, "looks good when the search is hidden: {alone}");
        assert!(among > 0.1, "and does not once it is counted: {among}");
        days[best].iter_mut().for_each(|x| *x += 0.6);
        assert!(max_statistic_p(&days, best, 3).unwrap() < 0.01, "a real edge survives");
        assert!(max_statistic_p(&[], 0, 1).is_none());
        assert!(max_statistic_p(&[vec![0.0; 50]], 0, 1).is_none());
    }

    #[test]
    fn difference_covers_zero_for_equal_samples() {
        let mut r = Rng::new(2);
        let a: Vec<f64> = (0..300).map(|_| r.normal()).collect();
        let b: Vec<f64> = a.iter().map(|x| x + 1.0).collect();
        let same = difference(&a, &a, 1).unwrap();
        assert!(same.low < 0.0 && same.high > 0.0);
        assert!(difference(&b, &a, 1).unwrap().low > 0.5);
        assert!(difference(&[], &a, 1).is_none());
    }
}
