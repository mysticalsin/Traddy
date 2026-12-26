//! Synthetic markets for practice and testing. Always labelled Synthetic; never evidence about a real market.
//!
//! Three layers, all drawn from the seed:
//! 1. a script of regimes per market group (ranges, sweeps, waves that travel, breaks that fail), see [`script`];
//! 2. shared and own noise that is pulled back towards the script, so the plan survives in the bars;
//! 3. bars, volume and spread for one instrument, cut to its trading hours.
//!
//! Instruments of one group share the script and most of the noise, which is what makes gold and silver, or the
//! two indices, move together. USDJPY has its own script and leans against gold through
//! the shared dollar noise and an inverted share of gold's script.
use crate::{calendar, resample};
use traddy_domain::*;

mod script;
#[cfg(test)]
mod tests;

pub struct Generated {
    pub bars: Vec<Bar>,
    pub truth: Vec<TruthWave>,
}

/// Monday 6 January 2025. Sixty trading days from here cross both the US and the European spring clock change.
pub const DEFAULT_START: Ms = 1_736_121_600_000;

/// How one market is drawn. Sizes are in "steps": the typical one-minute move in a busy session.
struct Market {
    group: script::Group,
    /// Round number the price circles, so nobody mistakes it for a quote.
    anchor: f64,
    /// One step as a share of price.
    step: f64,
    /// -1 for a contract quoted the other way round.
    sign: f64,
    /// Exposure to the shared dollar noise.
    dollar: f64,
    /// Exposure to the group's own noise.
    shared: f64,
    /// Typical volume of a busy minute.
    volume: f64,
}

fn market(i: &Instrument) -> ApiResult<Market> {
    use script::Group::*;
    let (group, anchor, step, dollar, shared) = match i.underlying.as_str() {
        "gold" => (Metals, 4000.0, 1.9e-4, 0.55, 0.65),
        "silver" => (Metals, 50.0, 3.4e-4, 0.55, 0.60),
        "us30" => (Indices, 45_000.0, 1.3e-4, 0.15, 0.85),
        "nasdaq100" => (Indices, 24_000.0, 1.8e-4, 0.15, 0.85),
        "usdjpy" => (Yen, 150.0, 1.1e-4, -0.70, 0.55),
        other => {
            return Err(ApiError::invalid(format!("Traddy cannot generate data for \"{other}\" ({}).", i.symbol))
                .hint("Generate gold, silver, Dow, Nasdaq or yen data, or import a file for this instrument."));
        }
    };
    let (anchor, sign) = match i.id.as_str() {
        "6J" => (1.0 / anchor, -1.0),
        "QQQ" => (anchor / 40.0, 1.0),
        _ => (anchor, 1.0),
    };
    let volume = match i.kind {
        InstrumentKind::Etf => 90_000.0,
        InstrumentKind::Future if i.id.starts_with('M') => 900.0,
        InstrumentKind::Future => 350.0,
        InstrumentKind::Cfd | InstrumentKind::Spot => 160.0,
    };
    Ok(Market { group, anchor, step, sign, dollar, shared, volume })
}

/// What a minute is like before any price is drawn. The same for every instrument.
struct Minute {
    t: Ms,
    /// Activity of the session, 1.0 in a normal London hour. Drives how fast the script plays.
    pace: f64,
    /// Volatility: pace, the day's own level and any news.
    vol: f64,
    /// Extra spread from news, 1.0 when there is none.
    news: f64,
    /// Dollar shock and index shock landing in this minute, in steps.
    shock: (f64, f64),
    week_start: bool,
}

fn pace(t: Ms) -> f64 {
    let base = match session_at(t) {
        SessionName::Asia => 0.65,
        SessionName::London => 1.05,
        SessionName::LondonNewYork => 1.5,
        SessionName::NewYork => 1.05,
        SessionName::OffHours | SessionName::Closed => 0.45,
    };
    // The first half hour of cash trading in London and New York is the busiest, lunch in New York is slow.
    let minute = |z: Zone| z.to_local(t).rem_euclid(DAY) / MINUTE;
    let (ld, ny) = (minute(Zone::London), minute(Zone::NewYork));
    let boost = if (480..520).contains(&ld) || (570..610).contains(&ny) {
        1.25
    } else if (720..810).contains(&ny) {
        0.8
    } else {
        1.0
    };
    base * boost
}

