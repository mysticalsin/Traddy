//! Pine Script v6 for a strategy: an indicator that marks and announces signals, and a strategy that backtests
//! them. Both use closed bars only, so a mark never moves or disappears.
mod conditions;
#[cfg(test)]
mod tests;

use crate::{describe, seal};
use conditions::{Builder, float, one_line, quote};
use traddy_domain::*;
use traddy_signals::SignalConfig;

const LIBRARY: &str = include_str!("library.pine");
const SECRET: &str = "PASTE-YOUR-SECRET";

pub fn to_pine(spec: &StrategySpec, instrument: &Instrument) -> PineExport {
    let mut spec = spec.clone();
    if spec.hash.is_empty() {
        spec.hash = seal::behaviour_hash(&spec);
    }
    let mut b = Builder::new(spec.base_tf);
    let rules = b.rule(&spec.entry_when, false);
    let sides = rules.map(|[l, s]| (l.yes, s.yes));
    if sides.is_none() {
        b.unsupported.push("None of the entry rules can be expressed, so the scripts never signal".into());
    }
    let prices = prices(&spec, &mut b);
    let mut notes = vec![
        format!("Use the scripts on a {} chart of {} with standard candles. On any other bar length they stop with an error.", spec.base_tf.label(), instrument.symbol),
        "Signals appear when a bar closes. The strategy fills at the next bar's open, so it does not trade at prices already gone.".into(),
        "The averages start from the first bar TradingView loads, so early signals can differ from Traddy's.".into(),
        "Traddy forgets half-formed swings after missing data and Pine does not, so swings next to a gap can differ.".into(),
        "4-hour and daily bars start where the TradingView symbol's session starts. Traddy starts them at 17:00 New York.".into(),
        "RSI in a market that has not moved at all is 50 in Traddy and may differ in Pine.".into(),
        "Spread is not known to Pine. The strategy's slippage setting stands in for half of it on each side.".into(),
        "The strategy switches TradingView's margin check off. Its default needs the full value of a position in cash and would silently skip most trades.".into(),
        "Management runs once per closed bar in the strategy script. The indicator marks every signal, also ones a daily limit would skip.".into(),
    ];
    if b.most_exports() > 127 {
        b.unsupported.push("More values from another bar length than TradingView allows in one request (127), so the scripts will not compile".into());
    }
    if !b.unsupported.is_empty() {
        notes.push("Alerts are switched off by default because rules are missing: this script's signals are not the strategy's signals.".into());
    }
    let core = core(&spec, instrument, &b, sides, &prices);
    let kind = |k: &str| format!("{} [{k}]", if spec.name.trim().is_empty() { "Traddy strategy" } else { spec.name.trim() });
    let indicator = format!(
        "{}indicator({}, overlay=true)\n{core}{}",
        header(&spec, instrument, &b.unsupported),
        quote(&kind("signals")),
        alerts()
    );
    let (commission, slippage) = costs(instrument);
    let strategy = format!(
        "{}strategy({}, overlay=true, initial_capital=100000, currency=currency.USD, default_qty_type=strategy.fixed, default_qty_value=1, pyramiding=0, margin_long=0, margin_short=0, calc_on_every_tick=false, process_orders_on_close=false, commission_type=strategy.commission.cash_per_contract, commission_value={commission}, slippage={slippage})\n{core}{}{}",
        header(&spec, instrument, &b.unsupported),
        quote(&kind("backtest")),
        orders(&spec),
        alerts()
    );
    PineExport { indicator, strategy, unsupported: b.unsupported, notes, alert_template: alert_template(&spec, instrument) }
}

/// Valid JSON with every field the alert endpoint reads. The scripts fill the zeros in themselves.
fn alert_template(spec: &StrategySpec, instrument: &Instrument) -> String {
    serde_json::json!({
        "event_id": format!("{}-0-long", short_hash(spec)),
        "strategy_id": spec.id,
        "strategy_hash": spec.hash,
        "instrument": instrument.id,
        "direction": "long",
        "bar_time": 0,
        "price": 0.0,
        "stop": 0.0,
        "target": 0.0,
        "secret": SECRET,
    })
    .to_string()
}

fn short_hash(spec: &StrategySpec) -> String {
    spec.hash.chars().take(12).collect()
}

