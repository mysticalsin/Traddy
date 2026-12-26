//! The phrases the reader knows, and what each one becomes.
use super::tokens::{Hit, Kind, Token, hit, timeframe};
use traddy_domain::*;

/// A setting outside the entry rules.
#[derive(Debug, Clone)]
pub enum Setting {
    Side(SideFilter),
    Entry(EntryRule),
    Stop(StopRule),
    Target(TargetRule),
    Risk(f64),
    Breakeven(f64),
    Trail(f64),
    TimeStop(u32),
    MaxTrades(u32),
}

#[derive(Debug, Clone)]
pub enum Found {
    /// `up` says which way the words point: above and highs are up, below and lows are down.
    Rule { when: Condition, up: Option<bool>, assumed: Option<&'static str> },
    Set(Setting),
    /// "within the last 6 bars": how old the event named before it may be.
    Window(u32),
}

/// Stands in until the clause says which bar length it means.
pub const TF_UNSET: Tf = Tf::M15;

const ABOVE: &str = "above|over|>|below|under|beneath|<";
const UP: &str = "above|over|>";
const BARS: &str = "bar|bars|candle|candles|period|periods";
const PER_DAY: &str = "day|daily";

/// Longest reading of the tokens that starts at the first one.
pub fn read(t: &[Token]) -> Option<(usize, Found)> {
    news(t).or_else(|| setting(t)).or_else(|| condition(t)).or_else(|| {
        let h = hit(t, &format!("within|in ?last|past|previous # {BARS}"))?;
        Some((h.len, Found::Window(count(h.nums.first())?)))
    })
}

/// Steps over an article in front of a name.
fn article(t: &[Token]) -> usize {
    hit(t, "the|a|an").map_or(0, |h| h.len)
}

fn count(x: Option<&f64>) -> Option<u32> {
    let x = *x?;
    (x.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&x)).then_some(x as u32)
}

fn rule(len: usize, when: Condition, up: Option<bool>, assumed: Option<&'static str>) -> Option<(usize, Found)> {
    Some((len, Found::Rule { when, up, assumed }))
}

fn news(t: &[Token]) -> Option<(usize, Found)> {
    const TRADES: &str = "trade|trades|trading|entries";
    const NEWS: &str = "news|events|releases|announcements";
    let minutes = format!("?no|avoid ?{TRADES} # m|min|mins|minute|minutes around|before|after|either ?side|and|or ?after|before ?any ?high|medium|low|red ?impact|folder {NEWS}");
    let plain = format!("no|avoid ?{TRADES} ?around|during|near|in ?any ?high|medium|low|red ?impact|folder {NEWS}");
    let (h, assumed) = match hit(t, &minutes) {
        Some(h) => (h, None),
        None => (hit(t, &plain)?, Some("News window: 30 minutes on each side, because the text gives none.")),
    };
    let n = if assumed.is_some() { 30 } else { count(h.nums.first())? };
    let one_way = |w: &str, other: &str| h.has(w) && !h.has(other) && !h.has("around|either");
    let when = Condition::NewsClear {
        minutes_before: if one_way("after", "before") { 0 } else { n },
        minutes_after: if one_way("before", "after") { 0 } else { n },
        min_impact: if h.has("low") {
            Impact::Low
        } else if h.has("medium") {
            Impact::Medium
        } else {
            Impact::High
        },
    };
    rule(h.len, when, None, assumed)
}