/// Lays out the minutes of `days` trading days with their volatility and news. Uses the longest trading week
/// (Sunday 17:00 to Friday 17:00) for everybody, so instruments with shorter hours stay on the same clock.
fn timeline(rng: &mut Rng, start: Ms, days: u32) -> Vec<Minute> {
    let mut out = Vec::with_capacity(days as usize * 1440);
    let mut day = trading_day_start(start);
    let mut level = 0.0f64;
    let mut done = 0;
    while done < days {
        let date = days_from_civil(trading_date(day));
        let next = trading_day_start(day + 26 * HOUR);
        if !(1..=5).contains(&weekday(date)) {
            day = next;
            continue;
        }
        // Volatility comes in calm and busy spells that last several days.
        level = 0.75 * level + 0.2 * rng.normal();
        let day_vol = math::exp(level.clamp(-0.6, 0.6));
        // Occasional surprises at the two usual US release times, on New York's clock.
        let release = |mins: i64| Zone::NewYork.from_local(date * DAY + mins * MINUTE);
        let mut events = Vec::new();
        for (at, chance) in [(release(510), 0.22), (release(600), 0.12)] {
            let (hit, size, a, b) = (rng.f64() < chance, 7.0 + 9.0 * rng.f64(), rng.normal(), rng.normal());
            if hit {
                events.push((at, size * a.signum(), size * b.signum()));
            }
        }
        let first = out.len();
        for m in 0..(next - day) / MINUTE {
            let t = day + m * MINUTE;
            let pace = pace(t);
            let (mut burst, mut news, mut shock) = (1.0, 1.0, (0.0, 0.0));
            for &(at, usd, idx) in &events {
                let after = (t - at) / MINUTE;
                if (0..90).contains(&after) {
                    burst += 2.2 * math::exp(-(after as f64) / 14.0);
                    news += 3.0 * math::exp(-(after as f64) / 4.0);
                    // Most of the surprise lands in the first minute, the rest in the next two.
                    let share = [0.6, 0.25, 0.15].get(after as usize).copied().unwrap_or(0.0);
                    shock = (shock.0 + usd * share, shock.1 + idx * share);
                } else if (-10..0).contains(&after) {
                    burst *= 0.7;
                    news += 0.8;
                }
            }
            out.push(Minute { t, pace, vol: pace * day_vol * burst, news, shock, week_start: false });
        }
        if weekday(date) == 1
            && let Some(m) = out.get_mut(first)
        {
            m.week_start = true;
        }
        day = next;
        done += 1;
    }
    out
}

/// Pull towards the script per minute: a half-life of about 25 minutes.
const PULL: f64 = 0.028;

