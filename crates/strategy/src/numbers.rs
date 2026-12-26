//! Every number in a strategy, by a stable path, so sweeps and editors can read and change one at a time.
use crate::{seal, validate};
use traddy_domain::*;

/// A place in the strategy that holds a number.
enum Slot<'a> {
    Real(&'a mut f64),
    Whole(&'a mut u32),
    MaybeReal(&'a mut Option<f64>),
    MaybeWhole(&'a mut Option<u32>),
}

impl Slot<'_> {
    fn get(&self) -> Option<f64> {
        match self {
            Slot::Real(x) => Some(**x),
            Slot::Whole(x) => Some(f64::from(**x)),
            Slot::MaybeReal(x) => **x,
            Slot::MaybeWhole(x) => x.map(f64::from),
        }
    }
    fn set(self, v: f64) -> Result<(), String> {
        let whole = || {
            if v.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&v) {
                Ok(v as u32)
            } else {
                Err(format!("{v} is not a whole number of zero or more."))
            }
        };
        match self {
            Slot::Real(x) => *x = v,
            Slot::Whole(x) => *x = whole()?,
            Slot::MaybeReal(x) => *x = Some(v),
            Slot::MaybeWhole(x) => *x = Some(whole()?),
        }
        Ok(())
    }
}

type Visit<'f> = dyn FnMut(&str, String, Slot) + 'f;

/// The one list of paths. Reading and writing both go through it, so they cannot disagree.
fn visit(spec: &mut StrategySpec, f: &mut Visit) {
    rule(&mut spec.entry_when, "entry_when", f);
    if let EntryRule::Limit { offset_atr, expires_bars } | EntryRule::Stop { offset_atr, expires_bars } = &mut spec.entry {
        f("entry.offset_atr", "Entry distance in ATR".into(), Slot::Real(offset_atr));
        f("entry.expires_bars", "Bars the entry order is kept".into(), Slot::Whole(expires_bars));
    }
    match &mut spec.stop {
        StopRule::Atr { multiple, .. } => f("stop.multiple", "Stop distance in ATR".into(), Slot::Real(multiple)),
        StopRule::Swing { buffer_atr, .. } | StopRule::WaveCorrection { buffer_atr } => {
            f("stop.buffer_atr", "Stop buffer in ATR".into(), Slot::Real(buffer_atr));
        }
    }
    match &mut spec.target {
        TargetRule::RMultiple { r } => f("target.r", "Target in R".into(), Slot::Real(r)),
        TargetRule::NextLevel { min_r } => f("target.min_r", "Smallest target in R".into(), Slot::Real(min_r)),
    }
    let m = &mut spec.management;
    f("management.breakeven_at_r", "Move the stop to breakeven at R".into(), Slot::MaybeReal(&mut m.breakeven_at_r));
    f("management.trail_atr", "Trailing stop in ATR".into(), Slot::MaybeReal(&mut m.trail_atr));
    f("management.time_stop_bars", "Time stop in bars".into(), Slot::MaybeWhole(&mut m.time_stop_bars));
    f("management.max_trades_per_day", "Most trades per day".into(), Slot::MaybeWhole(&mut m.max_trades_per_day));
    f("risk_pct", "Risk per trade in percent".into(), Slot::Real(&mut spec.risk_pct));
}

fn rule(r: &mut Rule, path: &str, f: &mut Visit) {
    use Condition::*;
    let whole = |f: &mut Visit, field: &str, label: String, x: &mut u32| f(&format!("{path}.when.{field}"), label, Slot::Whole(x));
    let real = |f: &mut Visit, field: &str, label: String, x: &mut f64| f(&format!("{path}.when.{field}"), label, Slot::Real(x));
    match &mut r.when {
        All { rules } | Any { rules } => {
            for (i, c) in rules.iter_mut().enumerate() {
                rule(c, &format!("{path}.rules[{i}]"), f);
            }
        }
        Not { rule: inner } => rule(inner, &format!("{path}.rule"), f),
        BreakOfStructure { tf, within_bars } => whole(f, "within_bars", format!("Break of structure on {}: bars back", tf.label()), within_bars),
        Retrace { tf, min_frac, max_frac } => {
            real(f, "min_frac", format!("Retracement on {}: smallest", tf.label()), min_frac);
            real(f, "max_frac", format!("Retracement on {}: largest", tf.label()), max_frac);
        }
        LevelReaction { within_bars, .. } => whole(f, "within_bars", "Level reaction: bars back".into(), within_bars),
        MaSide { tf, kind, length } => whole(f, "length", format!("{} length on {}", ma(*kind), tf.label()), length),
        MaCross { tf, kind, fast, slow } => {
            whole(f, "fast", format!("Fast {} length on {}", ma(*kind), tf.label()), fast);
            whole(f, "slow", format!("Slow {} length on {}", ma(*kind), tf.label()), slow);
        }
        Rsi { tf, length, value, .. } => {
            whole(f, "length", format!("RSI length on {}", tf.label()), length);
            real(f, "value", format!("RSI value on {}", tf.label()), value);
        }
        Channel { tf, length } => whole(f, "length", format!("Channel length on {}", tf.label()), length),
        AtrRank { tf, min_pct, max_pct } => {
            real(f, "min_pct", format!("Volatility rank on {}: lowest", tf.label()), min_pct);
            real(f, "max_pct", format!("Volatility rank on {}: highest", tf.label()), max_pct);
        }
        Efficiency { tf, length, min } => {
            whole(f, "length", format!("Efficiency length on {}", tf.label()), length);
            real(f, "min", format!("Efficiency on {}: smallest", tf.label()), min);
        }
        NewsClear { minutes_before, minutes_after, .. } => {
            whole(f, "minutes_before", "News: minutes before".into(), minutes_before);
            whole(f, "minutes_after", "News: minutes after".into(), minutes_after);
        }
        Wave { .. } | VwapSide {} | SessionIn { .. } | Candle { .. } => {}
    }
}

fn ma(k: MaKind) -> &'static str {
    match k {
        MaKind::Ema => "EMA",
        MaKind::Sma => "SMA",
    }
}

/// Management numbers that are switched off have no value and are not listed.
pub fn numbers(spec: &StrategySpec) -> Vec<SweepAxis> {
    let mut out = Vec::new();
    visit(&mut spec.clone(), &mut |path, label, slot| {
        if let Some(v) = slot.get() {
            out.push(SweepAxis { path: path.into(), label, values: vec![v] });
        }
    });
    out
}

/// Also switches a management number on. The result carries a fresh hash.
pub fn with_number(spec: &StrategySpec, path: &str, value: f64) -> Result<StrategySpec, String> {
    if !value.is_finite() {
        return Err(format!("{value} is not a number that can be used here."));
    }
    let mut out = spec.clone();
    let mut done = None;
    visit(&mut out, &mut |p, _, slot| {
        if p == path {
            done = Some(slot.set(value));
        }
    });
    done.ok_or_else(|| format!("This strategy has no number at \"{path}\"."))??;
    let before = validate::validate(spec);
    // Only problems this change caused count, so a half-finished draft can still be edited.
    let new = validate::validate(&out).into_iter().find(|i| i.level == IssueLevel::Error && !before.contains(i));
    match new {
        Some(i) => Err(format!("{path} cannot be {value}. {}", i.message)),
        None => Ok(seal::seal(out, spec.updated_at)),
    }
}
