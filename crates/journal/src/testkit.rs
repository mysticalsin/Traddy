//! Trades with only the fields a test cares about.
use traddy_domain::*;

/// A planned, confirmed, stopped long that made `r` times a risk of 100.
pub fn trade(n: u32, entry_at: Ms, r: f64) -> Trade {
    let net = (r * 100.0 * 1e6) as i64;
    Trade {
        id: format!("t{n}"),
        source: TradeSource::Paper,
        provenance: Provenance::Imported,
        session_id: None,
        account_id: Some("a1".into()),
        dataset_id: None,
        instrument_id: "XAUUSD".into(),
        direction: Direction::Long,
        qty: 1.0,
        entry_at,
        entry_price: 2000.0,
        exit_at: entry_at + HOUR,
        exit_price: 2000.0 + r,
        stop_loss: Some(1999.0),
        take_profit: Some(2002.0),
        exit_reason: if r > 0.0 { ExitReason::Target } else { ExitReason::Stop },
        gross_micros: net,
        commission_micros: 0,
        net_micros: net,
        risk_micros: Some(100_000_000),
        r: Some(r),
        mae_r: Some(0.5),
        mfe_r: Some(r.max(0.2)),
        market_session: session_at(entry_at),
        regime: VolRegime::Normal,
        setup: Some("continuation".into()),
        wave_state: Some(WaveState::WaveConfirmed),
        evidence_score: None,
        news_minutes: Some(240),
        proposal_id: None,
        plan: Some(TradePlan { entry: Some(2000.0), stop: Some(1999.0), target: Some(2002.0), qty: Some(1.0), reason: "confirmed wave".into() }),
        tags: vec![],
        mistakes: vec![],
        note: String::new(),
        rating: None,
        playbook_id: None,
        screenshots: vec![],
        reviewed_at: None,
    }
}

/// `n` disciplined trades, two per weekday at 09:00 and 13:00 New York, winning 2 R every other time.
pub fn clean(n: u32) -> Vec<Trade> {
    let monday = utc(2026, 6, 1, 13, 0);
    (0..n)
        .map(|i| {
            let day = (i / 2) as i64;
            let at = monday + (day / 5 * 7 + day % 5) * DAY + (i % 2) as i64 * 4 * HOUR;
            trade(i, at, if i % 2 == 0 { 2.0 } else { -1.0 })
        })
        .collect()
}

pub fn no_filter() -> TradeFilter {
    TradeFilter {
        instruments: None,
        sources: None,
        market_sessions: None,
        setups: None,
        tags: None,
        mistakes: None,
        account_id: None,
        session_id: None,
        direction: None,
        outcome: None,
        from: None,
        to: None,
        text: None,
        unreviewed: None,
        playbooks: None,
    }
}
