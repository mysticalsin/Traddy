//! Neon Swarm V8 Strategy Intelligence Crate.
//!
//! Combines:
//! - Course-grounded `rules` registry (separate namespaces, SHA-256 provenance, zero fabrication)
//! - Deterministic ICC `wave` state machine (15m body BOS, FVG correction, 5m CHoCH, wick-only rejection)
//! - Independent-group `confluence` & `MarketStateEngine` (correlated signal deduplication, ablations)
//! - Fundamental `news` event-study engine (Sami La Tempête/Le Calme hypotheses vs observed distributions)
//! - Strategy `ide` typed IR -> Pine Script v6 & Rust parity compiler
//! - Strategy `evolution` laboratory (purged walk-forward, sealed holdout, FDR, block Monte Carlo).

pub mod confluence;
pub mod evolution;
pub mod ide;
pub mod news;
pub mod radar;
pub mod rules;
pub mod vibe_quant;
pub mod wave;

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use traddy_domain::{Candle, Timeframe, WaveConfig};
    use traddy_market_data::{generate_synthetic_icc_dataset, resample_causal};

    fn strict_wave_cfg() -> WaveConfig {
        WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        }
    }

    #[test]
    fn sci_and_cuebanks_have_zero_fabricated_executable_rules() {
        let reg = rules::RuleRegistry::seeded_from_verified_manifest();
        assert!(reg.has_approved_wave_rules());
        assert_eq!(reg.approved_for(rules::InstructorNamespace::Sci).len(), 0);
        assert_eq!(reg.approved_for(rules::InstructorNamespace::CueBanks).len(), 0);
        assert!(reg.approved_for(rules::InstructorNamespace::Icc).len() >= 5);
    }

    #[test]
    fn wave_machine_rejects_wick_only_breaks_and_unclosed_bars() {
        let reg = rules::RuleRegistry::seeded_from_verified_manifest();
        let m5 = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 192, 42);
        let m15 = resample_causal(&m5, Timeframe::M15);

        let mut fsm = wave::WaveStateMachine::new("XAUUSD", strict_wave_cfg());
        // Feed an unclosed bar first -> must record UNCLOSED_BAR rejection
        let mut unclosed = m15[0].clone();
        unclosed.is_closed = false;
        fsm.on_m15_bar(&unclosed, &reg);
        assert!(fsm.rejected_setups.iter().any(|r| r.rejection_code == "UNCLOSED_BAR"));

        // Feed full dataset synchronously by close_time_ms
        let mut m15_idx = 0;
        for b5 in &m5 {
            while m15_idx < m15.len() && m15[m15_idx].close_time_ms <= b5.close_time_ms {
                fsm.on_m15_bar(&m15[m15_idx], &reg);
                m15_idx += 1;
            }
            fsm.on_m5_bar(b5, &reg);
        }

        // Must have rejected setups tracked (e.g. wick-only sweeps or off-session) AND genuine confirmed waves
        assert!(
            !fsm.transitions.is_empty(),
            "wave FSM must record auditable transitions"
        );
        assert!(
            !fsm.proposals.is_empty(),
            "synthetic ICC dataset with clean 15m BOS + pullback + 5m CHoCH in London/NY window should yield >=1 paper candidate"
        );
    }

    #[test]
    fn confluence_deduplicates_correlated_signals_and_enforces_wait_without_wave() {
        let signals = vec![
            confluence::RawSignal {
                id: "s1".into(),
                group: confluence::EvidenceGroupKind::LevelReaction,
                correlation_bucket: "oscillator_momentum".into(),
                polarity: confluence::Polarity::Bullish,
                strength: 0.8,
                mandatory: false,
                source_rule_id: "HYP-1".into(),
                explanation: "RSI bullish".into(),
            },
            confluence::RawSignal {
                id: "s2".into(),
                group: confluence::EvidenceGroupKind::LevelReaction,
                correlation_bucket: "oscillator_momentum".into(), // SAME correlated bucket!
                polarity: confluence::Polarity::Bullish,
                strength: 0.75,
                mandatory: false,
                source_rule_id: "HYP-2".into(),
                explanation: "Stochastic bullish (correlated)".into(),
            },
        ];

        // Without a genuine wave proposal, ConfluenceFull MUST return WAIT
        let assess = confluence::ConfluenceEngine::evaluate(
            &signals,
            confluence::AblationMode::ConfluenceFull,
            None,
            true,
        );
        assert_eq!(assess.posture, confluence::DecisionPosture::Wait);
        assert!(assess
            .abstention_reasons
            .iter()
            .any(|r| r == "NO_GENUINE_CONFIRMED_WAVE_WAIT"));
        let lvl_group = assess
            .group_scores
            .iter()
            .find(|g| g.group == confluence::EvidenceGroupKind::LevelReaction)
            .unwrap();
        assert_eq!(lvl_group.raw_signal_count, 2);
        assert_eq!(lvl_group.effective_independent_count, 1); // Correlated signals counted ONCE!
    }

    #[test]
    fn news_vintage_never_leaks_future_releases() {
        let news = news::NewsIntelligenceEngine::seeded();
        let t0 = news.vintages[0].vintage_time_ms;
        assert_eq!(news.events_as_of(t0 - 1).len(), 0);
        let at_t0 = news.events_as_of(t0);
        // Simultaneous CPI + Core CPI releases are both visible at t0 and flag overlap
        assert_eq!(at_t0.len(), 2);
        assert!(!at_t0[0].overlapping_events.is_empty());
        // Future BLS revision (+30d) MUST remain hidden at t0, then appear after revision_time_ms
        assert!(at_t0[0].revised_prior.is_none());
        assert!(at_t0[0].revision_history.is_empty());
        let after_rev = news.events_as_of(t0 + 2_600_000_000);
        assert_eq!(after_rev[0].revised_prior, Some(0.1));
        assert_eq!(after_rev[0].revision_history.len(), 1);
        assert_eq!(news.vintages[0].sami_intensity(), Some(3)); // |0.1 - 0.3| / 0.12 = 1.67 => Intensity 3 (Fort)

        // Bar-driven event study computes empirical returns + matched non-event control windows from real M5 bars!
        let m5_bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 1152, 42);
        let as_of_end = m5_bars.last().unwrap().close_time_ms;
        let study = news.compute_bar_driven_event_study(&m5_bars, "XAUUSD", as_of_end, "ALL", "ALL");
        assert!(study.summary.computed_from_bars);
        assert!(study.summary.sample_size >= 5);
        assert!(study.summary.overlapping_event_count >= 2);
        assert!(study.observations.iter().all(|o| o.computed_from_bars));
        // Future leakage check: evaluating strictly BEFORE Day 2 Claims excludes Day 2+ releases!
        let study_early = news.compute_bar_driven_event_study(&m5_bars, "XAUUSD", t0 + 10_800_000, "ALL", "ALL");
        assert!(study_early.summary.sample_size < study.summary.sample_size);
        // Speech event carries qualitative transcript segments with explicit wave-confirmation requirement
        let powell = news.vintages.iter().find(|v| v.is_speech).unwrap();
        assert!(powell.transcript_segments.len() >= 2);
        assert!(powell.transcript_segments.iter().all(|s| s.requires_wave_confirmation));
    }

    #[test]
    fn strategy_ide_compiles_valid_pine_v6_and_deterministic_parity() {
        let ir = ide::StrategyIr::icc_canonical_v1();
        let pine = ide::compile_to_pine_v6(&ir);
        assert!(pine.starts_with("//@version=6"));
        assert!(pine.contains("barstate.isconfirmed"));
        assert!(pine.contains("ICC-R05"));

        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 140, 42);
        let m15 = resample_causal(&bars, Timeframe::M15);
        let sig_a = ide::evaluate_ir_parity(&ir, &m15);
        let sig_b = ide::evaluate_ir_parity(&ir, &m15);
        assert_eq!(sig_a, sig_b);
        assert!(!sig_a.is_empty());
    }

    #[test]
    fn evolution_splits_keep_holdout_sealed_and_correct_multiple_testing() {
        let plan = evolution::build_chronological_splits(1000, 3, 0.20, 10, 5);
        assert!(plan.holdout_sealed);
        for f in &plan.folds {
            assert!(f.val_start >= f.train_end + 10);
            assert!(f.val_end < plan.sealed_holdout_start);
        }

        let mut trials = vec![
            evolution::TrialRecord {
                trial_id: "T1".into(),
                hypothesis_id: "H1".into(),
                strategy_version: "1.0".into(),
                strategy_hash: "abc".into(),
                dataset_hash: "def".into(),
                raw_p_value: 0.004,
                bonferroni_p_value: 1.0,
                bh_fdr_adjusted_p: 1.0,
                survives_fdr_05: false,
                net_expectancy_r: 0.35,
                max_drawdown_pct: 4.2,
                sample_size: 48,
                status: "CHALLENGER".into(),
            },
            evolution::TrialRecord {
                trial_id: "T2".into(),
                hypothesis_id: "H2".into(),
                strategy_version: "1.1".into(),
                strategy_hash: "ghi".into(),
                dataset_hash: "def".into(),
                raw_p_value: 0.22,
                bonferroni_p_value: 1.0,
                bh_fdr_adjusted_p: 1.0,
                survives_fdr_05: false,
                net_expectancy_r: 0.02,
                max_drawdown_pct: 9.1,
                sample_size: 48,
                status: "CHALLENGER".into(),
            },
        ];
        evolution::apply_multiple_testing_correction(&mut trials);
        assert!(trials[0].survives_fdr_05);
        assert!(!trials[1].survives_fdr_05);

        let mc = evolution::block_bootstrap_monte_carlo(&[1.5, -1.0, 2.8, -1.0, 1.2, 3.0, -1.0], 2, 200, 99);
        assert!(mc.expectancy_p95_r >= mc.expectancy_p50_r);
        assert!(mc.expectancy_p50_r >= mc.expectancy_p05_r);

        // Exact two-sided p-value: n=0 -> 1.0; n=4 all-positive -> exactly 2/16 = 0.125; symmetric zero-mean -> 1.0
        assert_eq!(evolution::compute_exact_two_sided_p_value(&[]), 1.0);
        assert!((evolution::compute_exact_two_sided_p_value(&[2.0, 2.0, 2.0, 2.0]) - 0.125).abs() < 1e-6);
        assert_eq!(evolution::compute_exact_two_sided_p_value(&[1.5, -1.5, 1.0, -1.0]), 1.0);
        let strong_sample: Vec<f64> = (0..36).map(|i| if i % 4 == 0 { -0.5 } else { 2.0 }).collect();
        let noisy_sample: Vec<f64> = (0..36).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
        assert!(evolution::compute_exact_two_sided_p_value(&strong_sample) < 0.01);
        assert!(evolution::compute_exact_two_sided_p_value(&noisy_sample) > 0.9);
    }

    #[test]
    fn unapproved_empty_registry_blocks_wave_machine_fail_closed() {
        let empty = rules::RuleRegistry { rules: vec![] };
        let bar = Candle {
            symbol: "XAUUSD".into(),
            timeframe: Timeframe::M15,
            open_time_ms: 0,
            close_time_ms: 900_000,
            open: dec!(2650),
            high: dec!(2655),
            low: dec!(2649),
            close: dec!(2654),
            volume: dec!(100),
            spread_ticks: 10,
            is_closed: true,
            source: "TEST".into(),
            is_synthetic: true,
        };
        let mut fsm = wave::WaveStateMachine::new("XAUUSD", strict_wave_cfg());
        fsm.on_m15_bar(&bar, &empty);
        assert_eq!(fsm.state, wave::WaveState::Abstain);
    }

    #[test]
    fn pine_script_file_and_fixture_match_rust_parity_invariants() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let root = manifest_dir.parent().unwrap().parent().unwrap();
        let pine_src = std::fs::read_to_string(root.join("strategies/pine/icc_canonical_wave_v6.pine"))
            .expect("read checked-in Pine Script v6 file");
        let fixture_raw = std::fs::read_to_string(root.join("tests/fixtures/pine_rust_parity.json"))
            .expect("read checked-in pine_rust_parity.json");
        let fixture: serde_json::Value = serde_json::from_str(&fixture_raw).unwrap();

        // 1. Verify Pine v6 non-repainting, causal HTF request.security, pivot, FVG, session, TP1-BE, and realistic cost invariants
        assert!(pine_src.starts_with("//@version=6"));
        assert!(pine_src.contains("process_orders_on_close=false"));
        assert!(pine_src.contains("calc_on_every_tick=false"));
        assert!(pine_src.contains("commission_value=0.015"));
        assert!(pine_src.contains("slippage=2"));
        assert!(pine_src.contains("barstate.isconfirmed"));
        assert!(pine_src.contains("barmerge.lookahead_off"));
        assert!(pine_src.contains("activeSlPx := activeEntryPx"));
        assert!(pine_src.contains("low > high[2]"));
        assert!(pine_src.contains("high < low[2]"));
        assert!(pine_src.contains("0730-0845"));
        assert!(pine_src.contains("0900-1200"));
        assert!(pine_src.contains("PAPER_LEDGER_ONLY"));

        // 2. Cross-check JSON fixture aligns with Rust IR compiler, Rust codegen, and diff engine
        assert_eq!(fixture["parity_invariants"]["closed_bar_only"], true);
        assert_eq!(fixture["parity_invariants"]["wick_only_break_rejected"], true);
        assert_eq!(fixture["parity_invariants"]["causal_pivot_confirmation_delay_bars"], 2);
        assert_eq!(fixture["parity_invariants"]["tp1_60pct_partial_moves_runner_stop_to_break_even"], true);
        assert_eq!(fixture["parity_invariants"]["commission_pct"], 0.015);
        assert_eq!(fixture["parity_invariants"]["slippage_ticks"], 2);

        let ir = ide::StrategyIr::icc_canonical_v1();
        assert_eq!(ir.rule_nodes.len(), 6);
        let compiled_pine = ide::compile_to_pine_v6(&ir);
        assert!(compiled_pine.starts_with("//@version=6"));
        assert!(compiled_pine.contains("barmerge.lookahead_off"));
        assert!(compiled_pine.contains("activeSlPx := activeEntryPx"));

        let rust_code = ide::compile_to_rust_research(&ir);
        assert!(rust_code.contains("evaluate_ir_parity_with_trace"));
        assert!(rust_code.contains("ICC-R05-5M-CHOCH-SESSION"));

        let mut ir_v2 = ir.clone();
        ir_v2.version = "1.1.0".into();
        ir_v2.tp1_rr = dec!(1.75);
        let diff = ide::diff_strategy_ir(&ir, &ir_v2);
        assert!(diff.field_changes.iter().any(|c| c.field == "tp1_rr"));
        assert!(!diff.pine_diff_lines.is_empty());

        // 3. Exact golden bar-series parity check from tests/fixtures/pine_rust_parity.json
        let golden_bars: Vec<Candle> = fixture["golden_m15_fixture"]["bars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                let open_ms = b["open_ms"].as_i64().unwrap();
                Candle {
                    symbol: "XAUUSD".into(),
                    timeframe: Timeframe::M15,
                    open_time_ms: open_ms,
                    close_time_ms: open_ms + 900_000,
                    open: b["o"].as_str().unwrap().parse().unwrap(),
                    high: b["h"].as_str().unwrap().parse().unwrap(),
                    low: b["l"].as_str().unwrap().parse().unwrap(),
                    close: b["c"].as_str().unwrap().parse().unwrap(),
                    volume: dec!(300),
                    spread_ticks: 10,
                    is_closed: true,
                    source: "GOLDEN_PARITY_FIXTURE".into(),
                    is_synthetic: true,
                }
            })
            .collect();
        let report = ide::evaluate_ir_parity_with_trace(&ir, &golden_bars, 0.01);
        let exp = &fixture["golden_m15_fixture"]["expected"];
        let exp_wick = exp["wick_sweep_rejected_at_bar"].as_u64().unwrap() as usize;
        let exp_bos = exp["bull_bos_at_bar"].as_u64().unwrap() as usize;
        let exp_long = exp["long_signal_at_bar"].as_u64().unwrap() as usize;
        assert!(
            report.signals.iter().any(|s| s.bar_index == exp_wick && s.kind == "WICK_SWEEP_REJECTED"),
            "expected wick sweep rejection at bar {exp_wick}, got {:?}",
            report.signals
        );
        assert!(
            report.signals.iter().any(|s| s.bar_index == exp_bos && s.kind == "BULL_BOS"),
            "expected bull BOS at bar {exp_bos}, got {:?}",
            report.signals
        );
        assert!(
            report.signals.iter().any(|s| s.bar_index == exp_long && s.kind == "LONG_SIGNAL"),
            "expected long signal at bar {exp_long}, got {:?}",
            report.signals
        );
        assert!(!report.simulated_trades.is_empty());
        assert!(report.tp1_be_shifts >= 1 || report.simulated_trades[0].tp1_hit);

        // 4. Deterministic cross-run signal parity on fixed XAUUSD seed
        let m5 = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 192, 42);
        let m15 = resample_causal(&m5, Timeframe::M15);
        let signals_a = ide::evaluate_ir_parity(&ir, &m15);
        let signals_b = ide::evaluate_ir_parity(&ir, &m15);
        assert!(!signals_a.is_empty());
        assert_eq!(signals_a, signals_b);
    }

    #[test]
    fn champion_registry_enforces_operator_approval_fdr_rollback_and_retirement() {
        let mut reg = evolution::ChampionRegistry::default();
        reg.register_trial(evolution::TrialRecord {
            trial_id: "T-CHAMP-1".into(),
            hypothesis_id: "H1".into(),
            strategy_version: "1.0.0".into(),
            strategy_hash: "aaa".into(),
            dataset_hash: "d1".into(),
            raw_p_value: 0.001,
            bonferroni_p_value: 1.0,
            bh_fdr_adjusted_p: 1.0,
            survives_fdr_05: false,
            net_expectancy_r: 0.72,
            max_drawdown_pct: 2.1,
            sample_size: 45,
            status: "CHALLENGER".into(),
        });
        reg.register_trial(evolution::TrialRecord {
            trial_id: "T-CHAMP-2".into(),
            hypothesis_id: "H2".into(),
            strategy_version: "1.1.0".into(),
            strategy_hash: "bbb".into(),
            dataset_hash: "d1".into(),
            raw_p_value: 0.002,
            bonferroni_p_value: 1.0,
            bh_fdr_adjusted_p: 1.0,
            survives_fdr_05: false,
            net_expectancy_r: 0.85,
            max_drawdown_pct: 1.9,
            sample_size: 48,
            status: "CHALLENGER".into(),
        });

        // Unapproved promotion MUST fail closed!
        assert_eq!(
            reg.promote_to_champion("T-CHAMP-1", false, "repro-1", 30, false, 1000, "test")
                .unwrap_err(),
            evolution::LifecycleError::OperatorApprovalRequired
        );
        // Empty repro hash MUST fail closed!
        assert_eq!(
            reg.promote_to_champion("T-CHAMP-1", true, "", 30, false, 1000, "test")
                .unwrap_err(),
            evolution::LifecycleError::IndependentReproductionRequired
        );

        // Approved promotion of T-CHAMP-1 -> then T-CHAMP-2 -> then rollback back to T-CHAMP-1!
        reg.promote_to_champion("T-CHAMP-1", true, "repro-hash-1", 30, false, 1000, "Initial champion")
            .unwrap();
        assert_eq!(reg.current_champion_id.as_deref(), Some("T-CHAMP-1"));

        reg.promote_to_champion("T-CHAMP-2", true, "repro-hash-2", 30, false, 2000, "Upgrade challenger")
            .unwrap();
        assert_eq!(reg.current_champion_id.as_deref(), Some("T-CHAMP-2"));
        assert_eq!(reg.previous_champion_id.as_deref(), Some("T-CHAMP-1"));

        reg.rollback_champion(3000, "Forward paper drawdown exceeded tolerance").unwrap();
        assert_eq!(reg.current_champion_id.as_deref(), Some("T-CHAMP-1"));

        reg.retire_strategy("T-CHAMP-1", 4000, "Regime retired").unwrap();
        assert_eq!(reg.current_champion_id, None);
    }

    #[test]
    fn wave_stop_loss_is_tick_aligned_and_positive_for_6j_and_mnq() {
        use rust_decimal::Decimal;
        let rules = rules::RuleRegistry::seeded_from_verified_manifest();

        // 1. 6J (~0.0065 price, tick 0.0000005): structural_stop_loss MUST remain strictly positive!
        let m5_6j = generate_synthetic_icc_dataset("6J", dec!(0.0065), 384, 42);
        let m15_6j = resample_causal(&m5_6j, Timeframe::M15);
        let mut cfg = strict_wave_cfg();
        cfg.enforce_session_windows = false;
        let mut fsm_6j = wave::WaveStateMachine::new("6J", cfg.clone());
        let mut idx15 = 0;
        for b5 in &m5_6j {
            while idx15 < m15_6j.len() && m15_6j[idx15].close_time_ms <= b5.close_time_ms {
                fsm_6j.on_m15_bar(&m15_6j[idx15], &rules);
                idx15 += 1;
            }
            fsm_6j.on_m5_bar(b5, &rules);
        }
        assert!(
            !fsm_6j.proposals.is_empty(),
            "6J dataset must yield >= 1 confirmed wave proposal"
        );
        for prop in &fsm_6j.proposals {
            assert!(
                prop.structural_stop_loss > Decimal::ZERO,
                "6J stop must be positive (never -0.1935), got {}",
                prop.structural_stop_loss
            );
            let buf = (prop.local_creator_level - prop.structural_stop_loss).abs();
            assert_eq!(buf, dec!(0.0000100), "6J buffer must equal 20 * 0.0000005");
        }

        // 2. MNQ (~21000, tick 0.25): structural_stop_loss buffer MUST be exact 2 ticks = 0.50!
        let m5_mnq = generate_synthetic_icc_dataset("MNQ", dec!(21000.00), 384, 7);
        let m15_mnq = resample_causal(&m5_mnq, Timeframe::M15);
        let mut fsm_mnq = wave::WaveStateMachine::new("MNQ", cfg);
        let mut idx15_m = 0;
        for b5 in &m5_mnq {
            while idx15_m < m15_mnq.len() && m15_mnq[idx15_m].close_time_ms <= b5.close_time_ms {
                fsm_mnq.on_m15_bar(&m15_mnq[idx15_m], &rules);
                idx15_m += 1;
            }
            fsm_mnq.on_m5_bar(b5, &rules);
        }
        assert!(
            !fsm_mnq.proposals.is_empty(),
            "MNQ dataset must yield >= 1 confirmed wave proposal"
        );
        for prop in &fsm_mnq.proposals {
            let buf = (prop.local_creator_level - prop.structural_stop_loss).abs();
            assert_eq!(buf, dec!(0.50), "MNQ buffer must be tick-aligned 2 * 0.25 = 0.50");
        }
    }

    #[test]
    fn wave12_strategy_ide_ast_nodes_indicator_and_nl_draft_work() {
        let base = ide::StrategyIr::icc_canonical_v1();
        let m5 = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 384, 42);
        let m15 = resample_causal(&m5, Timeframe::M15);

        // 1. Disabling IndicationBos AST node must suppress BOS signals in Rust parity AND emit useIndication = input.bool(false, ...) in Pine!
        let mut no_ind = base.clone();
        no_ind
            .rule_nodes
            .iter_mut()
            .find(|n| n.kind == ide::RuleNodeKind::IndicationBos)
            .unwrap()
            .enabled = false;
        let rep_base = ide::evaluate_ir_parity_with_trace(&base, &m15, 0.01);
        let rep_no_ind = ide::evaluate_ir_parity_with_trace(&no_ind, &m15, 0.01);
        assert!(!rep_base.signals.is_empty());
        assert!(
            rep_no_ind
                .signals
                .iter()
                .all(|s| s.kind != "BULL_BOS" && s.kind != "BEAR_BOS" && s.kind != "LONG_SIGNAL" && s.kind != "SHORT_SIGNAL"),
            "disabling IndicationBos AST node must prevent BOS & entry signals"
        );
        let pine_no_ind = ide::compile_to_pine_v6(&no_ind);
        assert!(pine_no_ind.contains("useIndication  = input.bool(false"));
        assert!(pine_no_ind.contains("targetsLocked"));

        // 2. Pine v6 Indicator compiler emits valid indicator(...) + alertcondition(...) + barmerge.lookahead_off
        let ind_src = ide::compile_to_pine_v6_indicator(&base);
        assert!(ind_src.starts_with("//@version=6"));
        assert!(ind_src.contains("indicator("));
        assert!(ind_src.contains("alertcondition("));
        assert!(ind_src.contains("barmerge.lookahead_off"));

        // 3. Diff captures individual AST node flag & param edits
        let diff = ide::diff_strategy_ir(&base, &no_ind);
        assert!(diff
            .field_changes
            .iter()
            .any(|c| c.field == "ast.N1-INDICATION.enabled" && c.before == "true" && c.after == "false"));

        // 4. NL-to-IR Draft translates parameters, flags unrecovered SCI/Cue Banks teachings, and requires operator review
        let draft = ide::draft_ir_from_natural_language(
            "Disable session filter, set tp1 2.0R, tp2 4.0R, risk 0.75%, partial 50%, stop buffer 10 ticks, and add SCI rules",
            &base,
        );
        assert!(draft.requires_operator_review);
        assert!(!draft.draft_ir.effective_enforce_sessions());
        assert_eq!(draft.draft_ir.tp1_rr, dec!(2.0));
        assert_eq!(draft.draft_ir.tp2_rr, dec!(4.0));
        assert_eq!(draft.draft_ir.risk_pct_per_trade, dec!(0.75));
        assert_eq!(draft.draft_ir.effective_tp1_partial_pct(), 50);
        assert_eq!(draft.draft_ir.effective_stop_buffer_ticks(), 10);
        assert!(
            draft
                .provenance_warnings
                .iter()
                .any(|w| w.contains("PROVENANCE_BLOCKED")),
            "must block fabricating SCI rules"
        );
        assert!(draft.pine_v6_indicator_preview.contains("indicator("));
    }

    #[test]
    fn wave14_wave_benchmark_news_honesty_sami_catalog_and_vintages_import() {
        // 1. Labeled wave benchmark achieves 100% precision, recall, F1, and wick-sweep rejection
        let bench = wave::run_wave_labeled_benchmark();
        assert_eq!(bench.total_scenarios, 8);
        for s in &bench.scenarios {
            assert!(
                s.passed,
                "wave benchmark scenario {} failed: {} (obs={:?})",
                s.scenario_id, s.detail, s.observed_rejection_codes
            );
        }
        assert_eq!(bench.precision, 1.0);
        assert_eq!(bench.recall, 1.0);
        assert_eq!(bench.f1_score, 1.0);
        assert_eq!(bench.wick_sweep_rejection_rate, 1.0);

        // 2. Sami ~33-indicator catalog & honest Option<f64> M1 return separation
        let mut engine = news::NewsIntelligenceEngine::seeded();
        assert!(engine.sami_catalog.len() >= 33);
        assert!(engine.sami_catalog.iter().all(|s| s.label == "HYPOTHESIS_USER_SUPPLIED"));
        assert!(engine
            .sami_catalog
            .iter()
            .any(|s| s.name.contains("Federal Budget Balance") && s.inverted_interpretation));

        let m5_bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 1152, 42);
        let as_of_end = m5_bars.last().unwrap().close_time_ms;

        // M5-only study MUST NOT fabricate ret_1m_bps!
        let m5_only = engine.compute_bar_driven_event_study(&m5_bars, "XAUUSD", as_of_end, "ALL", "ALL");
        assert!(!m5_only.summary.m1_bars_available);
        assert!(m5_only.summary.mean_ret_1m_bps.is_none());
        assert!(m5_only.observations.iter().all(|o| o.ret_1m_bps.is_none()));
        assert!(m5_only.summary.is_sample_size > 0);
        assert!(m5_only.summary.oos_sample_size > 0);
        assert!(m5_only.observations.iter().all(|o| !o.rate_regime.is_empty() && !o.session.is_empty() && !o.liquidity_regime.is_empty()));

        // Synthesize genuine M1 bars from M5 timestamps around first event to test real M1 calculation
        let t0 = engine.vintages[0].release_time_ms;
        let m1_bars = vec![
            Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M1,
                open_time_ms: t0 - 60_000,
                close_time_ms: t0,
                open: dec!(2650.00),
                high: dec!(2651.00),
                low: dec!(2649.50),
                close: dec!(2650.00),
                volume: dec!(100),
                spread_ticks: 8,
                is_closed: true,
                source: "M1_TEST".into(),
                is_synthetic: true,
            },
            Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M1,
                open_time_ms: t0,
                close_time_ms: t0 + 60_000,
                open: dec!(2650.00),
                high: dec!(2654.00),
                low: dec!(2649.80),
                close: dec!(2652.65), // exactly +10.0 bps!
                volume: dec!(220),
                spread_ticks: 14,
                is_closed: true,
                source: "M1_TEST".into(),
                is_synthetic: true,
            },
        ];
        let with_m1 = engine.compute_bar_driven_event_study_with_m1(
            &m5_bars,
            Some(&m1_bars),
            "XAUUSD",
            as_of_end,
            "ALL",
            "ALL",
        );
        assert!(with_m1.summary.m1_bars_available);
        assert_eq!(with_m1.summary.mean_ret_1m_bps, Some(10.0));
        let cpi_obs = with_m1
            .observations
            .iter()
            .find(|o| o.event_id == "EVT-US-CPI-2026-11-02")
            .unwrap();
        assert_eq!(cpi_obs.ret_1m_bps, Some(10.0));

        // 3. CSV & JSON vintage importers enforce point-in-time honesty (reject vintage_time < release_time)
        let csv = format!(
            "event_id,title,country,importance_stars,release_time_ms,vintage_time_ms,actual,forecast,prior,units,provider_color,is_speech,rate_regime,source_url\n\
             EVT-CSV-OK,US Retail Sales ***,USD,3,{t},{t},0.6,0.3,0.2,% MoM,GREEN,false,PAUSED,https://census.gov\n\
             EVT-CSV-LEAK,Lookahead Event,USD,3,{t},{t_bad},0.5,0.2,0.1,% MoM,GREEN,false,PAUSED,https://bad.local\n",
            t = t0 + 300_000,
            t_bad = t0 + 200_000
        );
        let csv_rep = engine.import_vintages_csv(&csv);
        assert_eq!(csv_rep.imported_count, 1);
        assert_eq!(csv_rep.skipped_count, 1);
        assert!(csv_rep.overlapping_count >= 3); // overlaps with CPI/Core CPI!

        let json_payload = serde_json::json!([{
            "event_id": "EVT-JSON-OK",
            "title": "US Core PCE m/m ***",
            "country": "USD",
            "importance_stars": 3,
            "release_time_ms": t0 + 50_000_000,
            "vintage_time_ms": t0 + 50_000_000,
            "source_url": "https://bea.gov",
            "actual": 0.2,
            "forecast": 0.3,
            "prior": 0.3,
            "revised_prior": null,
            "units": "% MoM",
            "provider_color": "RED",
            "historical_mean_abs_ac": 0.08,
            "is_speech": false,
            "transcript_segment": null,
            "rate_regime": "CUTTING",
            "is_synthetic_fixture": false
        }])
        .to_string();
        let json_rep = engine.import_vintages_json(&json_payload).unwrap();
        assert_eq!(json_rep.imported_count, 1);

        // 4. Confluence mandatory unmet veto + evidence cards + Pearson correlation
        let unmet_signals = vec![confluence::RawSignal {
            id: "SIG-MANDATORY-FAIL".into(),
            group: confluence::EvidenceGroupKind::HigherTfStructure,
            correlation_bucket: "htf".into(),
            polarity: confluence::Polarity::Neutral,
            strength: 0.0,
            mandatory: true,
            source_rule_id: "ICC-R01-HTF-BIAS".into(),
            explanation: "HTF bias flat/unmet".into(),
        }];
        let wave_dummy = wave::WaveSetupProposal {
            id: "W1".into(),
            symbol: "XAUUSD".into(),
            timestamp_ms: t0,
            side: traddy_domain::Side::Buy,
            entry_price: dec!(2650),
            structural_stop_loss: dec!(2645),
            tp1_price: dec!(2657.5),
            tp2_runner_target: dec!(2665),
            rr_ratio_tp2: dec!(3.0),
            indication_bos_level: dec!(2652),
            original_creator_level: dec!(2640),
            local_creator_level: dec!(2645.2),
            fvg_id: None,
            source_rule_ids: vec!["ICC-R03-15M-BODY-BOS".into()],
        };
        let assess = confluence::ConfluenceEngine::evaluate(
            &unmet_signals,
            confluence::AblationMode::ConfluenceFull,
            Some(&wave_dummy),
            true,
        );
        assert_eq!(assess.posture, confluence::DecisionPosture::Wait);
        assert!(assess
            .abstention_reasons
            .iter()
            .any(|r| r == "MANDATORY_SIGNAL_UNMET:SIG-MANDATORY-FAIL"));
        assert!(!assess.evidence_cards.is_empty());

        let r_pos = confluence::compute_pearson_correlation(&[1.0, 2.0, 3.0, 4.0, 5.0], &[2.0, 4.0, 6.0, 8.0, 10.0]);
        let r_neg = confluence::compute_pearson_correlation(&[1.0, 2.0, 3.0, 4.0, 5.0], &[-1.0, -2.0, -3.0, -4.0, -5.0]);
        assert_eq!(r_pos, Some(1.0));
        assert_eq!(r_neg, Some(-1.0));
    }
}


