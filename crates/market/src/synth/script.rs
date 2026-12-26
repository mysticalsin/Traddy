//! The plan a market follows: a path made of regimes, and the waves built into it.
use super::Minute;
use traddy_domain::{Rng, math};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Metals,
    Indices,
    Yen,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Metals => "metals",
            Group::Indices => "indices",
            Group::Yen => "yen",
        }
    }
}

/// A planned break. Positions are indexes into the timeline.
pub struct Wave {
    /// Where the swing that gets broken starts to form.
    pub setup: usize,
    /// The origin: the break starts here.
    pub start: usize,
    /// End of the first leg.
    pub turn: usize,
    /// End of the correction, or of the pause before a failure.
    pub correction: usize,
    pub end: usize,
    pub long: bool,
    pub genuine: bool,
}

pub struct Plan {
    /// Planned level at the close of each minute, in steps from the anchor.
    pub path: Vec<f64>,
    pub waves: Vec<Wave>,
}

struct Pen<'a> {
    minutes: &'a [Minute],
    path: Vec<f64>,
    level: f64,
}

impl Pen<'_> {
    /// Moves the plan by `by` steps over `work` minutes of normal activity. Quiet hours take longer on the clock.
    fn go(&mut self, by: f64, work: f64) {
        let from = self.level;
        let mut done = 0.0;
        while let Some(m) = self.minutes.get(self.path.len()) {
            done += m.pace;
            let x = (done / work.max(1.0)).min(1.0);
            // Half straight, half eased, so turns are rounded and legs still look driven.
            let eased = 0.5 * x + 0.5 * x * x * (3.0 - 2.0 * x);
            self.path.push(from + by * eased);
            if x >= 1.0 {
                break;
            }
        }
        self.level = self.path.last().copied().unwrap_or(from);
    }
    fn at(&self) -> usize {
        self.path.len()
    }
}

/// Minutes of normal activity before the weekend, for each minute.
fn work_left_in_week(minutes: &[Minute]) -> Vec<f64> {
    let mut left = vec![0.0; minutes.len()];
    let mut sum = 0.0;
    for (i, m) in minutes.iter().enumerate().rev() {
        sum += m.pace;
        left[i] = sum;
        if m.week_start {
            sum = 0.0;
        }
    }
    left
}

pub fn write(rng: &mut Rng, minutes: &[Minute]) -> Plan {
    let left = work_left_in_week(minutes);
    let mut pen = Pen { minutes, path: Vec::with_capacity(minutes.len()), level: 0.0 };
    let mut waves = Vec::new();
    while pen.at() < minutes.len() {
        let now = pen.at();
        let busy = minutes[now].pace > 0.9;
        // The further from the anchor, the likelier the next move is back towards it.
        let long = rng.f64() < 0.5 - 0.42 * math::tanh(pen.level / 260.0);
        let d = if long { 1.0 } else { -1.0 };
        let pick = rng.f64();
        let (genuine, decoy) = if busy { (0.35, 0.78) } else { (0.18, 0.40) };
        // A wave cut in half by the weekend would be neither genuine nor a decoy.
        let fits = left[now] > 560.0;
        if fits && pick < genuine {
            wave(rng, &mut pen, &mut waves, d);
            // Trends: the end of one wave is the swing the next one breaks.
            while rng.f64() < 0.25 && left.get(pen.at()).is_some_and(|l| *l > 420.0) {
                next_wave(rng, &mut pen, &mut waves, d);
            }
        } else if fits && pick < decoy {
            failure(rng, &mut pen, &mut waves, d);
        } else {
            range(rng, &mut pen, d);
        }
    }
    Plan { path: pen.path, waves }
}

fn between(rng: &mut Rng, a: f64, b: f64) -> f64 {
    a + (b - a) * rng.f64()
}

