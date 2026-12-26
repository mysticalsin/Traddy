//! Cuts the data into training, validation, walk-forward folds and the sealed holdout.
use traddy_domain::*;

/// Bars from `from` (inclusive) to `to` (exclusive), by open time.
pub type Range = (Ms, Ms);

#[derive(Debug, Clone, PartialEq)]
pub struct Fold {
    pub train: Range,
    pub test: Range,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub train: Range,
    pub validation: Range,
    pub holdout: Range,
    pub folds: Vec<Fold>,
}

/// Fewer bars than this in any part cannot show anything.
pub const MIN_BARS: usize = 100;

/// Shares are taken by number of bars, so weekends and gaps do not shrink a part. The embargo removes the last
/// bars BEFORE each boundary: the later, more precious part keeps all its bars.
pub fn layout(bars: &[Bar], tf: Tf, config: &ExperimentConfig) -> ApiResult<Layout> {
    let n = bars.len();
    let embargo = config.split.embargo_bars as usize;
    let cut = |pct: f64| ((n as f64 * pct / 100.0).round() as usize).min(n);
    let a = cut(config.split.train_pct);
    let b = cut(config.split.train_pct + config.split.validation_pct);
    let at = |i: usize| bars.get(i).map_or_else(|| bars.last().map_or(0, |l| l.t + tf.ms()), |x| x.t);
    let range = |name: &str, from: usize, boundary: usize, gap: usize| {
        let to = boundary.saturating_sub(gap);
        if to < from + MIN_BARS {
            return Err(ApiError::invalid(format!(
                "There is too little data: {name} would have {} bars and needs at least {MIN_BARS}.",
                to.saturating_sub(from)
            ))
            .hint("Use more history, fewer folds or a smaller embargo."));
        }
        Ok((at(from), at(to)))
    };
    let train = range("training", 0, a, embargo)?;
    let validation = range("validation", a, b, embargo)?;
    let holdout = range("the holdout", b, n, 0)?;
    let mut folds = Vec::new();
    if let Some(w) = &config.walk_forward {
        // Everything before the holdout is folds x test + ratio x test bars long.
        let usable = b.saturating_sub(embargo);
        let test = (usable as f64 / (w.folds as f64 + w.train_ratio)) as usize;
        let lead = usable.saturating_sub(test * w.folds as usize);
        for i in 0..w.folds as usize {
            let start = lead + i * test;
            let first = if w.anchored { 0 } else { i * test };
            let name = format!("fold {}", i + 1);
            folds.push(Fold {
                train: range(&format!("{name} training"), first, start, embargo)?,
                test: range(&format!("{name} test"), start, start + test, 0)?,
            });
        }
    }
    Ok(Layout { train, validation, holdout, folds })
}
