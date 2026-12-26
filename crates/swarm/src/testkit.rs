//! A clean, confirmed long wave built by hand. Tests break one fact at a time.
use crate::Case;
use traddy_domain::*;

pub const NOW: Ms = 1_780_000_000_000;

pub struct Desk {
    pub instrument: Instrument,
    pub market: MarketState,
    pub risk: RiskDecision,
    pub precedents: Vec<RecallHit>,
    pub beliefs: Vec<NewsHypothesis>,
    pub direction: Direction,
    pub entry: f64,
    pub stop: f64,
    pub target: f64,
}

impl Desk {
    pub fn case(&self) -> Case<'_> {
        Case {
            at: NOW,
            instrument: &self.instrument,
            market: &self.market,
            direction: Some(self.direction),
            entry: Some(self.entry),
            stop: Some(self.stop),
            target: Some(self.target),
            risk: Some(&self.risk),
            precedents: &self.precedents,
            beliefs: &self.beliefs,
        }
    }
    pub fn opinion(&self, role: ReviewerRole) -> Opinion {
        crate::review(&self.case(), "r", NOW).opinions.into_iter().find(|o| o.role == role).unwrap()
    }
}

pub fn level(kind: LevelKind, price: f64) -> Level {
    Level { id: format!("{price}"), kind, price, tf: None, created_at: NOW - DAY, touches: vec![], status: LevelStatus::Fresh, invalidated_at: None, strength: 0.8, label: "Prior day high".into() }
}

pub fn past(n: usize, wins: usize) -> Vec<RecallHit> {
    (0..n)
        .map(|k| RecallHit {
            item: MemoryItem {
                id: format!("m{k}"),
                bank: Bank::PaperTrades,
                text: "account 12345 held".into(),
                known_at: NOW - DAY,
                created_at: NOW - DAY,
                instrument_id: Some("gold".into()),
                tf: None,
                market_session: None,
                regime: None,
                direction: Some(Direction::Long),
                rule: None,
                source_ref: None,
                confidence: 1.0,
                outcome_r: Some(if k < wins { 2.0 } else { -1.0 }),
                outcome_known_at: Some(NOW - HOUR),
                tags: vec![],
                status: None,
            },
            score: 1.0,
            lexical: 1.0,
            vector: 1.0,
            freshness: 1.0,
            why: String::new(),
            outcome_hidden: false,
        })
        .collect()
}

pub fn news(title: &str, at: Ms) -> NewsRef {
    NewsRef { event_id: title.into(), at, title: title.into(), impact: Impact::High, currency: "USD".into() }
}

pub fn row(group: EvidenceGroup, verdict: EvidenceVerdict) -> EvidenceItem {
    EvidenceItem { group, verdict, strength: 0.8, summary: format!("{group:?}"), details: vec![], rule_ids: vec![], observed_at: NOW, mandatory: matches!(group, EvidenceGroup::Wave | EvidenceGroup::DataQuality), merged: vec![] }
}

pub fn desk() -> Desk {
    let instrument = Instrument {
        id: "gold".into(),
        symbol: "XAUUSD".into(),
        name: "Gold".into(),
        kind: InstrumentKind::Cfd,
        underlying: "gold".into(),
        quote_ccy: "USD".into(),
        tick_size: 0.01,
        price_decimals: 2,
        qty_label: "lots".into(),
        qty_step: 0.01,
        min_qty: 0.01,
        max_qty: 50.0,
        tick_value_micros: 10_000,
        convert_by_price: false,
        commission_micros: 0,
        typical_spread_ticks: 20,
        hours: TradingHours { zone: Zone::NewYork, week_open_min: 1080, week_close_min: 1020, break_start_min: None, break_end_min: None },
        aliases: vec![],
        not_equivalent: vec![],
        verified_at: None,
        note: None,
    };
    let leg = WaveLeg {
        direction: Direction::Long,
        origin_t: NOW - 6 * HOUR,
        origin_price: 2_000.0,
        broken_swing_t: NOW - 5 * HOUR,
        broken_swing_price: 2_010.0,
        indication_at: NOW - 3 * HOUR,
        indication_close: 2_012.0,
        extreme_t: NOW - 3 * HOUR,
        extreme_price: 2_014.0,
        correction_t: Some(NOW - HOUR),
        correction_price: Some(2_008.0),
        retrace_frac: Some(0.43),
        trigger_price: Some(2_011.0),
        confirmed_at: Some(NOW),
        confirmed_close: Some(2_012.0),
        invalidation_price: 2_000.0,
        expires_at: Some(NOW + HOUR),
    };
    let structure = |tf, trend| TfStructure { tf, trend, last_high: None, last_low: None, efficiency: Some(0.5), ema_fast: Some(2.0), ema_slow: Some(1.0), atr: Some(3.0) };
    use EvidenceGroup::*;
    use EvidenceVerdict::*;
    let items = vec![row(Structure, Supports), row(LevelReaction, Supports), row(Wave, Supports), row(SessionLiquidity, Neutral), row(NewsRegime, Supports), row(DataQuality, Supports)];
    let market = MarketState {
        schema: 1,
        dataset_id: "d".into(),
        instrument_id: "gold".into(),
        provenance: Provenance::Imported,
        event_time: NOW,
        ingested_at: NOW,
        price: Some(2_012.0),
        change_day_pct: Some(0.4),
        quality: FeedQuality { status: FeedStatus::Fresh, age_ms: Some(0), note: String::new() },
        structure: vec![structure(Tf::H4, Trend::Up), structure(Tf::H1, Trend::Up), structure(Tf::M15, Trend::Up)],
        levels: vec![],
        wave: WaveSnapshot { state: WaveState::WaveConfirmed, direction: Some(Direction::Long), since: NOW, leg: Some(leg), transitions: vec![], abstain_reasons: vec![], rejected: vec![], next: "Decide.".into(), unapproved_rules: vec![] },
        evidence: EvidenceMatrix { at: NOW, direction: Some(Direction::Long), items, score: 4.0, supports: 5, opposes: 0, missing: 0, vetoes: vec![], contrary: vec![], outcome: DecisionWord::Candidate },
        liquidity: Liquidity { spread: Some(0.2), spread_ticks: Some(20), spread_ratio: Some(1.0), volume_ratio: None, label: String::new() },
        volatility: Volatility { atr: Some(3.0), rank_pct: Some(50.0), regime: VolRegime::Normal },
        session: SessionInfo { name: SessionName::London, started_at: None, ends_at: None },
        news: NewsContext { next: None, last: None, blackout: false, note: String::new(), calendar_covers: true },
        correlations: vec![],
        uncertainty: vec![],
        decision: Decision { word: DecisionWord::Candidate, headline: String::new(), reasons: vec![] },
    };
    let risk = RiskDecision {
        allowed: true,
        at: NOW,
        checks: vec![RiskCheck { id: "loss".into(), label: "Loss per trade".into(), status: CheckStatus::Pass, value: Some(77_777.0), limit: Some(88_888.0), unit: "micros".into(), message: "ok".into() }],
        reasons: vec![],
        risk_micros: Some(77_777),
        est_cost_micros: None,
        limits_hash: "limits-hash".into(),
    };
    Desk { instrument, market, risk, precedents: vec![], beliefs: vec![], direction: Direction::Long, entry: 2_012.0, stop: 2_007.0, target: 2_022.0 }
}