/// Back and forth around one level. Now and then an edge is swept: price pokes through and snaps back at once.
fn range(rng: &mut Rng, pen: &mut Pen, d: f64) {
    let centre = pen.level;
    let half = between(rng, 6.0, 10.0);
    let mut side = d;
    for _ in 0..2 + rng.below(3) {
        let edge = centre + side * half * between(rng, 0.8, 1.1);
        pen.go(edge - pen.level, between(rng, 25.0, 55.0));
        if rng.f64() < 0.22 {
            let poke = between(rng, 4.0, 7.0);
            pen.go(side * poke, between(rng, 3.0, 6.0));
            pen.go(-side * (poke + 3.0), between(rng, 4.0, 8.0));
        }
        side = -side;
    }
    pen.go(centre - pen.level, between(rng, 15.0, 30.0));
}

/// Forms a swing, then pulls away from it to the point where the break will start. Returns how far below the
/// swing that point is.
fn swing(rng: &mut Rng, pen: &mut Pen, d: f64) -> f64 {
    pen.go(d * between(rng, 5.0, 9.0), between(rng, 35.0, 55.0));
    let depth = between(rng, 11.0, 16.0);
    pen.go(-d * depth, between(rng, 50.0, 75.0));
    depth
}

fn wave(rng: &mut Rng, pen: &mut Pen, waves: &mut Vec<Wave>, d: f64) {
    let setup = pen.at();
    let depth = swing(rng, pen, d);
    travel(rng, pen, waves, d, setup, depth);
}

/// The next wave of a trend: correct from the last high, then break it.
fn next_wave(rng: &mut Rng, pen: &mut Pen, waves: &mut Vec<Wave>, d: f64) {
    // Reach back over the end of the last leg, whose high is the swing to break.
    let setup = pen.at().saturating_sub(30);
    let depth = between(rng, 12.0, 18.0);
    pen.go(-d * depth, between(rng, 50.0, 80.0));
    travel(rng, pen, waves, d, setup, depth);
}

/// Break, correction, continuation that then travels.
fn travel(rng: &mut Rng, pen: &mut Pen, waves: &mut Vec<Wave>, d: f64, setup: usize, depth: f64) {
    let start = pen.at();
    let leg = depth + between(rng, 9.0, 17.0);
    pen.go(d * leg, between(rng, 45.0, 85.0));
    let turn = pen.at();
    let back = leg * between(rng, 0.40, 0.62);
    // Down, a pause, and down again: corrections rarely go in one line.
    pen.go(-d * back * 0.7, between(rng, 25.0, 40.0));
    pen.go(d * back * 0.2, between(rng, 10.0, 18.0));
    pen.go(-d * back * 0.5, between(rng, 20.0, 35.0));
    let correction = pen.at();
    pen.go(d * (back + leg * between(rng, 0.7, 1.4)), between(rng, 65.0, 130.0));
    waves.push(Wave { setup, start, turn, correction, end: pen.at(), long: d > 0.0, genuine: true });
}

/// A break that fails: it closes beyond the swing, may even pause like a correction, then falls through its origin.
fn failure(rng: &mut Rng, pen: &mut Pen, waves: &mut Vec<Wave>, d: f64) {
    let setup = pen.at();
    let depth = swing(rng, pen, d);
    let start = pen.at();
    let leg = depth + between(rng, 7.0, 12.0);
    pen.go(d * leg, between(rng, 40.0, 70.0));
    let turn = pen.at();
    let mut given = 0.0;
    if rng.f64() < 0.6 {
        // Looks like a correction and the beginning of a continuation, and is neither.
        let back = leg * between(rng, 0.40, 0.60);
        pen.go(-d * back, between(rng, 40.0, 70.0));
        pen.go(d * back * 0.5, between(rng, 15.0, 30.0));
        given = back * 0.5;
    }
    let correction = pen.at();
    pen.go(-d * (leg - given + between(rng, 8.0, 14.0)), between(rng, 60.0, 110.0));
    waves.push(Wave { setup, start, turn, correction, end: pen.at(), long: d > 0.0, genuine: false });
}