pub fn generate(params: &GenerateParams, instrument: &Instrument) -> ApiResult<Generated> {
    if !(5..=260).contains(&params.days) {
        return Err(ApiError::invalid(format!("{} trading days were asked for.", params.days))
            .hint("Choose between 5 and 260 trading days."));
    }
    let start = params.start.unwrap_or(DEFAULT_START);
    if !(0..=calendar::LAST_MS - 400 * DAY).contains(&start) {
        return Err(ApiError::invalid("The first day is outside the years 1970 to 2198.").hint("Choose a recent date."));
    }
    if !(instrument.tick_size.is_finite() && instrument.tick_size > 0.0) {
        return Err(ApiError::invalid(format!("{} has no usable tick size.", instrument.symbol))
            .hint("Set a tick size above zero for this instrument."));
    }
    let m = market(instrument)?;

    // Every stream is seeded by name, so an instrument never changes because another one was generated.
    let stream = |label: &str| {
        let tag = label.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01B3));
        Rng::new(params.seed ^ tag)
    };
    let minutes = timeline(&mut stream("clock"), start, params.days);
    let mut plan = script::write(&mut stream(m.group.label()), &minutes);
    if m.group == script::Group::Yen {
        // A rising dollar tends to be a falling gold price, so part of gold's plan runs through the yen upside down.
        let gold = script::write(&mut stream(script::Group::Metals.label()), &minutes);
        plan.path.iter_mut().zip(&gold.path).for_each(|(y, g)| *y -= 0.3 * g);
    }
    let mut dollar = stream("dollar noise");
    let mut group = stream(&format!("noise {}", m.group.label()));
    let mut own = stream(&format!("noise {}", instrument.underlying));
    // Differences between two ways of trading the same thing: tiny in price, independent in volume and wicks.
    let mut venue = stream(&format!("venue {}", instrument.id));

    let own_weight = (1.0 - m.dollar * m.dollar - m.shared * m.shared).max(0.0).sqrt();
    // Gold has a fatter dollar exposure than the indices, which answer to their own part of the surprise.
    let index = m.group == script::Group::Indices;
    let open_now: Vec<bool> = open_flags(&instrument.hours, &minutes);
    let price = |x: f64| m.anchor * math::exp(m.sign * m.step * x);
    let tick = instrument.tick_size;
    let mut bars: Vec<Bar> = Vec::with_capacity(minutes.len());
    let (mut away, mut drift) = (0.0f64, 0.0f64);
    let mut last = plan.path.first().copied().unwrap_or(0.0);
    for (i, min) in minutes.iter().enumerate() {
        let tail = |r: &mut Rng| {
            let (z, u) = (r.normal(), r.f64());
            if u < 0.03 { 2.3 * z } else { z * 0.92 }
        };
        let (d, g, o) = (tail(&mut dollar), tail(&mut group), tail(&mut own));
        let slow = dollar.normal();
        if min.week_start && i > 0 {
            // The weekend gap: part fills as the noise is pulled back, part stays.
            let gap = (9.0 * (m.dollar * d + m.shared * g + own_weight * o)).clamp(-22.0, 22.0);
            away += 0.6 * gap;
            drift += 0.4 * gap;
            last += gap;
        }
        drift += 0.12 * min.vol * slow * m.dollar.signum() * m.dollar.abs().max(0.2);
        away += -PULL * away + 0.85 * min.vol * (m.dollar * d + m.shared * g + own_weight * o);
        let shock = if index { min.shock.1 } else { min.shock.0 * m.dollar.signum() };
        away += 0.8 * shock;
        drift += 0.2 * shock;
        let close = plan.path[i] + drift + away;

        // Highest and lowest point of a random walk between two known ends, drawn from their exact distribution.
        let sigma2 = (0.75 * min.vol).powi(2);
        let (u1, u2) = (1.0 - venue.f64(), 1.0 - venue.f64());
        let reach = |u: f64| ((close - last).powi(2) - 2.0 * sigma2 * math::ln(u)).sqrt();
        let (hi, lo) = ((last + close + reach(u1)) / 2.0, (last + close - reach(u2)) / 2.0);
        let (vz, sz) = (venue.normal(), venue.f64());
        if open_now[i] {
            let k = |x: f64| ((price(x) / tick).round() as i64).max(1);
            let (o, c, h, l) = (k(last), k(close), k(hi), k(lo));
            let moved = (close - last).abs() / (0.85 * min.pace);
            let volume = m.volume * math::pow(min.vol, 1.5) * (0.6 + 0.5 * moved.min(8.0)) * math::exp(0.35 * vz);
            let thin = (0.9 / min.pace.max(0.3)).clamp(0.85, 2.2);
            let spread = instrument.typical_spread_ticks.max(1) as f64 * thin * min.news * (0.85 + 0.3 * sz);
            bars.push(Bar {
                t: min.t,
                o,
                h: h.max(l).max(o.max(c)),
                l: l.min(h).min(o.min(c)),
                c,
                v: (volume.round() as i64).max(1),
                s: (spread.round() as i32).max(1),
            });
        }
        last = close;
    }
    let truth = checked_truth(&plan.waves, &minutes, &bars, m.sign);
    Ok(Generated { bars, truth })
}

