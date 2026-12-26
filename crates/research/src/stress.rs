//! The same strategy under worse (and one better) assumptions about execution.
use traddy_domain::*;

pub struct Stress {
    pub name: &'static str,
    pub detail: &'static str,
    pub costs: BrokerConfig,
    pub spread_factor: i32,
}

/// Name of the variant the promotion gate looks at.
pub const BOTH: &str = "All costs together";

pub fn variants(base: &BrokerConfig) -> Vec<Stress> {
    // Tripling zero would test nothing.
    let slippage = base.slippage_ticks.max(1).saturating_mul(3);
    let plain = |name, detail, costs, spread_factor| Stress { name, detail, costs, spread_factor };
    vec![
        plain("Double spread", "Every spread is twice as wide.", base.clone(), 2),
        plain("Triple slippage", "Market and stop fills slip three times as far.", BrokerConfig { slippage_ticks: slippage, ..base.clone() }, 1),
        plain(
            "One extra bar of delay",
            "Orders reach the market one bar later.",
            BrokerConfig { latency_bars: base.latency_bars.max(1).saturating_add(1), ..base.clone() },
            1,
        ),
        plain(
            BOTH,
            "Double spread, triple slippage and double commission at once.",
            BrokerConfig { slippage_ticks: slippage, commission_factor: base.commission_factor * 2.0, ..base.clone() },
            2,
        ),
        plain(
            "Target first (optimistic bound)",
            "When one bar touches both stop and target, the target counts. This is the best case, not a forecast.",
            BrokerConfig { ambiguous_bar: AmbiguousBar::TargetFirst, ..base.clone() },
            1,
        ),
    ]
}
