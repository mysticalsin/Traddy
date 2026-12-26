# What was asked for and what is built

One row per requirement, in our own words. Names in `code` are automated tests, and `cargo test --workspace` or
`npm test` runs them. "By hand" means that someone ran a separate check against the running program on 26 December
2026 and wrote down the result. Nothing is called done because it was written.

- **Done**: built, and the evidence named here was run.
- **Partly**: works with the limit stated.
- **Needs you**: the software is ready, but only the trader can supply or confirm the missing piece.
- **Not built**: left out, with the reason.

No row says that a strategy makes money. Nothing here has shown that.

## Safety

| Requirement | State | Evidence or reason |
|---|---|---|
| Paper trading only, no path to a real order | Done | `method_names_are_unique_and_no_method_can_trade_for_real`, `exactly_these_ten_tools_and_nothing_that_acts`, `adapters_do_not_overclaim`. By hand: the running server opened no connection to anywhere |
| Missing limit, stale price, unknown account state or unapproved rule blocks new orders | Done | `whatever_is_missing_refuses`, `each_rule_refuses_on_its_own`, `nothing_passes_without_approvals_or_limits`, `blackout_and_stale_data_veto`, `a_hole_in_coarse_data_is_noticed_too`. By hand: each of the 12 limits left out alone blocked the order. A rule that is not approved blocks proposals; an order you write yourself rests on no rule |
| Risk limits cannot be overridden by a strategy, reviewer or model | Done | `auto_paper_passes_the_same_gate_and_says_who_decided`, `advice_never_moves_the_verdict`, `approving_checks_everything_again`. By hand: all 70 methods reserved for a person were refused to tools |
| Kill switch and circuit breaker | Done | `the_kill_switch_engages_freely_and_releases_only_with_a_reason`, `the_kill_switch_reaches_a_waiting_order_however_old`, `the_kill_switch_does_not_wait_for_a_long_step`, `breaker_trips_on_the_third_loss_of_a_day`, `getting_out_always_works` |
| No duplicate orders | Done | `an_order_sent_twice_exists_once`, `the_same_key_never_makes_a_second_order`. By hand: 50 equal requests at once made one order |
| Unknown order state stops trading until reconciled | Done | `a_difference_with_the_ledger_stops_new_orders_but_not_closing`, `books_always_balance` |
| Recovery after a crash | Done | `survives_kill_9_in_the_middle_of_writes`, `a_restart_in_the_middle_of_a_trade_changes_nothing`. By hand: the program was killed 95 times during work, nothing confirmed was lost or doubled |
| No secrets in logs, memory or prompts | Partly | `named_credentials_are_blanked_in_every_common_form`, `a_key_in_a_tools_note_is_not_stored`, `the_prompt_has_market_facts_and_nothing_private`, `the_alert_secret_leads_nowhere_and_stays_out_of_backups`. A password that you type into a note yourself is kept as typed |
| Every action in a log that shows tampering | Done | `tampering_with_one_entry_is_found_wherever_it_is` |
| Account numbers stay out | Done | `account_numbers_names_and_tickets_are_not_kept` |
| Encrypted storage and backups, passwords in the system's keychain | Not built | Traddy has no password to keep. The database and backups are readable files; use the disk encryption of your computer |
| How long data is kept | Not built | Nothing is deleted by itself. You can delete single items or everything |

## Waves and evidence

| Requirement | State | Evidence or reason |
|---|---|---|
| No genuine wave means wait | Done | `a_range_gives_no_wave`, `the_wave_reviewer_vetoes_everything_but_a_confirmed_wave` |
| Fifteen-minute body close, correction, five-minute continuation; a wick alone is no break | Done | `wick_only_break_is_never_an_indication`, `trigger_wick_does_not_confirm`, `an_unclosed_candle_confirms_nothing`, `shallow_pullback_is_incomplete` |
| Every transition recorded with its rule | Done | `textbook_wave_walks_every_state` |
| Rejected setups kept as evidence | Done | `abstention_ends_after_a_candle_and_keeps_the_reason`, `a_rejected_or_late_proposal_never_trades` |
| Rules act only after a person approves them | Done | `every_required_card_must_be_approved`, `approving_the_wave_cards_changes_the_engine_at_once`, `a_card_cannot_approve_itself_and_an_edit_ends_an_approval` |
| Mirror rules for shorts only if approved | Done | `shorts_need_the_bearish_card` |
| Course facts and engineering guesses never mixed | Done | `cards_are_drafts_and_parameters_are_clamped`, `built_in_cards_keep_their_shape`, `a_document_belongs_to_one_author_and_one_source` |
| Independent evidence groups, each counted once | Done | `confluence_counts_a_group_once`, `evidence_has_six_rows_and_reaches_candidate` |
| Levels with their reactions, sessions, volatility, market state with uncertainty | Done | `touches_are_classified_at_the_close`, `support_and_resistance_mirror`, `prior_day_levels_wait_for_the_day_to_end` |
| Nothing from the future in any value | Done | `the_future_cannot_move_the_past`, `nothing_known_at_a_time_changes_later` |
| How often the wave rules are right and what they miss | Partly | `measure_speed_and_detection`, run with `cargo test -p traddy-signals measure -- --ignored --nocapture`: on generated gold 39 of 100 confirmed waves were genuine (a random guess gets 13) and 62 of 100 genuine waves were found. Never measured on real prices, which needs waves marked by hand |
| Definitions traced to the original course | Needs you | The course material was never in the package. The wave rules are drafts to approve or correct in the Library |