fn header(spec: &StrategySpec, instrument: &Instrument, unsupported: &[String]) -> String {
    let mut out = format!(
        "//@version=6\n// {}, version {}, for {}\n// Strategy hash {}\n// Written by Traddy for research and paper trading. It places no real orders and is not advice.\n",
        one_line(&spec.name),
        spec.version,
        one_line(&instrument.symbol),
        one_line(&spec.hash)
    );
    if !unsupported.is_empty() {
        out += "// INCOMPLETE: these parts of the strategy are missing here, so its signals differ from Traddy's:\n";
        for u in unsupported {
            out += &format!("//   {}\n", one_line(u));
        }
    }
    out
}

struct Prices {
    lines: Vec<String>,
    stop_known: bool,
}

/// Entry, stop and target in whole ticks, with the same rounding as the Rust interpreter.
fn prices(spec: &StrategySpec, b: &mut Builder) -> Prices {
    let mut lines = vec!["close_ticks = math.round(close / syminfo.mintick)".to_string()];
    let atr = |b: &mut Builder, tf: Tf| b.value(tf, "ta.atr(14)");
    match spec.entry {
        EntryRule::Market {} => lines.extend(["long_entry = close_ticks".into(), "short_entry = close_ticks".into()]),
        EntryRule::Limit { offset_atr, .. } | EntryRule::Stop { offset_atr, .. } => {
            let limit = matches!(spec.entry, EntryRule::Limit { .. });
            let k = b.float("Entry distance in ATR", offset_atr);
            let a = atr(b, spec.base_tf);
            let room = format!("{k} * {a} / syminfo.mintick");
            let (l, s) = if limit { ("f_down(close_ticks -", "f_up(close_ticks +") } else { ("f_up(close_ticks +", "f_down(close_ticks -") };
            lines.extend([format!("long_entry = {l} {room})"), format!("short_entry = {s} {room})")]);
        }
    }
    let mut stop_known = true;
    match spec.stop {
        StopRule::Atr { tf, multiple } if tf >= spec.base_tf => {
            let k = b.float("Stop distance in ATR", multiple);
            let a = atr(b, tf);
            lines.push(format!("long_stop = f_down(long_entry - {k} * {a} / syminfo.mintick)"));
            lines.push(format!("short_stop = f_up(short_entry + {k} * {a} / syminfo.mintick)"));
        }
        StopRule::Swing { tf, buffer_atr } if tf >= spec.base_tf => {
            let k = b.float("Stop buffer in ATR", buffer_atr);
            let a = atr(b, tf);
            let (lo, hi) = (b.structure(tf, "lo"), b.structure(tf, "hi"));
            lines.push(format!("long_stop = f_down(math.round({lo} / syminfo.mintick) - {k} * {a} / syminfo.mintick)"));
            lines.push(format!("short_stop = f_up(math.round({hi} / syminfo.mintick) + {k} * {a} / syminfo.mintick)"));
        }
        _ => {
            stop_known = false;
            b.unsupported.push(format!("Stop {}. Without its stop no trade can be sized, so the scripts never signal", describe::stop(&spec.stop)));
            lines.extend(["float long_stop = na".into(), "float short_stop = na".into()]);
        }
    }
    let (TargetRule::RMultiple { r } | TargetRule::NextLevel { min_r: r }) = spec.target;
    if matches!(spec.target, TargetRule::NextLevel { .. }) {
        b.unsupported.push(format!("Target at the next level. The scripts use {}R instead", describe::num(r)));
    }
    let r = b.float("Target in R", r);
    lines.push(format!("long_target = long_entry + math.max(f_up({r} * (long_entry - long_stop)), 1)"));
    lines.push(format!("short_target = short_entry - math.max(f_up({r} * (short_stop - short_entry)), 1)"));
    Prices { lines, stop_known }
}

fn library(b: &Builder) -> String {
    let mut out = String::new();
    for part in LIBRARY.split("// @").skip(1) {
        if let Some((name, code)) = part.split_once('\n')
            && b.uses.contains(name.trim())
        {
            out += code.trim_end();
            out += "\n\n";
        }
    }
    out
}

