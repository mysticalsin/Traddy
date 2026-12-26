//! Finds swings without looking ahead: a swing is reported by the bar that confirms it, not by its own bar.
use std::collections::VecDeque;
use traddy_domain::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RawSwing {
    pub t: Ms,
    pub ticks: i64,
    pub kind: SwingKind,
}

#[derive(Debug, Clone)]
pub(crate) struct SwingDetector {
    left: usize,
    right: usize,
    window: VecDeque<(Ms, i64, i64)>,
}

impl SwingDetector {
    pub fn new(left: u32, right: u32) -> Self {
        let (left, right) = (left.max(1) as usize, right.max(1) as usize);
        Self { left, right, window: VecDeque::with_capacity(left + right + 2) }
    }

    /// Forgets the bars seen so far. Used after missing data: a swing with a hole beside it proves nothing.
    pub fn reset(&mut self) {
        self.window.clear();
    }

    /// High and low swing that this bar's close confirms, if any.
    pub fn push(&mut self, bar: &Bar) -> [Option<RawSwing>; 2] {
        self.window.push_back((bar.t, bar.h, bar.l));
        if self.window.len() > self.left + self.right + 1 {
            self.window.pop_front();
        }
        if self.window.len() <= self.left + self.right {
            return [None, None];
        }
        let (t, h, l) = self.window[self.left];
        // Strictly beyond the bars before and only "not exceeded" by the bars after, so that of two equal
        // extremes exactly one is the swing.
        let high = self.window.iter().enumerate().all(|(i, b)| if i < self.left { b.1 < h } else { b.1 <= h });
        let low = self.window.iter().enumerate().all(|(i, b)| if i < self.left { b.2 > l } else { b.2 >= l });
        [
            high.then_some(RawSwing { t, ticks: h, kind: SwingKind::High }),
            low.then_some(RawSwing { t, ticks: l, kind: SwingKind::Low }),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highs(left: u32, right: u32, hs: &[i64]) -> Vec<(usize, Ms)> {
        let mut d = SwingDetector::new(left, right);
        let mut out = Vec::new();
        for (i, h) in hs.iter().enumerate() {
            let bar = Bar { t: i as Ms, o: h - 1, h: *h, l: h - 2, c: h - 1, v: 0, s: 0 };
            if let [Some(s), _] = d.push(&bar) {
                out.push((i, s.t));
            }
        }
        out
    }

    #[test]
    fn swing_needs_every_confirming_bar() {
        assert_eq!(highs(2, 2, &[1, 2, 5, 3]), vec![]);
        assert_eq!(highs(2, 2, &[1, 2, 5, 3, 4]), vec![(4, 2)]);
        assert_eq!(highs(2, 2, &[1, 2, 5, 3, 6]), vec![]);
        assert_eq!(highs(2, 1, &[1, 2, 5, 3]), vec![(3, 2)]);
        assert_eq!(highs(2, 2, &[2, 5, 3, 1]), vec![], "one bar before is not two");
    }

    #[test]
    fn equal_highs_give_one_swing() {
        assert_eq!(highs(2, 2, &[1, 2, 5, 5, 3, 2]), vec![(4, 2)]);
        assert_eq!(highs(2, 2, &[5, 5, 5, 5, 5, 5]), vec![]);
    }
}