fn open_flags(hours: &TradingHours, minutes: &[Minute]) -> Vec<bool> {
    let (Some(a), Some(b)) = (minutes.first(), minutes.last()) else { return vec![] };
    let spans = calendar::open_intervals(hours, a.t, b.t + MINUTE);
    let mut at = 0;
    minutes
        .iter()
        .map(|m| {
            while at < spans.len() && spans[at].1 <= m.t {
                at += 1;
            }
            spans.get(at).is_some_and(|s| s.0 <= m.t)
        })
        .collect()
}

/// Keeps a planned wave only when this instrument's own 15-minute bars show it. Noise, news or closed hours can
/// spoil a plan, and a wrong label would be worse than a missing one.
fn checked_truth(waves: &[script::Wave], minutes: &[Minute], bars: &[Bar], sign: f64) -> Vec<TruthWave> {
    let m15 = resample::resample(bars, Tf::M1, Tf::M15);
    let at = |i: usize| minutes.get(i).or(minutes.last()).map_or(0, |m| m.t);
    let mut out = Vec::new();
    for w in waves {
        let (setup, start, turn, low, end) = (at(w.setup), at(w.start), at(w.turn), at(w.correction), at(w.end));
        // Bars whose open lies in the range. All of the setup and the wave has to have traded, apart from a daily
        // break of one hour.
        let slice = |a: Ms, b: Ms| {
            let (i, j) = (m15.partition_point(|x| x.t < a), m15.partition_point(|x| x.t < b));
            &m15[i..j.max(i)]
        };
        let all = slice(setup, end);
        if (all.len() as i64) < (end - setup) / (15 * MINUTE) - 5 {
            continue;
        }
        let long = w.long == (sign > 0.0);
        // Read a short wave as a long one with the prices negated.
        let up = |p: i64| if long { p } else { -p };
        let top = |s: &[Bar]| s.iter().map(|b| up(if long { b.h } else { b.l })).max();
        let bottom = |s: &[Bar]| s.iter().map(|b| up(if long { b.l } else { b.h })).min();
        let closes = |s: &[Bar]| s.iter().map(|b| up(b.c)).max();
        let quarter = 15 * MINUTE;
        let (Some(swing), Some(origin), Some(broke), Some(peak), Some(final_top), Some(final_low), Some(held)) = (
            top(slice(setup, start - quarter)),
            bottom(slice(start - 2 * quarter, start + quarter)),
            closes(slice(start, turn + quarter)),
            top(slice(start, turn + quarter)),
            closes(slice(low, end + quarter)),
            bottom(slice(low, end + quarter)),
            bottom(slice(turn, low + quarter)),
        ) else {
            continue;
        };
        let leg = peak - origin;
        // Entering at the origin and leaving at the end has to pay in a genuine wave and lose in a decoy.
        let price = |t: Ms| bars.get(bars.partition_point(|b| b.t < t)).or(bars.last()).map_or(0, |b| up(b.c));
        let gain = price(end) - price(start);
        let shown = if w.genuine {
            // Broke, gave back a real part without losing the origin, then travelled beyond the first leg.
            let gave_back = (peak - held) as f64 / leg.max(1) as f64;
            gain > 0 && broke > swing && (0.25..0.85).contains(&gave_back) && final_top > peak + leg / 4
        } else {
            // Broke on a close, never got further, and ended up below where it began.
            gain < 0 && broke > swing && final_top <= peak + leg / 4 && final_low < origin
        };
        if shown && leg > 0 {
            let direction = if long { Direction::Long } else { Direction::Short };
            out.push(TruthWave { start, end, direction, genuine: w.genuine });
        }
    }
    out
}