## Replay, practice and journal

| Requirement | State | Evidence or reason |
|---|---|---|
| Replay with hidden future, step, seek, speed, checkpoints | Done | `bars_stop_at_the_clock_and_the_last_one_is_forming`, `how_a_replay_is_cut_into_steps_does_not_matter`, `going_back_removes_what_came_later`, `an_active_replay_is_the_present_for_its_markets` |
| A replay proven equal to its original | Done | `a_wild_session_can_be_proved_and_survives_a_restart`, `the_same_seed_and_actions_give_the_same_hash`, `blind_and_strategy_sessions_can_be_proved_as_well`. A session made by an older version of the engine can fail its proof, and the answer says so |
| Several charts, timeframes and markets on one clock | TODO | |
| Market, limit and stop orders, stops, targets, part closes | Done | `crates/broker/tests/rules.rs`, `crates/app/tests/desk_trading.rs` |
| Blind practice with Wait as a possible right answer | Partly | `waiting_is_right_between_40_and_65_percent_of_the_time`, `a_drill_gives_nothing_away_before_the_answer`, `a_blind_session_leaks_no_name_and_no_date`, `nothing_outside_a_blind_session_tells_which_market_it_hides`. The price level can give a market away, and its name lies in the database file |
| Journal with filters, reports, playbooks, screenshots, statement import | Partly | `every_filter_narrows_list_and_report_alike`, `playbook_results_come_from_the_trades`, `only_real_pictures_are_kept`, `a_trade_opens_two_hours_before_its_entry`. Statement import read only invented samples, never a file from a real broker |
| Coach with observations kept apart from conclusions | Done | `each_habit_is_found_and_only_that_one`, `small_samples_and_missing_facts_are_named_not_blamed`, `no_text_promises_profit_and_nonsense_does_not_panic` |

## Research

| Requirement | State | Evidence or reason |
|---|---|---|
| Realistic costs, delay, partial fills, closed markets | Done | `crates/broker/tests/rules.rs`, `latency_and_bars_that_opened_before_the_order`, `volume_share_fills_in_parts_that_average`, `a_gap_beyond_the_stop_fills_at_the_open`. By hand: a second model in exact fractions agreed on 1,303 trades |
| Train, validation, sealed holdout, embargo, walk-forward | Done | `nothing_from_the_holdout_leaks_before_it_is_opened`, `embargo_bars_are_removed_at_each_boundary`, `a_holdout_opens_once_with_a_reason_and_everyone_remembers` |
| Sweeps corrected for the number of tries | Done | `sidak_by_hand`, `deflated_sharpe_reproduces_the_paper_example`, `the_best_of_many_lucky_columns_is_not_significant`, `a_sweep_on_noise_does_not_pass_the_gate` |
| Ablation, cost stress, Monte Carlo, baselines including random entries | Done | `an_experiment_is_complete_and_repeats_exactly`, `monte_carlo_by_hand`, `random_entries_on_a_driftless_market_lose_about_their_costs` |
| Every run registered, failures included | Done | `an_experiment_is_registered_first_finishes_and_repeats_after_the_world_changed`, `bad_plans_leave_nothing_and_broken_runs_stay_on_record` |
| Results repeat exactly | Done | `an_experiment_is_complete_and_repeats_exactly`, `results_are_the_same_bits_on_every_computer` |
| Promotion only when every check passes and a person agrees | Done | `promotion_needs_every_check_and_a_reason`, `a_strategy_that_passed_everything_is_promoted_once_by_a_person`, `the_gate_needs_every_check`, `synthetic_markets_exercise_everything_and_never_pass` |
| Strategies as rules in words, from a sentence, with versions and differences | Done | `the_example_sentence_is_read_completely`, `nothing_is_silently_dropped`, `trace_explains_and_agrees_with_the_signal`, `diff_follows_rules_by_id` |
| Waves alone, levels alone and news alone against all together | Partly | An experiment removes one rule at a time and compares. Reactions to releases are studied on their own page, not traded as a strategy |
| Search with genetic or Bayesian methods | Not built | It was optional. The sweep tries every combination and corrects for their number |
| Pine export with agreement to the engine on shared data | Partly | `templates_and_random_strategies_pass_the_checks`, `what_pine_cannot_do_is_listed`. By hand: on 5,000 generated bars an independent open-source interpreter gave the same signals, except one extra. TradingView itself was never used, and waves, reactions at levels and news are not in the scripts |
| Forward paper test from TradingView alerts | Partly | `alerts_are_written_down_with_their_status_and_never_trade`, `alerts_never_say_whether_the_secret_was_right_and_are_limited`. No real alert ever arrived; that needs your account and a tunnel |

