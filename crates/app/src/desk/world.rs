//! The session's only way out: what it reads from the store while running, and what it leaves there.
//!
//! When a session is worked out again from its log nothing is written, and what was read the first time is read
//! back exactly as it was then.
use super::core::Setup;
use super::record::*;
use crate::App;
use std::sync::Arc;
use traddy_domain::*;

pub(crate) struct World<'a> {
    pub app: &'a mut App,
    /// Real time, for what is saved.
    pub now: Ms,
    /// False while replaying the log.
    pub first_time: bool,
}

impl World<'_> {
    /// Similar past cases known at `clock`, and the trader's beliefs about news for this instrument.
    pub fn inputs(&mut self, setup: &Setup, proposal: &str, clock: Ms, market: &MarketState, direction: Direction) -> ApiResult<Inputs> {
        if !self.first_time {
            return self.app.need("session_inputs", "record of review facts", proposal);
        }
        let blind = setup.config.blind;
        let ask = RecallParams {
            query: if direction == Direction::Long { "long wave" } else { "short wave" }.into(),
            banks: Some(vec![Bank::WaveExamples, Bank::Counterexamples, Bank::PaperTrades, Bank::RejectedSetups]),
            as_of: Some(clock),
            instrument_id: Some(setup.instrument.id.clone()),
            market_session: Some(market.session.name),
            regime: Some(market.volatility.regime),
            direction: Some(direction),
            limit: Some(40),
        };
        let mut precedents = self.app.memory()?.recall(&ask, "precedents", clock).hits;
        let mut beliefs: Vec<NewsHypothesis> = self.app.all("beliefs")?;
        beliefs.retain(|b| b.instrument_id == setup.instrument.id && !blind);
        if blind {
            for h in &mut precedents {
                h.item.instrument_id = None;
                h.item.text = "A past case.".into();
                h.item.source_ref = None;
                h.item.tags.clear();
            }
        }
        let inputs = Inputs { precedents, beliefs };
        self.app.save("session_inputs", proposal, &inputs)?;
        Ok(inputs)
    }

    /// The review stays readable after its proposal is gone. A blind session's would show the market and its dates.
    pub fn review(&mut self, setup: &Setup, r: &SwarmReview) -> ApiResult<()> {
        if !self.first_time || setup.config.blind {
            return Ok(());
        }
        self.app.save("reviews", &r.id, &SwarmReview { created_at: self.now, ..r.clone() })
    }

    /// A closed trade goes to the journal and to memory. Its result can be recalled only from its exit on.
    pub fn trade(&mut self, setup: &Setup, t: &Trade) -> ApiResult<()> {
        if !self.first_time {
            return Ok(());
        }
        self.app.save("trades", &t.id, t)?;
        let side = if t.direction == Direction::Long { "long" } else { "short" };
        let what = t.setup.clone().unwrap_or_else(|| "manual".into());
        self.app.remember(MemoryItem {
            id: format!("mem-{}", t.id),
            bank: Bank::PaperTrades,
            text: format!("Paper trade: {side} {}, {what} setup, {} session, {} volatility.", setup.instrument.symbol, words(&t.market_session), words(&t.regime)),
            known_at: t.entry_at,
            created_at: self.now,
            instrument_id: Some(t.instrument_id.clone()),
            tf: Some(setup.tf),
            market_session: Some(t.market_session),
            regime: Some(t.regime),
            direction: Some(t.direction),
            rule: None,
            source_ref: Some(t.id.clone()),
            confidence: 1.0,
            outcome_r: t.r,
            outcome_known_at: Some(t.exit_at),
            tags: vec!["paper".into(), format!("setup:{what}")],
            status: None,
        })
    }

    pub fn news(&self, hash: &str) -> ApiResult<Arc<NewsIndex>> {
        let refs: Vec<NewsRef> = self.app.need("session_facts", "saved release schedule", hash)?;
        // The ledger covers the time from its first to its last entry.
        let covers = refs.iter().map(|r| r.at).min().zip(refs.iter().map(|r| r.at).max());
        Ok(Arc::new(NewsIndex::new(refs, covers)))
    }

    pub fn account(&self, hash: Option<&str>) -> ApiResult<Option<Arc<AccountFacts>>> {
        hash.map(|h| self.app.need("session_facts", "saved funded account", h).map(Arc::new)).transpose()
    }
}

pub(crate) fn review_id(proposal_id: &str) -> String {
    format!("review-{proposal_id}")
}

/// The name of a simple enum value in words.
fn words<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default().trim_matches('"').replace('_', " ")
}