fn setting(t: &[Token]) -> Option<(usize, Found)> {
    let first = |patterns: &[&str]| patterns.iter().find_map(|p| hit(t, p));
    let num = |h: &Hit| h.nums.first().copied();
    let set = |h: Hit, s: Setting| Some((h.len, Found::Set(s)));
    if let Some(h) = first(&["both|either ways|directions|sides|way|direction|side", "buy|long|longs and|or|&|/ sell|short|shorts"]) {
        return set(h, Setting::Side(SideFilter::Both));
    }
    if let Some(h) = first(&["?move ?stop ?to break even|breakeven ?at|after|when ?price ?reaches # r", "?move ?stop ?to breakeven ?at|after # r"]) {
        let r = num(&h)?;
        return set(h, Setting::Breakeven(r));
    }
    if let Some(h) = first(&["trail|trailing ?stop ?loss ?by|at|with # ?x|times atr", "# ?x|times atr trail|trailing ?stop"]) {
        let k = num(&h)?;
        return set(h, Setting::Trail(k));
    }
    let bars = format!("time stop ?after|at # {BARS}");
    let exit = format!("exit|close ?trade|trades|position ?after # {BARS}");
    if let Some(h) = first(&[bars.as_str(), exit.as_str()]) {
        let n = count(h.nums.first())?;
        return set(h, Setting::TimeStop(n));
    }
    if let Some(h) = first(&[
        "?stop ?loss beyond|below|above|behind|under|stop ?loss ?beyond|below|above|behind|under ?wave|wave's correction",
        "stop ?loss ?beyond|below|above|behind|under ?wave|wave's correction",
    ]) && t.first().is_some_and(|x| x.kind == Kind::Word("stop".into()))
    {
        return set(h, Setting::Stop(StopRule::WaveCorrection { buffer_atr: 0.1 }));
    }
    if let Some(h) = first(&["stop ?loss beyond|below|above|behind|under|past ?last|recent|previous|latest swing ?low|high"]) {
        return set(h, Setting::Stop(StopRule::Swing { tf: TF_UNSET, buffer_atr: 0.1 }));
    }
    if let Some(h) = first(&["stop ?loss # ?x|times ?atr|average ?true ?range|ranges", "# ?x|times atr stop ?loss"])
        && h.has("atr|range|ranges")
    {
        let multiple = num(&h)?;
        return set(h, Setting::Stop(StopRule::Atr { tf: TF_UNSET, multiple }));
    }
    if let Some(h) = first(&["target|tp|take ?profit ?next|nearest level|resistance|support"])
        && h.has("next|nearest")
    {
        return set(h, Setting::Target(TargetRule::NextLevel { min_r: 1.5 }));
    }
    if let Some(h) = first(&["target|tp ?profit # r|times", "take profit # r", "profit target # r", "# r target|profit"]) {
        let r = num(&h)?;
        return set(h, Setting::Target(TargetRule::RMultiple { r }));
    }
    // Written as risk to reward: 1:2 and 2:1 both mean two units won for one risked.
    if let Some(h) = first(&["risk ?to reward ?ratio # : #", "reward ?to risk ?ratio # : #", "rr # : #", "# : # ?risk ?to|reward reward|rr|risk"]) {
        let (a, b) = (h.nums[0], h.nums[1]);
        let r = if a > 0.0 && b > 0.0 { (a / b).max(b / a) } else { 0.0 };
        return set(h, Setting::Target(TargetRule::RMultiple { r }));
    }
    if let Some(h) = first(&["risk|risking ?only # %|percent ?of ?equity|account|balance ?per|each|a ?trade", "# %|percent risk ?per|each|a ?trade"]) {
        let x = num(&h)?;
        return set(h, Setting::Risk(x));
    }
    let per_day = [
        format!("?no ?at ?max|maximum|most|more|up ?to|than|of # trade|trades|entries|signals ?a|per|each|every {PER_DAY}"),
        format!("one trade ?a|per|each|every {PER_DAY}"),
    ];
    if let Some(h) = first(&[&per_day[0], &per_day[1]]) {
        let n = count(h.nums.first())?;
        return set(h, Setting::MaxTrades(n));
    }
    if let Some(h) = first(&["enter|entry|buy|sell ?with market ?order|open", "market order|entry", "?enter|entry next bar|candle open", "?enter|entry next bar's|candle's open"]) {
        return set(h, Setting::Entry(EntryRule::Market {}));
    }
    for kind in ["limit", "stop"] {
        if let Some(h) = first(&[&format!("?enter|entry ?with|on|using {kind} order|entry # ?x|times atr ?above|below|better|away|beyond ?close")]) {
            let offset_atr = num(&h)?;
            let e = if kind == "limit" { EntryRule::Limit { offset_atr, expires_bars: 4 } } else { EntryRule::Stop { offset_atr, expires_bars: 4 } };
            return set(h, Setting::Entry(e));
        }
    }
    if let Some(h) = first(&["?go|only buy|buys|buying|long|longs ?only"]) {
        return set(h, Setting::Side(SideFilter::Long));
    }
    if let Some(h) = first(&["?go|only sell|sells|selling|short|shorts ?only"]) {
        return set(h, Setting::Side(SideFilter::Short));
    }
    None
}