fn core(spec: &StrategySpec, instrument: &Instrument, b: &Builder, sides: Option<(String, String)>, p: &Prices) -> String {
    let incomplete = !b.unsupported.is_empty();
    let mut out = String::from("\n// Settings\n");
    out += &b.inputs.join("\n");
    if b.needs_structure() {
        // The scripts have no access to approved rule cards, so the built-in swing size is the starting value.
        let c = SignalConfig::draft();
        out += &format!(
            "\nswing_left = input.int({}, \"Bars before a swing\", minval=1)\nswing_right = input.int({}, \"Bars after a swing\", minval=1)",
            c.swing_left, c.swing_right
        );
    }
    let label = if incomplete { "Send alerts although rules are missing" } else { "Send alerts" };
    out += &format!("\nsend_alerts = input.bool({}, \"{label}\")\nsecret = input.string(\"{SECRET}\", \"Alert secret\")\n\n", !incomplete);
    out += &format!(
        "if timeframe.in_seconds() != {}\n    runtime.error(\"This script only works on a {} chart.\")\n\n",
        spec.base_tf.minutes() * 60,
        spec.base_tf.label()
    );
    out += &library(b);
    out += &b.blocks();
    out += "// Rules. Each is written for longs and mirrored for shorts.\n";
    out += &b.rules.join("\n");
    out += "\n\n// Prices, in ticks\n";
    out += &p.lines.join("\n");
    let (long, short) = sides.unwrap_or(("false".into(), "false".into()));
    let on = |side: SideFilter, code: String| if spec.side == SideFilter::Both || spec.side == side { code } else { "false".into() };
    out += &format!(
        "\n\n// Only closed bars count, and two answers at once are no answer.\nlong_ok = {}\nshort_ok = {}\nlong_signal = barstate.isconfirmed and long_ok and not short_ok and long_entry - long_stop >= 2 and long_stop > 0\nshort_signal = barstate.isconfirmed and short_ok and not long_ok and short_stop - short_entry >= 2 and short_target > 0\n",
        on(SideFilter::Long, long),
        on(SideFilter::Short, short)
    );
    if !p.stop_known {
        out += "// Neither can be true while the stop above is missing.\n";
    }
    out += "signal_entry = (long_signal ? long_entry : short_signal ? short_entry : na) * syminfo.mintick
signal_stop = (long_signal ? long_stop : short_signal ? short_stop : na) * syminfo.mintick
signal_target = (long_signal ? long_target : short_signal ? short_target : na) * syminfo.mintick

plotshape(long_signal, \"Long\", shape.triangleup, location.belowbar, color.teal, size=size.small)
plotshape(short_signal, \"Short\", shape.triangledown, location.abovebar, color.orange, size=size.small)
plot(signal_entry, \"Entry\", color.gray, 2, plot.style_cross)
plot(signal_stop, \"Stop\", color.red, 2, plot.style_cross)
plot(signal_target, \"Target\", color.green, 2, plot.style_cross)
";
    if incomplete {
        out += &format!(
            "\nvar label warning = na\nif barstate.islast\n    label.delete(warning)\n    warning := label.new(bar_index, high, \"INCOMPLETE: {} part(s) of this strategy are missing.\\nSee the comments at the top of the script.\", color=color.red, textcolor=color.white)\n",
            b.unsupported.len()
        );
    }
    // Every piece of text is a literal here, so nothing a person typed can end the string early.
    let json = |s: &str| serde_json::to_string(&one_line(s)).unwrap_or_default().replace('\\', "\\\\").replace('\'', "\\'");
    let digits = if instrument.price_decimals == 0 { "0".into() } else { format!("0.{}", "0".repeat(instrument.price_decimals as usize)) };
    out += &format!(
        "\n// The JSON message Traddy accepts\nf_price(float x) => str.tostring(x, \"{digits}\")\nf_message(string direction) =>\n    string bar_time = str.tostring(time, \"0\")\n    '{{\"event_id\":\"{}-' + bar_time + '-' + direction + '\",\"strategy_id\":{},\"strategy_hash\":{},\"instrument\":{},\"direction\":\"' + direction + '\",\"bar_time\":' + bar_time + ',\"price\":' + f_price(signal_entry) + ',\"stop\":' + f_price(signal_stop) + ',\"target\":' + f_price(signal_target) + ',\"secret\":\"' + secret + '\"}}'\n",
        short_hash(spec),
        json(&spec.id),
        json(&spec.hash),
        json(&instrument.id)
    );
    out
}

fn alerts() -> &'static str {
    "\nif send_alerts and long_signal\n    alert(f_message(\"long\"), alert.freq_once_per_bar_close)\nif send_alerts and short_signal\n    alert(f_message(\"short\"), alert.freq_once_per_bar_close)\n"
}

/// Commission per traded unit and slippage in ticks. TradingView counts futures in contracts and everything
/// else in units of the thing itself, where Traddy counts lots.
fn costs(i: &Instrument) -> (String, i64) {
    let units = match i.kind {
        InstrumentKind::Future => 1.0,
        _ if i.tick_size > 0.0 && i.tick_value_micros > 0 => i.tick_value_micros as f64 / 1e6 / i.tick_size,
        _ => 1.0,
    };
    let per_unit = i.commission_micros as f64 / 1e6 / units;
    (float((per_unit * 1e6).round() / 1e6), (i.typical_spread_ticks.max(0) + 1) / 2)
}

fn orders(spec: &StrategySpec) -> String {
    let m = &spec.management;
    let mut out = format!("\n// Orders. Everything below only ever simulates.\nrisk_pct = input.float({}, \"Risk per trade in percent\", minval=0)\n", float(spec.risk_pct));
    let mut room = "strategy.position_size == 0".to_string();
    if let Some(n) = m.max_trades_per_day {
        out += &format!(
            "max_trades = input.int({n}, \"Most trades per day\", minval=1)\n// The trading day starts at 17:00 New York.\ntrading_day = dayofmonth(time_close + 7 * 3600000, \"America/New_York\")\nvar int trades_today = 0\nif trading_day != trading_day[1]\n    trades_today := 0\n"
        );
        room += " and trades_today < max_trades";
    }
    let (order, expires) = match spec.entry {
        EntryRule::Market {} => ("", None),
        EntryRule::Limit { expires_bars, .. } => (", limit=signal_entry", Some(expires_bars)),
        EntryRule::Stop { expires_bars, .. } => (", stop=signal_entry", Some(expires_bars)),
    };
    if let Some(n) = expires {
        out += &format!("keep_bars = input.int({n}, \"Bars the entry order is kept\", minval=1)\n");
    }
    out += "var float live_stop = na\nvar float live_target = na\nvar float start_risk = na\nvar int signal_bar = na\n";
    out += &format!("if (long_signal or short_signal) and {room}\n    strategy.cancel_all()\n");
    out += "    live_stop := signal_stop\n    live_target := signal_target\n    start_risk := math.abs(signal_entry - signal_stop)\n    signal_bar := bar_index\n";
    if m.max_trades_per_day.is_some() {
        out += "    trades_today += 1\n";
    }
    out += "    float units = strategy.convert_to_symbol(strategy.equity * risk_pct / 100) / (start_risk * syminfo.pointvalue)\n";
    out += &format!("    if long_signal\n        strategy.entry(\"Long\", strategy.long, units{order})\n    else\n        strategy.entry(\"Short\", strategy.short, units{order})\n");
    if expires.is_some() {
        out += "if strategy.position_size == 0 and bar_index - signal_bar >= keep_bars\n    strategy.cancel_all()\n";
    }
    if let Some(r) = m.breakeven_at_r {
        out += &format!("breakeven_r = input.float({}, \"Stop to breakeven at R\", minval=0)\n", float(r));
    }
    if let Some(k) = m.trail_atr {
        out += &format!("trail_atr = input.float({}, \"Trailing stop in ATR\", minval=0)\ntrail_range = ta.atr(14)\n", float(k));
    }
    if m.breakeven_at_r.is_some() || m.trail_atr.is_some() {
        out += "if barstate.isconfirmed and strategy.position_size != 0\n    float side = math.sign(strategy.position_size)\n    float better = live_stop\n";
        if m.breakeven_at_r.is_some() {
            out += "    if (close - strategy.position_avg_price) * side >= breakeven_r * start_risk\n        better := side > 0 ? math.max(better, strategy.position_avg_price) : math.min(better, strategy.position_avg_price)\n";
        }
        if m.trail_atr.is_some() {
            out += "    better := side > 0 ? math.max(better, close - trail_atr * trail_range) : math.min(better, close + trail_atr * trail_range)\n";
        }
        out += "    live_stop := better\n";
    }
    if let Some(n) = m.time_stop_bars {
        out += &format!(
            "time_stop = input.int({n}, \"Time stop in bars\", minval=1)\nif strategy.position_size != 0 and bar_index - strategy.opentrades.entry_bar_index(strategy.opentrades - 1) + 1 >= time_stop\n    strategy.close_all(\"Time stop\")\n"
        );
    }
    out += "strategy.exit(\"Long exit\", \"Long\", stop=live_stop, limit=live_target)\nstrategy.exit(\"Short exit\", \"Short\", stop=live_stop, limit=live_target)\n";
    out
}
