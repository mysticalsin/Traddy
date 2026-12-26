//! Prices in sentences.
use traddy_domain::*;

/// `4,012.30`
pub(crate) fn price(inst: &Instrument, ticks: i64) -> String {
    price_f(inst, inst.to_price(ticks))
}

pub(crate) fn price_f(inst: &Instrument, value: f64) -> String {
    let s = format!("{:.*}", inst.price_decimals.min(12) as usize, value);
    let split = s.find('.').unwrap_or(s.len());
    let (whole, rest) = s.split_at(split);
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out + rest
}

/// `5-minute`, `1-hour`
pub(crate) fn tf_word(tf: Tf) -> String {
    match tf.minutes() {
        m if m < 60 => format!("{m}-minute"),
        m if m < 1440 => format!("{}-hour", m / 60),
        _ => "daily".into(),
    }
}

/// The word for "beyond" in a direction.
pub(crate) fn beyond(d: Direction) -> &'static str {
    match d {
        Direction::Long => "above",
        Direction::Short => "below",
    }
}

pub(crate) fn side_word(d: Direction) -> &'static str {
    match d {
        Direction::Long => "bullish",
        Direction::Short => "bearish",
    }
}