fn condition(t: &[Token]) -> Option<(usize, Found)> {
    let first = |patterns: &[&str]| patterns.iter().find_map(|p| hit(t, p));
    let within = |len: usize| -> (usize, Option<u32>) {
        let h = hit(&t[len..], &format!("?with|in|within ?last|past|previous # {BARS} ?ago"));
        match h.as_ref().and_then(|h| count(h.nums.first())) {
            Some(n) => (len + h.map_or(0, |h| h.len), Some(n)),
            None => (len, None),
        }
    };
    let tf = TF_UNSET;
    if let Some(h) = first(&["?confirmed|genuine|full|real wave ?confirmed", "?confirmed icc ?confirmed"])
        && h.has("confirmed")
    {
        return rule(h.len, Condition::Wave { state: WaveState::WaveConfirmed }, None, None);
    }
    if let Some(h) = first(&["break|breaks structure", "break|breaks in|of ?market structure", "bos", "structure break|breaks"]) {
        let (len, n) = within(h.len);
        let assumed = n.is_none().then_some("Break of structure: it must be at most 3 bars old, because the text gives no limit.");
        return rule(len, Condition::BreakOfStructure { tf, within_bars: n.unwrap_or(3) }, None, assumed);
    }
    const CLOSES: &str = "close|closes|closed|closing|break|breaks|breaking|broke|goes|moves|trades";
    if let Some(h) = first(&[&format!("?{CLOSES} ?out {ABOVE}|through ?last|recent|previous|latest|most ?recent ?confirmed swing high|low")])
        && (h.has(UP) && h.has("high") || h.has("below|under|beneath|<") && h.has("low") || h.has("through"))
    {
        let (len, n) = within(h.len);
        return rule(len, Condition::BreakOfStructure { tf, within_bars: n.unwrap_or(1) }, Some(h.has("high")), None);
    }
    let channel = [
        format!("?{CLOSES} ?out ?{ABOVE} # {BARS}|day high|low|highs|lows"),
        format!("?{CLOSES} ?out ?{ABOVE} highest|lowest high|low|close ?in|over ?last|previous|past # {BARS}"),
        format!("# {BARS} breakout|channel"),
        "donchian ?channel ?breakout #".into(),
        "# donchian ?channel ?breakout".into(),
    ];
    if let Some(h) = first(&channel.each_ref().map(String::as_str)) {
        let length = count(h.nums.first())?;
        let up = if h.has("high|highs|highest") { Some(true) } else { h.has("low|lows|lowest").then_some(false) };
        if h.has("day") || (up == Some(true) && h.has("below|under")) || (up == Some(false) && h.has(UP)) || h.has("close") && h.has("highest|lowest") && !h.has("high|low") {
            return None;
        }
        return rule(h.len, Condition::Channel { tf, length }, up, None);
    }
    if let Some(h) = first(&["retrace|retraces|retracement|retraced|pullback|pulls|pull|correction ?back ?of|by ?between # ?% to|and|- # ?%"]) {
        let (a, b) = (h.nums[0], h.nums[1]);
        // 38 to 62 is percent; 0.38 to 0.62 is already a share.
        let k = if a.max(b) > 1.0 { 100.0 } else { 1.0 };
        let len = h.len + hit(&t[h.len..], "last|previous leg|move|swing|impulse").map_or(0, |h| h.len);
        return rule(len, Condition::Retrace { tf, min_frac: a / k, max_frac: b / k }, None, None);
    }
    if let Some((len, a)) = average(t) {
        let rest = &t[len..];
        if let Some(h) = hit(rest, &format!("cross|crosses|crossing|crossed {ABOVE}"))
            && let Some((n, b)) = average(&rest[h.len..])
        {
            // "20 crosses above 50" and "50 crosses below 20" say the same thing.
            let up = h.has(UP) == (a.1 < b.1);
            return cross(len + h.len + n, a, b, Some(up));
        }
        if let Some(h) = hit(rest, "and|& ?#") {
            let n = h.len - h.nums.len();
            if let Some((m, b)) = average(&rest[n..])
                && let Some(x) = hit(&rest[n + m..], "cross|crossover")
            {
                return cross(len + n + m + x.len, a, b, None);
            }
        }
    }
    if let Some(h) = first(&["# / # ema|sma|ma cross|crossover", "ema|sma|ma cross|crossover # / #"]) {
        let kind = if h.has("ema") { MaKind::Ema } else { MaKind::Sma };
        let (a, b) = (count(h.nums.first())?, count(h.nums.get(1))?);
        return cross(h.len, (kind, a), (kind, b), None);
    }
    if let Some(h) = first(&[&format!("?{CLOSES} {ABOVE}")]) {
        let up = Some(h.has(UP));
        let rest = &t[h.len..];
        let skip = article(rest);
        if let Some(v) = hit(&rest[skip..], "vwap|volume ?weighted ?average ?price").filter(|v| v.has("vwap|weighted")) {
            return rule(h.len + skip + v.len, Condition::VwapSide {}, up, None);
        }
        if let Some((n, (kind, length))) = average(rest) {
            return rule(h.len + n, Condition::MaSide { tf, kind, length }, up, None);
        }
        if h.has("close|closes|closed|closing|break|breaks|breaking|broke")
            && let Some((n, kind)) = level(rest)
        {
            return rule(h.len + n, reaction(kind, vec![TouchKind::Break], 1), up, None);
        }
        return None;
    }
    if let Some(h) = first(&["rsi ?# below|under|<|above|over|> #", "rsi ?# less|lower|greater|higher|more than #", "rsi ?# oversold|overbought"]) {
        let word = h.has("oversold|overbought");
        let (length, value) = match h.nums.as_slice() {
            [] => (14, None),
            [n] if word => (count(Some(n))?, None),
            [v] => (14, Some(*v)),
            [n, v, ..] => (count(Some(n))?, Some(*v)),
        };
        let below = h.has("below|under|<|less|lower|oversold");
        let value = value.unwrap_or(if below { 30.0 } else { 70.0 });
        let is = if below { Cmp::Below } else { Cmp::Above };
        let assumed = match (word, h.nums.len()) {
            (true, _) => Some("Oversold and overbought: RSI below 30 or above 70, with 14 bars unless the text says otherwise."),
            (false, 1) => Some("RSI length: 14 bars, because the text gives none."),
            _ => None,
        };
        return rule(h.len, Condition::Rsi { tf, length, is, value }, None, assumed);
    }
    const REACT: &str = "reject|rejects|rejected|rejecting|rejection|bounce|bounces|bouncing|retest|retests|retesting";
    if let Some(h) = first(&[&format!("?price {REACT} ?off|from|at|of|against")])
        && let Some((n, kind)) = level(&t[h.len..])
    {
        let kinds = if h.has("retest|retests|retesting") { vec![TouchKind::Retest] } else { vec![TouchKind::Rejection, TouchKind::WickOnly] };
        let (len, bars) = within(h.len + n);
        let assumed = bars.is_none().then_some("Level reaction: it must be at most 3 bars old, because the text gives no limit.");
        return rule(len, reaction(kind, kinds, bars.unwrap_or(3)), None, assumed);
    }
    if let Some(h) = first(&["volatility|atr rank|percentile ?between # to|and #"]) {
        return rule(h.len, Condition::AtrRank { tf, min_pct: h.nums[0], max_pct: h.nums[1] }, None, None);
    }
    if let Some(h) = first(&["efficiency ?ratio above|over|> #"]) {
        return rule(h.len, Condition::Efficiency { tf, length: 20, min: h.nums[0] }, None, Some("Efficiency length: 20 bars, because the text gives none."));
    }
    for (pattern, p) in [
        ("?bullish|bearish engulfing ?bar|candle|pattern", CandlePattern::Engulfing),
        ("?bullish|bearish strong ?bullish|bearish ?body|bar|candle ?bar|candle", CandlePattern::StrongBody),
        ("?bullish|bearish rejection wick|candle", CandlePattern::RejectionWick),
        ("?bullish|bearish pin|pinbar ?bar", CandlePattern::RejectionWick),
        ("inside bar|candle", CandlePattern::InsideBar),
    ] {
        if let Some(h) = hit(t, pattern) {
            let up = if h.has("bullish") { Some(true) } else { h.has("bearish").then_some(false) };
            return rule(h.len, Condition::Candle { tf, pattern: p }, up, None);
        }
    }
    sessions(t)
}