## Data

| Requirement | State | Evidence or reason |
|---|---|---|
| Spot, CFD and futures contracts never taken for one another | Done | `names_resolve`, `table_is_consistent_and_unverified`, `symbols_are_never_guessed` |
| Contract numbers of your broker | Needs you | The built-in numbers are typical ones and marked as unconfirmed. Compare them with your broker's in Market: `instruments_are_validated_confirmed_and_rescaled_only_when_that_is_exact` |
| Price files, live file, statements, calendars | Partly | `metatrader_4`, `metatrader_5_with_points_as_spread`, `tradingview_unix_and_iso`, `follows_a_growing_file_and_starts_again_when_it_is_replaced`, `a_live_session_follows_the_file`. All samples were written for the tests. No file from a real terminal was read |
| Holes, repeats, spikes and wrong clocks are named | Done | `holes_are_counted_and_lower_the_verdict`, `spikes_wrong_zone_and_missing_columns_are_named`, `matches_reference_with_gaps_and_clock_changes`, `daylight_saving_boundaries` |
| Public holidays and early closes | Not built | The calendar does not know them. A holiday counts as a hole, and the quality report says so |
| Contract changes of futures, disagreement between two sources | Not built | One file is one data set. Join contracts before you import them |
| Tick and second data | Not built | The shortest bar is one minute. What a bar cannot show is stated with the result |
| Special storage for very large data | Not built | SQLite was enough for a million bars |

## News, accounts, knowledge

| Requirement | State | Evidence or reason |
|---|---|---|
| Calendar as known at the time, revisions kept apart | Done | `as_of_hides_results_surprises_and_revisions_learned_later`, `a_changed_value_is_a_dated_revision_and_the_first_one_stays`, `results_stay_hidden_until_they_were_published` |
| Release impact against quiet windows | Done | `a_planted_effect_is_found_and_the_belief_is_judged`, `overlaps_are_listed_and_left_out_but_one_report_is_not_its_own_overlap` |
| Stated beliefs shown beside the evidence, never as signals | Done | `beliefs_belong_to_their_author`, `fundamental_follows_the_calendar_and_not_beliefs` |
| Speeches with their text | Partly | Speeches are in the calendar and never called good or bad. A transcript can be stored in the Library, but it is not linked to the price |
| Official figures fetched from their source | Not built | Traddy opens no connection. Calendars come as files, each with the address of its source |
| Firm rules start empty, need a signature, go stale | Done | `starters_carry_no_numbers_and_block_everything`, `every_change_makes_a_new_version_and_ends_the_signature`, `a_check_expires_after_its_days`, `a_firms_rules_that_grow_old_stop_a_session_that_is_open` |
| Drawdown, daily loss, profit target and consistency of a firm | Partly | By hand: 8 of 8 examples of the drawdown kinds matched, and the pass rate was within 0.42 points of a separate simulation. Payout rules are a note, not a check |
| Remote order triggering refused where a firm forbids it, no copying between firms | Done | `adapters_do_not_overclaim`. There is no order to trigger and nothing that copies |
| Real firm limits | Needs you | Numbers must come from your firm's current page. Traddy does not guess them |
| Documents, rule cards, sources, coverage, gaps | Done | `gaps_name_the_missing_source_the_false_quote_and_the_contradiction`, `contradictions_show_on_both_cards`, `a_pack_is_read_once_and_never_obeyed` |
| Films and scanned pages as sources | Partly | Text, Markdown, tables and subtitles are read. A film or a PDF must be turned into text first |
| Memory with separate banks and no knowledge of later outcomes | Done | `nothing_from_the_future_comes_back_and_it_is_counted`, `recall_never_returns_what_was_not_known_yet`, `forgetting_exporting_and_rebuilding` |
| Memory search by meaning | Partly | It finds the same words and similar spellings, `related_spellings_are_closer_than_other_words`. The same idea in other words is missed, because no language model for this is included |
| Knowledge graph | Done | `gaps_are_drawn_and_private_places_are_not`, `the_graph_joins_what_is_stored` |
| Eight adversarial reviewers, a judge, a scorecard | Partly | `a_clean_wave_proceeds_and_every_vote_is_sealed`, `a_changed_vote_is_detected_and_storage_keeps_the_seal`, `the_reviewers_are_scored_on_held_back_data`. They work, but in our measurement they did not help: 66.0 % of the waves they let through worked, against 65.6 % of all waves |

