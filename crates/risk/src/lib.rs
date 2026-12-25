//! Authoritative Deterministic Risk Gate & Funded Account Center.
//!
//! Non-negotiable invariants:
//! - Cannot be overridden by any LLM or multi-agent consensus.
//! - Missing risk limits ALWAYS fail closed.
//! - Unknown or unverified prop-firm policy degrades strictly to ObservationOnly.
//! - Mandatory Topstep override: remote MCP order triggers and Live Funded API are hard-denied.
//! - Cross-firm automatic trade copying is unconditionally prohibited.

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use traddy_domain::{InstrumentSpec, Quote, RiskLimitsConfig, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountStage {
    LocalPaperSimulator,
    BrokerDemo,
    PropEvaluation,
    PropExpressSimulated,
    PropLiveFunded,
    PersonalLiveManualOnly,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PolicyReviewStatus {
    VerifiedUserSigned,
    PendingVerification,
    StaleExpired,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EffectiveCapability {
    ObservationOnly,
    LocalPaperOnly,
    PermittedDemoPaperApi,
    ManualProposalReviewOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPolicy {
    pub account_id: String,
    pub account_alias: String,
    pub firm: String,
    pub stage: AccountStage,
    pub terminal: String,
    pub jurisdiction: String,
    pub policy_source_url: String,
    pub verified_date: String,
    pub review_status: PolicyReviewStatus,
    pub personal_device_required: bool,
    pub remote_mcp_order_trigger_allowed: bool,
    pub automated_live_execution_allowed: bool, // ALWAYS false in Neon Swarm V8
    pub cross_firm_copy_allowed: bool,          // ALWAYS false in Neon Swarm V8
    pub news_trading_restricted: bool,
    pub overnight_holding_allowed: bool,
    pub daily_loss_limit_usd: Option<Decimal>,
    pub trailing_drawdown_limit_usd: Option<Decimal>,
    pub consistency_max_day_pct: Option<Decimal>,
    pub max_contracts: Option<Decimal>,
    pub reset_timezone: String,
    pub notes: String,
}

impl ProviderPolicy {
    /// Fail-closed capability resolution: unknown/stale policy => ObservationOnly.
    /// Topstep Live Funded or remote trigger attempts => strictly denied.
    pub fn effective_capability(&self) -> EffectiveCapability {
        if self.review_status != PolicyReviewStatus::VerifiedUserSigned {
            return EffectiveCapability::ObservationOnly;
        }
        match self.stage {
            AccountStage::Unknown => EffectiveCapability::ObservationOnly,
            AccountStage::LocalPaperSimulator => EffectiveCapability::LocalPaperOnly,
            AccountStage::PropLiveFunded | AccountStage::PersonalLiveManualOnly => {
                EffectiveCapability::ManualProposalReviewOnly
            }
            AccountStage::BrokerDemo | AccountStage::PropEvaluation | AccountStage::PropExpressSimulated => {
                EffectiveCapability::PermittedDemoPaperApi
            }
        }
    }

    pub fn is_topstep(&self) -> bool {
        let f = self.firm.to_lowercase();
        let t = self.terminal.to_lowercase();
        f.contains("topstep") || t.contains("topstep") || t.contains("projectx")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundedAccountRegistry {
    policies: HashMap<String, ProviderPolicy>,
}

impl FundedAccountRegistry {
    pub fn default_verified_templates() -> Self {
        let mut policies = HashMap::new();
        let list = vec![
            ProviderPolicy {
                account_id: "LOCAL-PAPER-01".into(),
                account_alias: "Neon Swarm Local Paper Sandbox".into(),
                firm: "LocalSimulator".into(),
                stage: AccountStage::LocalPaperSimulator,
                terminal: "Traddy Rust PaperBroker".into(),
                jurisdiction: "Local".into(),
                policy_source_url: "local://config.example.toml".into(),
                verified_date: "2026-12-25".into(),
                review_status: PolicyReviewStatus::VerifiedUserSigned,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: false,
                overnight_holding_allowed: true,
                daily_loss_limit_usd: Some(dec!(3000)),
                trailing_drawdown_limit_usd: Some(dec!(8000)),
                consistency_max_day_pct: None,
                max_contracts: Some(dec!(5)),
                reset_timezone: "America/New_York".into(),
                notes: "Default local simulator — zero real-money risk, ICC 3%/8% limits enforced.".into(),
            },
            ProviderPolicy {
                account_id: "TOPSTEPX-COMBINE-RO".into(),
                account_alias: "TopstepX Combine (Policy-Locked Read-Only / Local Sim)".into(),
                firm: "Topstep".into(),
                stage: AccountStage::PropEvaluation,
                terminal: "TopstepX / ProjectX".into(),
                jurisdiction: "US / Futures".into(),
                policy_source_url: "https://help.topstep.com/en/articles/11187768-topstepx-api-access".into(),
                verified_date: "2026-12-25".into(),
                review_status: PolicyReviewStatus::VerifiedUserSigned,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false, // MANDATORY V4 TOPSTEP OVERRIDE
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: false,
                overnight_holding_allowed: false,
                daily_loss_limit_usd: None, // Deliberately unset until user configures exact account tier
                trailing_drawdown_limit_usd: None,
                consistency_max_day_pct: Some(dec!(50)),
                max_contracts: None,
                reset_timezone: "America/Chicago".into(),
                notes: "ProjectX API separately billed & simulated-eligible only (never Live Funded). Personal device only; remote Cloudflare/GrokBot order triggers HARD DENIED.".into(),
            },
            ProviderPolicy {
                account_id: "TOPSTEPX-LIVE-FUNDED".into(),
                account_alias: "Topstep Live Funded (Read-Only / Manual Proposal Only)".into(),
                firm: "Topstep".into(),
                stage: AccountStage::PropLiveFunded,
                terminal: "TopstepX".into(),
                jurisdiction: "US / Futures".into(),
                policy_source_url: "https://help.topstep.com/en/articles/11187768-topstepx-api-access".into(),
                verified_date: "2026-12-25".into(),
                review_status: PolicyReviewStatus::VerifiedUserSigned,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: true,
                overnight_holding_allowed: false,
                daily_loss_limit_usd: None,
                trailing_drawdown_limit_usd: None,
                consistency_max_day_pct: None,
                max_contracts: None,
                reset_timezone: "America/Chicago".into(),
                notes: "ProjectX API ineligible for Live Funded; observation & manual proposal review only.".into(),
            },
            ProviderPolicy {
                account_id: "MT5-DEMO-UNVERIFIED".into(),
                account_alias: "MT5 Broker Demo (Awaiting Policy Verification)".into(),
                firm: "GenericMT5".into(),
                stage: AccountStage::BrokerDemo,
                terminal: "MetaTrader 5 / MQL5".into(),
                jurisdiction: "User-Specified".into(),
                policy_source_url: "UNVERIFIED".into(),
                verified_date: "UNVERIFIED".into(),
                review_status: PolicyReviewStatus::PendingVerification, // Degrades to ObservationOnly!
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: false,
                overnight_holding_allowed: true,
                daily_loss_limit_usd: None,
                trailing_drawdown_limit_usd: None,
                consistency_max_day_pct: None,
                max_contracts: None,
                reset_timezone: "UTC".into(),
                notes: "Unknown/unverified policy automatically locks to ObservationOnly until user verifies & signs.".into(),
            },
            ProviderPolicy {
                account_id: "FTMO-EVAL-UNVERIFIED".into(),
                account_alias: "FTMO Evaluation (Pending Signed Policy)".into(),
                firm: "FTMO".into(),
                stage: AccountStage::PropEvaluation,
                terminal: "MT5 / cTrader".into(),
                jurisdiction: "EU / CFD".into(),
                policy_source_url: "https://ftmo.com/en/trading-objectives/".into(),
                verified_date: "UNVERIFIED".into(),
                review_status: PolicyReviewStatus::PendingVerification,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: true,
                overnight_holding_allowed: false,
                daily_loss_limit_usd: None,
                trailing_drawdown_limit_usd: None,
                consistency_max_day_pct: None,
                max_contracts: None,
                reset_timezone: "Europe/Prague".into(),
                notes: "Unverified policy -> ObservationOnly. Never hardcode generic prop limits without signed account confirmation.".into(),
            },
        ];
        for p in list {
            policies.insert(p.account_id.clone(), p);
        }
        Self { policies }
    }

    pub fn get(&self, account_id: &str) -> Option<&ProviderPolicy> {
        self.policies.get(account_id)
    }

    pub fn list(&self) -> Vec<&ProviderPolicy> {
        let mut out: Vec<_> = self.policies.values().collect();
        out.sort_by(|a, b| a.account_id.cmp(&b.account_id));
        out
    }

    pub fn upsert(&mut self, policy: ProviderPolicy) {
        self.policies.insert(policy.account_id.clone(), policy);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountState {
    pub account_id: String,
    pub equity_usd: Decimal,
    pub peak_equity_usd: Decimal,
    pub daily_realized_pnl_usd: Decimal,
    pub open_exposure_usd: Decimal,
    pub has_unknown_order: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeIntent {
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub entry_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub requested_risk_pct: Decimal,
    pub is_remote_trigger: bool,
    pub is_cross_firm_copy: bool,
    pub is_live_order_attempt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskVeto {
    pub code: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovedSizing {
    pub quantity: Decimal,
    pub estimated_risk_usd: Decimal,
    pub estimated_spread_cost_usd: Decimal,
    pub estimated_slippage_cost_usd: Decimal,
    pub rr_ratio: Decimal,
    pub capability: EffectiveCapability,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RiskDecision {
    Approved(ApprovedSizing),
    Vetoed(Vec<RiskVeto>),
}

/// Authoritative deterministic risk engine. Has ZERO override flags for LLM consensus.
pub struct RiskGate;

impl RiskGate {
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate(
        intent: &TradeIntent,
        instrument: &InstrumentSpec,
        quote: &Quote,
        now_ms: i64,
        account: &AccountState,
        limits: &RiskLimitsConfig,
        policy: Option<&ProviderPolicy>,
        kill_switch_engaged: bool,
    ) -> RiskDecision {
        let mut vetoes = Vec::new();

        if kill_switch_engaged {
            vetoes.push(RiskVeto {
                code: "KILL_SWITCH_ACTIVE".into(),
                reason: "Emergency supervisor kill switch is engaged; all execution halted".into(),
            });
        }
        if intent.is_live_order_attempt {
            vetoes.push(RiskVeto {
                code: "AUTOMATED_LIVE_FORBIDDEN".into(),
                reason: "Automated real-money order submission is permanently forbidden; manual proposal ticket only".into(),
            });
        }
        if intent.is_cross_firm_copy {
            vetoes.push(RiskVeto {
                code: "CROSS_FIRM_COPY_PROHIBITED".into(),
                reason: "Automatic cross-firm trade copying is prohibited by V4/V8 compliance policy".into(),
            });
        }
        if account.has_unknown_order {
            vetoes.push(RiskVeto {
                code: "UNKNOWN_ORDER_RECONCILIATION_LOCK".into(),
                reason: "Account has an order in UNKNOWN state; reconcile before placing any new order".into(),
            });
        }

        // Fail closed on missing risk limits
        let missing = limits.missing_fields();
        if !missing.is_empty() {
            vetoes.push(RiskVeto {
                code: "MISSING_RISK_LIMITS_FAIL_CLOSED".into(),
                reason: format!("Missing mandatory risk limits: {}", missing.join(", ")),
            });
        }

        // Provider policy verification (unknown or unverified => observation-only veto)
        let cap = match policy {
            None => {
                vetoes.push(RiskVeto {
                    code: "UNKNOWN_PROVIDER_POLICY".into(),
                    reason: format!("No provider policy found for account {}; fail-closed observation only", intent.account_id),
                });
                EffectiveCapability::ObservationOnly
            }
            Some(p) => {
                if p.is_topstep() && intent.is_remote_trigger {
                    vetoes.push(RiskVeto {
                        code: "TOPSTEP_REMOTE_TRIGGER_DENIED".into(),
                        reason: "Mandatory Topstep override: remote MCP/server order triggers are prohibited (personal device requirement)".into(),
                    });
                }
                if p.is_topstep() && p.stage == AccountStage::PropLiveFunded {
                    vetoes.push(RiskVeto {
                        code: "TOPSTEP_LIVE_FUNDED_API_DENIED".into(),
                        reason: "Topstep ProjectX API is ineligible for Live Funded accounts; manual proposal only".into(),
                    });
                }
                if intent.is_remote_trigger && !p.remote_mcp_order_trigger_allowed {
                    vetoes.push(RiskVeto {
                        code: "REMOTE_ORDER_TRIGGER_DENIED".into(),
                        reason: "Provider policy forbids remote order triggering".into(),
                    });
                }
                let eff = p.effective_capability();
                if eff == EffectiveCapability::ObservationOnly {
                    vetoes.push(RiskVeto {
                        code: "POLICY_OBSERVATION_ONLY".into(),
                        reason: format!("Account {} policy status {:?} allows read-only observation only", p.account_id, p.review_status),
                    });
                }
                // Fail closed if account-tier provider limits are unset (MED-1)
                if p.daily_loss_limit_usd.is_none()
                    || p.trailing_drawdown_limit_usd.is_none()
                    || p.max_contracts.is_none()
                {
                    vetoes.push(RiskVeto {
                        code: "PROVIDER_POLICY_LIMITS_UNSET".into(),
                        reason: format!(
                            "Account {} provider policy has unset daily loss, trailing drawdown, or max_contracts limit; fail-closed",
                            p.account_id
                        ),
                    });
                } else {
                    if let Some(max_daily_usd) = p.daily_loss_limit_usd {
                        if account.daily_realized_pnl_usd < Decimal::ZERO
                            && account.daily_realized_pnl_usd.abs() >= max_daily_usd
                        {
                            vetoes.push(RiskVeto {
                                code: "PROVIDER_DAILY_LOSS_BREACHED".into(),
                                reason: format!(
                                    "Daily loss ${:.2} >= provider limit ${:.2}",
                                    account.daily_realized_pnl_usd.abs(),
                                    max_daily_usd
                                ),
                            });
                        }
                    }
                    if let Some(max_dd_usd) = p.trailing_drawdown_limit_usd {
                        let dd_usd = (account.peak_equity_usd - account.equity_usd).max(Decimal::ZERO);
                        if dd_usd >= max_dd_usd {
                            vetoes.push(RiskVeto {
                                code: "PROVIDER_TRAILING_DD_BREACHED".into(),
                                reason: format!(
                                    "Drawdown ${:.2} >= provider trailing limit ${:.2}",
                                    dd_usd, max_dd_usd
                                ),
                            });
                        }
                    }
                }
                eff
            }
        };

        if instrument.continuous_only {
            vetoes.push(RiskVeto {
                code: "CONTINUOUS_CONTRACT_NOT_EXECUTABLE".into(),
                reason: "Continuous futures charts cannot be executed directly; select specific contract expiry".into(),
            });
        }

        // Quote freshness & spread checks
        if let Some(max_age) = limits.max_quote_age_ms {
            let age = quote.age_ms(now_ms);
            if age > max_age {
                vetoes.push(RiskVeto {
                    code: "STALE_QUOTE_REJECTED".into(),
                    reason: format!("Quote age {}ms exceeds max_quote_age_ms {}ms", age, max_age),
                });
            }
        }
        if let Some(max_spread) = limits.max_spread_ticks {
            let spread_ticks = instrument.price_delta_to_ticks(quote.spread());
            if spread_ticks > max_spread {
                vetoes.push(RiskVeto {
                    code: "SPREAD_EXCEEDS_LIMIT".into(),
                    reason: format!("Spread {} ticks exceeds max_spread_ticks {}", spread_ticks, max_spread),
                });
            }
        }

        // Structural stop geometry validation
        let stop_valid = match intent.side {
            Side::Buy => intent.stop_loss < intent.entry_price && intent.take_profit > intent.entry_price,
            Side::Sell => intent.stop_loss > intent.entry_price && intent.take_profit < intent.entry_price,
        };
        if !stop_valid {
            vetoes.push(RiskVeto {
                code: "INVALID_STOP_OR_TARGET_GEOMETRY".into(),
                reason: "Stop-loss or take-profit placed on invalid side of entry price".into(),
            });
        }

        // Daily loss & total drawdown checks (ICC Manual Sec 4.1: 3% daily, 8% total)
        if account.equity_usd <= Decimal::ZERO {
            vetoes.push(RiskVeto {
                code: "NON_POSITIVE_EQUITY".into(),
                reason: "Account equity must be positive".into(),
            });
        } else {
            if let Some(max_daily_pct) = limits.max_daily_loss_pct {
                let daily_loss_pct = if account.daily_realized_pnl_usd < Decimal::ZERO {
                    (account.daily_realized_pnl_usd.abs() / account.equity_usd) * dec!(100)
                } else {
                    Decimal::ZERO
                };
                if daily_loss_pct >= max_daily_pct {
                    vetoes.push(RiskVeto {
                        code: "DAILY_LOSS_LIMIT_BREACHED".into(),
                        reason: format!("Daily loss {:.2}% >= limit {:.2}%", daily_loss_pct, max_daily_pct),
                    });
                }
            }
            if let Some(max_dd_pct) = limits.max_total_drawdown_pct {
                let dd_usd = (account.peak_equity_usd - account.equity_usd).max(Decimal::ZERO);
                let dd_pct = if account.peak_equity_usd > Decimal::ZERO {
                    (dd_usd / account.peak_equity_usd) * dec!(100)
                } else {
                    Decimal::ZERO
                };
                if dd_pct >= max_dd_pct {
                    vetoes.push(RiskVeto {
                        code: "MAX_TOTAL_DRAWDOWN_BREACHED".into(),
                        reason: format!("Total drawdown {:.2}% >= limit {:.2}%", dd_pct, max_dd_pct),
                    });
                }
            }
        }

        if let Some(raw_slip) = limits.max_slippage_ticks {
            if raw_slip < 0 {
                vetoes.push(RiskVeto {
                    code: "INVALID_SLIPPAGE_LIMIT".into(),
                    reason: format!("max_slippage_ticks ({raw_slip}) cannot be negative"),
                });
            }
        }

        if !vetoes.is_empty() {
            return RiskDecision::Vetoed(vetoes);
        }

        // Exact ICC Section 4.1 lot sizing + realistic spread/slippage buffer, rounded strictly DOWN
        let max_risk_pct = limits.max_risk_pct_per_trade.unwrap();
        let eff_risk_pct = intent.requested_risk_pct.min(max_risk_pct).max(Decimal::ZERO);
        let max_trade_loss_usd = limits.max_trade_loss_usd.unwrap();
        let budget_usd = ((account.equity_usd * eff_risk_pct) / dec!(100)).min(max_trade_loss_usd);

        let slippage_ticks = limits.max_slippage_ticks.unwrap().max(0);
        let slippage_price = Decimal::from(slippage_ticks) * instrument.tick_size;
        let effective_stop_dist = (intent.entry_price - intent.stop_loss).abs() + quote.spread() + slippage_price;
        let risk_per_unit = (effective_stop_dist / instrument.tick_size) * instrument.tick_value_usd;

        if risk_per_unit <= Decimal::ZERO {
            return RiskDecision::Vetoed(vec![RiskVeto {
                code: "ZERO_UNIT_RISK".into(),
                reason: "Computed risk per unit <= 0".into(),
            }]);
        }

        let mut max_qty = limits.max_position_quantity.unwrap();
        if let Some(policy_cap) = policy.and_then(|p| p.max_contracts) {
            max_qty = max_qty.min(policy_cap);
        }
        let raw_qty = (budget_usd / risk_per_unit).min(max_qty);
        let qty = instrument.round_quantity_down(raw_qty);

        if qty <= Decimal::ZERO {
            return RiskDecision::Vetoed(vec![RiskVeto {
                code: "POSITION_SIZE_BELOW_MIN_STEP".into(),
                reason: format!("Risk budget ${:.2} insufficient for minimum contract step {}", budget_usd, instrument.min_quantity),
            }]);
        }

        let est_risk = instrument.dollar_risk(intent.entry_price, intent.stop_loss, qty);
        let est_spread = (quote.spread() / instrument.tick_size) * instrument.tick_value_usd * qty;
        let est_slip = Decimal::from(slippage_ticks) * instrument.tick_value_usd * qty;
        let reward_dist = (intent.take_profit - intent.entry_price).abs();
        let stop_dist = (intent.entry_price - intent.stop_loss).abs();
        let rr = if stop_dist > Decimal::ZERO {
            (reward_dist / stop_dist).round_dp(2)
        } else {
            Decimal::ZERO
        };

        RiskDecision::Approved(ApprovedSizing {
            quantity: qty,
            estimated_risk_usd: (est_risk + est_spread + est_slip).round_dp(2),
            estimated_spread_cost_usd: est_spread.round_dp(2),
            estimated_slippage_cost_usd: est_slip.round_dp(2),
            rr_ratio: rr,
            capability: cap,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use traddy_domain::InstrumentRegistry;

    fn sample_quote(now_ms: i64) -> Quote {
        Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2650.00),
            ask: dec!(2650.10),
            event_time_ms: now_ms - 100,
            ingestion_time_ms: now_ms,
            source: "SYNTHETIC".into(),
            is_synthetic: true,
        }
    }

    fn sample_account() -> AccountState {
        AccountState {
            account_id: "LOCAL-PAPER-01".into(),
            equity_usd: dec!(100000),
            peak_equity_usd: dec!(100000),
            daily_realized_pnl_usd: dec!(0),
            open_exposure_usd: dec!(0),
            has_unknown_order: false,
        }
    }

    fn sample_intent() -> TradeIntent {
        TradeIntent {
            account_id: "LOCAL-PAPER-01".into(),
            symbol: "XAUUSD".into(),
            side: Side::Buy,
            entry_price: dec!(2650.10),
            stop_loss: dec!(2645.10),
            take_profit: dec!(2665.10),
            requested_risk_pct: dec!(0.5),
            is_remote_trigger: false,
            is_cross_firm_copy: false,
            is_live_order_attempt: false,
        }
    }

    #[test]
    fn missing_limits_fail_closed() {
        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();
        let policies = FundedAccountRegistry::default_verified_templates();
        let res = RiskGate::evaluate(
            &sample_intent(),
            xau,
            &sample_quote(10_000),
            10_000,
            &sample_account(),
            &RiskLimitsConfig::default(), // UNSET!
            policies.get("LOCAL-PAPER-01"),
            false,
        );
        match res {
            RiskDecision::Vetoed(v) => assert!(v.iter().any(|x| x.code == "MISSING_RISK_LIMITS_FAIL_CLOSED")),
            _ => panic!("missing risk limits must fail closed"),
        }
    }

    #[test]
    fn topstep_remote_trigger_and_live_funded_hard_denied() {
        let reg = InstrumentRegistry::canonical();
        let mnq = reg.resolve("MNQ").unwrap();
        let policies = FundedAccountRegistry::default_verified_templates();
        let mnq_quote = Quote {
            symbol: "MNQ".into(),
            bid: dec!(20999.75),
            ask: dec!(21000.00),
            event_time_ms: 9_900,
            ingestion_time_ms: 10_000,
            source: "SYNTHETIC".into(),
            is_synthetic: true,
        };

        let mut intent = sample_intent();
        intent.account_id = "TOPSTEPX-COMBINE-RO".into();
        intent.symbol = "MNQ".into();
        intent.is_remote_trigger = true;
        intent.entry_price = dec!(21000.00);
        intent.stop_loss = dec!(20980.00);
        intent.take_profit = dec!(21060.00);

        let res = RiskGate::evaluate(
            &intent,
            mnq,
            &mnq_quote,
            10_000,
            &sample_account(),
            &RiskLimitsConfig::icc_paper_sandbox(),
            policies.get("TOPSTEPX-COMBINE-RO"),
            false,
        );
        match res {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "TOPSTEP_REMOTE_TRIGGER_DENIED"));
                assert!(v.iter().any(|x| x.code == "PROVIDER_POLICY_LIMITS_UNSET"));
            }
            _ => panic!("Topstep remote trigger & unset limits MUST be denied"),
        }

        // Also explicitly verify TOPSTEPX-LIVE-FUNDED denies API order routing (LOW-2)
        let mut live_funded_intent = intent.clone();
        live_funded_intent.account_id = "TOPSTEPX-LIVE-FUNDED".into();
        live_funded_intent.is_remote_trigger = false;
        let res_live = RiskGate::evaluate(
            &live_funded_intent,
            mnq,
            &mnq_quote,
            10_000,
            &sample_account(),
            &RiskLimitsConfig::icc_paper_sandbox(),
            policies.get("TOPSTEPX-LIVE-FUNDED"),
            false,
        );
        match res_live {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "TOPSTEP_LIVE_FUNDED_API_DENIED"));
            }
            _ => panic!("Topstep Live Funded API MUST be denied"),
        }
    }

    #[test]
    fn unverified_provider_policy_locks_observation_only() {
        let policies = FundedAccountRegistry::default_verified_templates();
        let mt5 = policies.get("MT5-DEMO-UNVERIFIED").unwrap();
        assert_eq!(mt5.effective_capability(), EffectiveCapability::ObservationOnly);
    }

    proptest! {
        #[test]
        fn approved_risk_never_exceeds_max_trade_loss_budget(stop_pts in 1i64..50i64) {
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let policies = FundedAccountRegistry::default_verified_templates();
            let limits = RiskLimitsConfig::icc_paper_sandbox();
            let mut intent = sample_intent();
            intent.stop_loss = intent.entry_price - Decimal::new(stop_pts, 0);
            intent.take_profit = intent.entry_price + Decimal::new(stop_pts * 3, 0);

            if let RiskDecision::Approved(sizing) = RiskGate::evaluate(
                &intent,
                xau,
                &sample_quote(10_000),
                10_000,
                &sample_account(),
                &limits,
                policies.get("LOCAL-PAPER-01"),
                false,
            ) {
                prop_assert!(sizing.quantity <= limits.max_position_quantity.unwrap());
                prop_assert!(sizing.estimated_risk_usd <= limits.max_trade_loss_usd.unwrap() + dec!(5));
            }
        }
    }
}
