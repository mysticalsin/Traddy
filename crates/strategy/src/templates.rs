//! Starting points. Each one is complete and different enough to teach something; none is advice.
use crate::seal;
use traddy_domain::*;

const EXAMPLE: &str = "An example to study and change, not trading advice.";

fn rule(id: &str, when: Condition) -> Rule {
    Rule { id: id.into(), when, cite: None, note: None }
}

struct Parts {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    base_tf: Tf,
    rules: Vec<Rule>,
    stop: StopRule,
    target: TargetRule,
    management: Management,
}

fn build(p: Parts, now: Ms) -> StrategySpec {
    seal::seal(
        StrategySpec {
            id: p.id.into(),
            name: p.name.into(),
            version: 1,
            status: StrategyStatus::Draft,
            description: format!("{} {EXAMPLE}", p.description),
            side: SideFilter::Both,
            base_tf: p.base_tf,
            entry_when: rule("all", Condition::All { rules: p.rules }),
            entry: EntryRule::Market {},
            stop: p.stop,
            target: p.target,
            management: p.management,
            risk_pct: 0.5,
            notes: String::new(),
            parent: None,
            created_at: now,
            updated_at: now,
            hash: String::new(),
        },
        now,
    )
}

pub const NO_MANAGEMENT: Management = Management { breakeven_at_r: None, trail_atr: None, time_stop_bars: None, max_trades_per_day: None };

pub fn templates(now: Ms) -> Vec<StrategySpec> {
    use Condition::*;
    use SessionName::*;
    let wave = Parts {
        id: "tpl-wave",
        name: "Wave with the trend",
        description: "Waits for a full wave: a bar body closes beyond a swing, price corrects, then it continues. \
                      The 1-hour average must agree. The stop goes beyond the correction and the target is twice the risk.",
        base_tf: Tf::M5,
        rules: vec![
            rule("wave", Wave { state: WaveState::WaveConfirmed }),
            rule("aligned", MaSide { tf: Tf::H1, kind: MaKind::Ema, length: 20 }),
        ],
        stop: StopRule::WaveCorrection { buffer_atr: 0.1 },
        target: TargetRule::RMultiple { r: 2.0 },
        management: Management { max_trades_per_day: Some(3), ..NO_MANAGEMENT },
    };
    let trend = Parts {
        id: "tpl-trend",
        name: "Moving-average trend follower",
        description: "Enters when the 20-bar average crosses the 50-bar average on 15 minutes and price is on the same side \
                      of the 50-bar average on 1 hour. A trailing stop lets winners run.",
        base_tf: Tf::M15,
        rules: vec![
            rule("cross", MaCross { tf: Tf::M15, kind: MaKind::Ema, fast: 20, slow: 50 }),
            rule("bigger-trend", MaSide { tf: Tf::H1, kind: MaKind::Ema, length: 50 }),
        ],
        stop: StopRule::Atr { tf: Tf::M15, multiple: 2.0 },
        target: TargetRule::RMultiple { r: 4.0 },
        management: Management { trail_atr: Some(3.0), ..NO_MANAGEMENT },
    };
    let breakout = Parts {
        id: "tpl-breakout",
        name: "London range breakout",
        description: "During London, enters when a strong 15-minute bar closes outside the range of the seven hours before it. \
                      The trade is closed after eight hours if neither stop nor target is reached.",
        base_tf: Tf::M15,
        rules: vec![
            rule("london", SessionIn { sessions: vec![London] }),
            rule("range-break", Channel { tf: Tf::M15, length: 28 }),
            rule("strong-bar", Candle { tf: Tf::M15, pattern: CandlePattern::StrongBody }),
        ],
        stop: StopRule::Atr { tf: Tf::M15, multiple: 1.5 },
        target: TargetRule::RMultiple { r: 2.0 },
        management: Management { time_stop_bars: Some(32), max_trades_per_day: Some(1), ..NO_MANAGEMENT },
    };
    let reversion = Parts {
        id: "tpl-reversion",
        name: "RSI return to the middle",
        description: "In markets that go sideways, buys when RSI is low and sells when it is high. A trending market is \
                      left alone, because low can always go lower there.",
        base_tf: Tf::M15,
        rules: vec![
            rule("stretched", Rsi { tf: Tf::M15, length: 14, is: Cmp::Below, value: 30.0 }),
            rule("sideways", Not { rule: Box::new(rule("trending", Efficiency { tf: Tf::H1, length: 20, min: 0.35 })) }),
        ],
        stop: StopRule::Atr { tf: Tf::M15, multiple: 1.5 },
        target: TargetRule::RMultiple { r: 1.5 },
        management: Management { time_stop_bars: Some(24), ..NO_MANAGEMENT },
    };
    let level = Parts {
        id: "tpl-level",
        name: "Rejection at yesterday's extreme",
        description: "Buys after price tests the previous day's low and is pushed back above it, sells the mirror image at the \
                      previous day's high. Only while London or New York is open.",
        base_tf: Tf::M15,
        rules: vec![
            rule(
                "rejection",
                LevelReaction {
                    kinds: vec![LevelKind::PriorDayLow, LevelKind::PriorWeekLow],
                    reactions: vec![TouchKind::Rejection, TouchKind::WickOnly],
                    within_bars: 2,
                },
            ),
            rule("open-market", SessionIn { sessions: vec![London, LondonNewYork, NewYork] }),
        ],
        stop: StopRule::Swing { tf: Tf::M15, buffer_atr: 0.5 },
        target: TargetRule::NextLevel { min_r: 1.5 },
        management: Management { breakeven_at_r: Some(1.0), max_trades_per_day: Some(2), ..NO_MANAGEMENT },
    };
    [wave, trend, breakout, reversion, level].into_iter().map(|p| build(p, now)).collect()
}