fn cross(len: usize, a: (MaKind, u32), b: (MaKind, u32), up: Option<bool>) -> Option<(usize, Found)> {
    if a.0 != b.0 {
        return None;
    }
    rule(len, Condition::MaCross { tf: TF_UNSET, kind: a.0, fast: a.1.min(b.1), slow: a.1.max(b.1) }, up, None)
}

fn reaction(kind: LevelKind, reactions: Vec<TouchKind>, within_bars: u32) -> Condition {
    Condition::LevelReaction { kinds: vec![kind], reactions, within_bars }
}

fn average(t: &[Token]) -> Option<(usize, (MaKind, u32))> {
    let skip = article(t);
    let t = &t[skip..];
    const NAME: &str = "ema|sma|ma|exponential|simple|moving";
    let h = hit(t, &format!("# ?{BARS} {NAME} ?moving|average ?average"))
        .or_else(|| hit(t, &format!("{NAME} ?moving|average ?average #")))
        // The second average of "20 EMA crosses above 50" may leave the name out only with the word average.
        .filter(|h| !h.has("exponential|simple|moving") || h.has("average"))?;
    let kind = if h.has("ema|exponential") { MaKind::Ema } else { MaKind::Sma };
    Some((skip + h.len, (kind, count(h.nums.first())?)))
}