## Agents and models

| Requirement | State | Evidence or reason |
|---|---|---|
| Tool server with six reading and four suggesting tools | Done | `exactly_these_ten_tools_and_nothing_that_acts`, `every_tool_answers_with_and_without_a_server`, `stops_at_120_calls_a_minute` |
| Model programs found on the computer, off by default, advice only | Partly | `a_model_is_off_until_switched_on_and_never_changes_the_verdict`, `asking_uses_an_empty_folder_a_bare_environment_and_no_tools`, `a_slow_program_is_stopped_together_with_its_children`. Only stand-ins were asked, never a real model |
| Choice of model by measured quality | Not built | The answers of real models were never collected, so there is nothing to compare |
| Choice of local vision and text models by measurement | Not built | No screen reading exists, so there is nothing to measure yet |
| Remote tool server in the cloud | Not built | It would put trading data on someone's server. The local one covers the same tools |

## Connections

| Requirement | State | Evidence or reason |
|---|---|---|
| Reading a broker's screen (Hover, accessibility interface, screen capture) | Not built | Needs a Mac, permissions and demo accounts. None were available here |
| Direct broker or platform links | Not built | Needs accounts and terms you accept. Files and alerts cover observation |
| Orders prepared for a real account, for you to send yourself | Not built | Paper only. A proposal shows every field, so it can be copied by hand |
| Hindsight as memory backend | Not built | It needs its own database server and a language model. The built-in memory keeps the same rules. See the reuse study |

## Product

| Requirement | State | Evidence or reason |
|---|---|---|
| Twelve workspaces, monochrome, dark and light | TODO | |
| Keyboard, command palette, accessible | TODO | |
| Panes you can resize, sizes and layers remembered | TODO | |
| Your own TradingView colours | Needs you | The importer works. The colour file was not in the package |
| Your own Pine scripts, chart layouts and MetaTrader templates | Needs you | None were in the package. A script can be stored in the Library as text; Traddy does not run Pine |
| Native Mac application window | Not built | Traddy runs in the browser from a local program. A window around it needs a Mac to build and sign |
| 240 frames a second | TODO | |
| Measurements on your own Mac | Needs you | Preferences, Performance measures frames and engine speed there |
| Backups, audit log, measurements in the app | Done | `a_backup_restores_into_an_empty_store_with_identical_answers`, `tampering_with_one_entry_is_found_wherever_it_is`, `bench_counts_its_work_and_latency_reports_what_was_measured`. By hand: a backup from the command line was restored into an empty folder |
| The same answers in the browser edition and the local program | TODO | |
| Reuse study of at least 60 projects | Done | 102 projects in `docs/research/REPO_SCORECARD.csv`, with the decisions in `docs/research/REUSE_DECISIONS.md`. None was installed and run for the study |
| List of all parts made by others, fixed versions | Done | `docs/research/THIRD_PARTY.md`, compared with the program by a test in `ui/src/workspaces/preferences/preferences.test.ts` |
| Installation from nothing | Done | By hand on Linux: a clean copy with empty caches was built and started with `scripts/start.sh`, and `scripts/smoke.sh` passed |
| Checks by someone who did not write the code | Partly | Nine separate checks on 26 December 2026: safety and money, time, security, both halves of the screens, looks, browsers, the interface to the engine, and this document. All were made by the same team, on one Linux computer |
