//! Functions whose last digit depends on the computer when they come from its own maths library.
//!
//! A replay is proven by comparing hashes, so the same inputs must give the same bits on a Mac, on Linux and inside a
//! browser. `+ - * /` and `sqrt` are exact everywhere. Everything else goes through here and always runs the same code.

macro_rules! same_everywhere {
    ($( $name:ident => $f:path ),* $(,)?) => { $( #[inline] pub fn $name(x: f64) -> f64 { $f(x) } )* };
}

same_everywhere! {
    ln => libm::log, log10 => libm::log10, ln_1p => libm::log1p, exp => libm::exp, exp_m1 => libm::expm1,
    cos => libm::cos, tanh => libm::tanh, cbrt => libm::cbrt,
}

#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// Whole powers by repeated multiplication, which is exact in the same way everywhere.
#[inline]
pub fn powi(x: f64, n: u32) -> f64 {
    (0..n).fold(1.0, |acc, _| acc * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These bit patterns were recorded once. If a build disagrees, its replays cannot be compared with others.
    #[test]
    fn results_are_the_same_bits_on_every_computer() {
        let mix = |acc: u64, x: f64| acc.rotate_left(7) ^ x.to_bits();
        let mut h = 0u64;
        for i in 1..2_000 {
            let x = i as f64 * 0.0137;
            for v in [ln(x), log10(x), ln_1p(x), exp(-x), exp_m1(x * 0.01), cos(x), tanh(x), cbrt(x), pow(x, 1.5), powi(x, 3)] {
                h = mix(h, v);
            }
        }
        assert_eq!(h, RECORDED, "recorded {h:#018x}");
    }

    const RECORDED: u64 = 0xa416_6041_aecd_d3ff;
}