fn level(t: &[Token]) -> Option<(usize, LevelKind)> {
    use LevelKind::*;
    let skip = article(t);
    let t = &t[skip..];
    const PRIOR: &str = "prior|previous|last|yesterday|yesterday's";
    for (pattern, high, low) in [
        (format!("{PRIOR} ?day|day's|daily high|low"), PriorDayHigh, PriorDayLow),
        (format!("{PRIOR} week|week's|weekly high|low"), PriorWeekHigh, PriorWeekLow),
        ("session high|low".into(), SessionHigh, SessionLow),
        ("?last|recent|previous swing high|low".into(), SwingHigh, SwingLow),
    ] {
        if let Some(h) = hit(t, &pattern) {
            return Some((skip + h.len, if h.has("high") { high } else { low }));
        }
    }
    hit(t, "?daily|day|day's|today's open")
        .filter(|h| h.len > 1)
        .map(|h| (skip + h.len, DayOpen))
        .or_else(|| hit(t, "round number|numbers|level|levels").map(|h| (skip + h.len, RoundNumber)))
}

fn sessions(t: &[Token]) -> Option<(usize, Found)> {
    use SessionName::*;
    let one = |t: &[Token]| -> Option<(usize, Vec<SessionName>)> {
        for (pattern, s) in [
            ("london new york|ny overlap", vec![LondonNewYork]),
            ("london and|/|& new|ny ?york overlap", vec![LondonNewYork]),
            ("overlap", vec![LondonNewYork]),
            ("london", vec![London, LondonNewYork]),
            ("new york", vec![LondonNewYork, NewYork]),
            ("ny", vec![LondonNewYork, NewYork]),
            ("asia|asian|tokyo", vec![Asia]),
        ] {
            if let Some(h) = hit(t, pattern) {
                let more = hit(&t[h.len..], "session|sessions|hours|trading|time").map_or(0, |m| m.len);
                return Some((h.len + more, s));
            }
        }
        None
    };
    let (mut len, mut names) = one(t)?;
    while let Some(h) = hit(&t[len..], "and|or|&|/")
        && let Some((n, more)) = one(&t[len + h.len..])
    {
        len += h.len + n;
        names.extend(more);
    }
    names.sort();
    names.dedup();
    rule(len, Condition::SessionIn { sessions: names }, None, None)
}

/// A bar length, and whether a word such as "on" ties it to the phrase before it.
pub fn bar_length(t: &[Token]) -> Option<(usize, Tf, bool)> {
    let tied = hit(t, "on|in|using").map_or(0, |h| h.len);
    // "on the 1 hour": step over the article.
    let skip = tied + usize::from(tied > 0 && hit(&t[tied..], "the|a").is_some());
    let (n, tf) = timeframe(&t[skip..])?;
    let more = hit(&t[skip + n..], "chart|timeframe|bar|bars|candle|candles").map_or(0, |h| h.len);
    Some((skip + n + more, tf, tied > 0))
}
