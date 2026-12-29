export type WorkspaceId =
  | "command-center"
  | "terminal"
  | "market"
  | "news"
  | "strategy-ide"
  | "backtest"
  | "risk-options"
  | "replay"
  | "journal"
  | "funded-accounts"
  | "library"
  | "swarm"
  | "memory"
  | "enterprise";

export interface Candle {
  symbol: string;
  timeframe: string;
  open_time_ms: number;
  close_time_ms: number;
  open: string;
  high: string;
  low: string;
  close: string;
  volume: string;
  spread_ticks: number;
  is_closed: boolean;
  source: string;
  is_synthetic: boolean;
}

export interface ChartProfile {
  id: string;
  name: string;
  provenance: string;
  provisional: boolean;
  background: string;
  surface_gradient_top?: string;
  grid: string;
  text: string;
  crosshair: string;
  candle_bull_body: string;
  candle_bull_border: string;
  candle_bull_wick: string;
  candle_bear_body: string;
  candle_bear_border: string;
  candle_bear_wick: string;
  level_resistance: string;
  level_key_intermediate: string;
  level_support: string;
  level_pivot: string;
  ma_18?: string;
  ema_8?: string;
  fvg_bull?: string;
  fvg_bear?: string;
  fib_levels?: Array<{ ratio: number; color: string; enabled: boolean }>;
}

export interface KeyLevel {
  id: string;
  kind: string;
  timeframe: string;
  price: string;
  created_at_ms: number;
  touch_count: number;
  wick_sweep_count: number;
  invalidated: boolean;
  source_rule_id: string;
}

export interface FairValueGap {
  id: string;
  timeframe: string;
  direction: "BUY" | "SELL";
  zone_low: string;
  zone_high: string;
  created_at_ms: number;
  mitigated: boolean;
}

export interface RejectedSetup {
  id: string;
  symbol: string;
  timestamp_ms: number;
  direction?: string;
  rejection_code: string;
  detail: string;
  source_rule_id: string;
  price_at_rejection: string;
}

export interface WaveTransition {
  timestamp_ms: number;
  from: string;
  to: string;
  reason: string;
  source_rule_id: string;
}

export interface GroupScore {
  group: string;
  polarity: string;
  deduplicated_strength: number;
  raw_signal_count: number;
  effective_independent_count: number;
  explanations: string[];
}

export interface MarketStateSnapshot {
  schema_version: string;
  snapshot_id: string;
  symbol: string;
  event_time_ms: number;
  ingestion_time_ms: number;
  source: string;
  is_synthetic: boolean;
  data_quality_ok: boolean;
  feed_age_ms: number;
  last_price: string;
  session: string;
  htf_bias: string;
  wave_state: string;
  key_levels: KeyLevel[];
  recent_reactions: Array<{ level_id: string; level_price: string; reaction: string; observed_at_ms: number }>;
  wave_quality: {
    hypothesis_only: boolean;
    atr: number;
    displacement_atr_multiple: number;
    directional_efficiency: number;
    bar_overlap_ratio: number;
    retracement_depth: number;
    spread_to_atr_ratio: number;
  };
  active_news_context: string[];
  confluence: {
    mode: string;
    posture: string;
    proposed_side?: string;
    diagnostic_score: number;
    independent_supporting_groups: number;
    group_scores: GroupScore[];
    contrary_evidence: string[];
    abstention_reasons: string[];
    source_rule_ids: string[];
  };
  uncertainty: number;
}

export interface AdversarialSubmission {
  role: string;
  blinded_before_peer_visibility: boolean;
  stance: string;
  confidence: number;
  cited_evidence_ids: string[];
  counterexample: string;
  rationale: string;
}

export interface AdversarialVerdict {
  verdict_id: string;
  approved_for_risk_gate: boolean;
  proposed_side?: string;
  support_count: number;
  oppose_count: number;
  abstain_count: number;
  veto_count: number;
  submissions: AdversarialSubmission[];
  judge_summary: string;
  prompt_injection_detected: boolean;
}

export interface StrategyRuleNode {
  node_id: string;
  kind: string;
  enabled: boolean;
  timeframe: string;
  source_rule_id: string;
  expression: string;
  invalidation_note: string;
  params?: {
    min_body_ratio_pct?: number | null;
    stop_buffer_ticks?: number | null;
    tp1_partial_pct?: number | null;
    move_sl_to_be?: boolean | null;
  };
}

export interface StrategyIr {
  id: string;
  name: string;
  version: string;
  source_rule_ids: string[];
  indication_tf: string;
  confirmation_tf: string;
  pivot_left: number;
  pivot_right: number;
  require_body_close: boolean;
  require_fvg_or_discount: boolean;
  enforce_session_windows: boolean;
  risk_pct_per_trade: string;
  tp1_rr: string;
  tp2_rr: string;
  commission_bps: string;
  slippage_ticks: number;
  rule_nodes?: StrategyRuleNode[];
}

/* ==================== VIBE-TRADING QUANT, RISK, OPTIONS, SHADOW & DESK TYPES ==================== */

export interface MaxDrawdownAnalysis {
  max_drawdown: number;
  max_drawdown_pct: number;
  peak_index: number;
  trough_index: number;
  recovery_index: number | null;
  recovered: boolean;
  underwater_duration: number;
  trough_to_recovery_duration: number | null;
  total_drawdown_duration: number;
}

export type RiskContributionStatus =
  | "OK"
  | "INSUFFICIENT_OBSERVATIONS"
  | "ZERO_VARIANCE"
  | "INVALID_PARAMETERS";

export interface AssetRiskContribution {
  symbol: string;
  weight: number;
  risk_contribution: number | null;
  contribution_pct: number | null;
  marginal_volatility: number | null;
  asset_annualized_volatility: number | null;
  is_hedge: boolean;
}

export interface PortfolioRiskXray {
  confidence: number;
  periods_per_year: number;
  sample_observations: number;
  active_symbols: string[];
  excluded_zero_weight_symbols: string[];
  gross_exposure: number;
  net_exposure: number;
  hhi: number | null;
  effective_n: number | null;
  diversification_ratio: number | null;
  mean_period_return: number | null;
  period_volatility: number | null;
  annualized_return: number | null;
  annualized_volatility: number | null;
  downside_deviation_annualized: number | null;
  sharpe_ratio: number | null;
  historical_var: number | null;
  parametric_var: number | null;
  historical_cvar: number | null;
  ulcer_index: number | null;
  pain_index: number | null;
  max_drawdown: MaxDrawdownAnalysis | null;
  contribution_status: RiskContributionStatus;
  risk_contributions: AssetRiskContribution[];
  provenance_note: string;
  warnings: string[];
}

export type BaselZone = "GREEN" | "YELLOW" | "RED";

export interface KupiecPofResult {
  observations: number;
  violations: number;
  expected_violations: number;
  violation_rate: number;
  expected_rate: number;
  lr_pof: number;
  p_value: number;
  pass_5pct: boolean;
}

export interface ChristoffersenIndependenceResult {
  n00: number;
  n01: number;
  n10: number;
  n11: number;
  prob_breach_after_calm: number;
  prob_breach_after_breach: number;
  lr_ind: number;
  p_value: number;
  identified: boolean;
  pass_5pct: boolean;
}

export interface ChristoffersenConditionalCoverageResult {
  lr_cc: number;
  p_value: number;
  pass_5pct: boolean;
}

export interface BaselTrafficLightResult {
  zone: BaselZone;
  violations: number;
  observations: number;
  scaled_250d_violations: number;
  cumulative_probability: number;
  scaling_factor: number | null;
  scaling_factor_basis: string;
}

export interface VarBacktestReport {
  confidence: number;
  observations: number;
  violations: number;
  dropped_observations: number;
  breach_indices: number[];
  kupiec: KupiecPofResult | null;
  independence: ChristoffersenIndependenceResult | null;
  conditional_coverage: ChristoffersenConditionalCoverageResult | null;
  traffic_light: BaselTrafficLightResult | null;
  warnings: string[];
}

export type CorrelationRegimeLabel =
  | "DECOUPLED"
  | "NORMAL"
  | "ELEVATED_CO_MOVEMENT"
  | "CRISIS_CONVERGENCE";

export interface CorrelationPair {
  symbol_a: string;
  symbol_b: string;
  baseline_corr: number | null;
  recent_corr: number | null;
  delta: number | null;
}

export interface CorrelationRegimeReport {
  symbols: string[];
  recent_window: number;
  baseline_matrix: Array<Array<number | null>>;
  recent_matrix: Array<Array<number | null>>;
  all_pairs: CorrelationPair[];
  top_positive_pairs: CorrelationPair[];
  top_negative_pairs: CorrelationPair[];
  biggest_regime_shifts: CorrelationPair[];
  baseline_stress_index: number | null;
  recent_stress_index: number | null;
  stress_delta: number | null;
  regime_label: CorrelationRegimeLabel;
  warnings: string[];
}

export interface RiskXrayApiResponse {
  xray: PortfolioRiskXray;
  var_backtest: VarBacktestReport;
  correlations: CorrelationRegimeReport;
  active_weights: Record<string, number>;
  symbols: string[];
  provenance: string;
}

export type OptionKind = "CALL" | "PUT" | "UNDERLYING";

export interface OptionLeg {
  kind: OptionKind;
  strike: number;
  expiry_years: number;
  iv: number;
  quantity: number;
  entry_price?: number | null;
}

export interface OptionsStrategySpec {
  name: string;
  spot: number;
  risk_free_rate: number;
  dividend_yield: number;
  legs: OptionLeg[];
}

export interface OptionGreeks {
  price: number;
  delta: number;
  gamma: number;
  vega: number;
  theta: number;
  rho: number;
}

export interface OptionsPayoffReport {
  primary_name: string;
  alternative_name: string | null;
  spot: number;
  net_greeks: OptionGreeks;
  alternative_net_greeks: OptionGreeks | null;
  entry_cost: number;
  alternative_entry_cost: number | null;
  breakevens: number[];
  alternative_breakevens: number[] | null;
  max_profit: number;
  max_loss: number;
  profit_unbounded: boolean;
  loss_unbounded: boolean;
  alternative_max_profit: number | null;
  alternative_max_loss: number | null;
  spot_grid: number[];
  expiry_payoff_curve: number[];
  pre_expiry_payoff_curve: number[];
  alternative_expiry_payoff_curve: number[] | null;
  alternative_pre_expiry_payoff_curve: number[] | null;
  iv_shifts: number[];
  pnl_grid: number[][];
  relative_pnl_grid: number[][] | null;
  limitations: string[];
}

export interface IvObservation {
  strike: number;
  time_to_expiry: number;
  implied_volatility: number;
}

export interface IvSliceDiagnostic {
  time_to_expiry: number;
  observations: number;
  status: string;
  reason: string | null;
  tolerance: number | null;
  vertical_spreads: number;
  butterflies: number;
}

export interface IvSurfaceFinding {
  kind: string;
  time_to_expiry: number;
  strikes: number[];
  value: number;
  lower_bound: number;
  upper_bound: number | null;
  tolerance: number;
}

export interface IvSurfaceDiagnostics {
  basis: string;
  scope: string;
  spot: number;
  risk_free_rate: number;
  dividend_yield: number;
  vertical_spreads: number;
  butterflies: number;
  violation_count: number;
  findings_limit: number;
  clean: boolean;
  slices: IvSliceDiagnostic[];
  findings: IvSurfaceFinding[];
  model_price_note: string;
}

export interface OptionsLabApiResponse {
  spot: number;
  symbol: string;
  presets: OptionsStrategySpec[];
  payoff: OptionsPayoffReport;
  iv_diagnostics: IvSurfaceDiagnostics;
  default_iv_observations: IvObservation[];
}

export type AlphaFamily = "ALPHA101" | "QLIB158" | "GTJA191" | "ACADEMIC";
export type AlphaStatus = "ALIVE" | "REVERSED" | "DEAD";

export interface AlphaHorizonMetrics {
  horizon_bars: number;
  pearson_ic: number;
  spearman_rank_ic: number;
  icir: number;
  sample_size: number;
}

export interface AlphaFactorScore {
  id: string;
  family: AlphaFamily;
  name: string;
  formula: string;
  best_horizon_bars: number;
  best_pearson_ic: number;
  best_spearman_rank_ic: number;
  best_icir: number;
  status: AlphaStatus;
  horizons: AlphaHorizonMetrics[];
}

export interface FactorCostReplayReport {
  factor_id: string;
  direction: number;
  periods: number;
  gross_return_pct: number;
  net_return_pct: number;
  gross_sharpe: number;
  net_sharpe: number;
  cost_drag_bps: number;
  turnover_pct: number;
  adv_utilization_pct: number;
  capped_rebalances: number;
}

export interface AlphaZooReport {
  symbol: string;
  bar_count: number;
  horizons: number[];
  factors: AlphaFactorScore[];
  top_factor_id: string | null;
  cost_replay: FactorCostReplayReport | null;
}

export interface StrategyWindowMetrics {
  strategy_id: string;
  name: string;
  period_return_pct: number;
  max_drawdown_pct: number;
  sharpe: number;
  calmar: number;
}

export interface AlignedComparisonPoint {
  timestamp_ms: number;
  normalized_a: number;
  normalized_b: number;
  spread_pp: number;
}

export interface StrategyComparisonReport {
  aligned_points: number;
  start_timestamp_ms: number | null;
  end_timestamp_ms: number | null;
  strategy_a: StrategyWindowMetrics;
  strategy_b: StrategyWindowMetrics;
  return_gap_pp: number;
  max_drawdown_gap_pp: number;
  sharpe_gap: number;
  normalized_curve: AlignedComparisonPoint[];
}

export type DecayStatus = "HEALTHY" | "WATCH" | "DECAYING";
export type DecayRecommendationGate = "RECOMMENDABLE" | "CAUTION_MONITOR" | "PAUSED_DECAY";

export interface StrategyDecayReport {
  strategy_id: string;
  name: string;
  sample_points: number;
  full_sample_sharpe: number;
  recent_window_sharpe: number;
  full_max_drawdown_pct: number;
  recent_max_drawdown_pct: number;
  rolling_drawdown_trend_pp: number;
  edge_retention_ratio: number;
  estimated_half_life_bars: number | null;
  status: DecayStatus;
  recommendation_gate: DecayRecommendationGate;
  diagnostic_note: string;
}

export interface StrategyCompareApiResponse {
  symbol: string;
  available_strategies: Array<{ id?: string; strategy_id?: string; name: string } | string>;
  strategy_a_id: string;
  strategy_b_id: string;
  total_shared_bars: number;
  comparison: StrategyComparisonReport;
  decay_reports: StrategyDecayReport[];
}

export type ShadowTradeAction = "KEPT" | "FILTERED_OUT" | "RISK_CAPPED";

export interface ShadowTradeDiff {
  trade_id: string;
  timestamp: number;
  symbol: string;
  side: string;
  session: string;
  action: ShadowTradeAction;
  reason_codes: string[];
  actual_net_pnl_usd: number;
  shadow_net_pnl_usd: number;
  pnl_delta_usd: number;
  actual_r: number;
  shadow_r: number;
  actual_fees_usd: number;
  shadow_fees_usd: number;
}

export interface BehavioralLeakSummary {
  tag: string;
  trade_count: number;
  total_pnl_impact_usd: number;
  total_r_impact: number;
  fees_wasted_usd: number;
}

export interface ShadowEquityPoint {
  timestamp: number;
  trade_id: string;
  equity: number;
}

export interface ShadowAccountReport {
  starting_equity: number;
  total_trades: number;
  kept_trades: number;
  filtered_trades: number;
  risk_capped_trades: number;
  actual_net_pnl: number;
  shadow_net_pnl: number;
  behavioral_alpha_usd: number;
  behavioral_alpha_r: number;
  actual_fees: number;
  shadow_fees: number;
  fees_saved_usd: number;
  actual_win_rate: number;
  shadow_win_rate: number;
  actual_max_dd_pct: number;
  shadow_max_dd_pct: number;
  actual_curve: ShadowEquityPoint[];
  shadow_curve: ShadowEquityPoint[];
  top_behavioral_leaks: BehavioralLeakSummary[];
  trade_diffs: ShadowTradeDiff[];
}

export interface ShadowAccountApiResponse {
  symbol: string;
  stream: string;
  report: ShadowAccountReport;
}

export interface DeskSeatSpec {
  seat_id: string;
  role_title: string;
  stage: string;
  mandate: string;
}

export interface DeskPreset {
  id: string;
  title: string;
  description: string;
  workflow_pattern: string;
  max_step_attempts: number;
  seats: DeskSeatSpec[];
}

export type DeskDecision = "PROCEED_PAPER_RESEARCH" | "HOLD_WAIT" | "VETO_RISK_LIMIT";

export interface DeskRunContext {
  symbol: string;
  bias: string;
  score: number;
  verdict: string;
  dsr: number;
  pbo: number;
  var_status: string;
  correlation_stress: number;
  behavioral_alpha_usd: number;
  funded_dd_headroom_pct: number;
  macro_regime: string;
}

export interface DeskSeatFinding {
  seat_id: string;
  role_title: string;
  stage: string;
  stance: string;
  attempt: number;
  max_attempts: number;
  finding: string;
  evidence_metrics: string[];
}

export interface DeskRunRecord {
  id: string;
  tenant_id: string;
  preset_id: string;
  preset_title: string;
  symbol: string;
  prompt: string;
  context: DeskRunContext;
  decision: DeskDecision;
  confidence: number;
  executive_summary: string;
  seat_findings: DeskSeatFinding[];
  bull_points: string[];
  bear_objections: string[];
  step_budget_cap: number;
  attempts_used: number;
  estimated_cost_usd: number;
  checkpoint_digest: string;
  resumable: boolean;
  created_at: string;
}

export type DeliveryChannel =
  | "DRY_RUN_OUTBOX"
  | "SLACK_WEBHOOK"
  | "DISCORD_WEBHOOK"
  | "TELEGRAM_BOT"
  | "EMAIL_SMTP";

export interface ResearchPlaybook {
  id: string;
  title: string;
  description: string;
  suggested_cron: string;
  default_channel: DeliveryChannel;
  recommended_desk_preset: string;
  required_sections: string[];
  boundaries: string[];
}

export type AlertTriggerKind =
  | "SCORE_ABOVE"
  | "FUNDED_DD_HEADROOM_BELOW"
  | "CORRELATION_STRESS_ABOVE"
  | "PBO_OVERFIT_ABOVE"
  | "DSR_BELOW"
  | "BEHAVIORAL_ALPHA_BELOW"
  | "VAR_STATUS_BREACH"
  | "MACRO_REGIME_ALERT";

export interface AlertRule {
  id: string;
  tenant_id: string;
  name: string;
  trigger_kind: AlertTriggerKind;
  threshold: number;
  channel: DeliveryChannel;
  enabled: boolean;
  last_triggered_at: string | null;
}

export interface OutboxDelivery {
  id: string;
  tenant_id: string;
  rule_or_playbook_id: string;
  title: string;
  channel: DeliveryChannel;
  status: string;
  payload_preview: string;
  masked_error: string | null;
  created_at: string;
  sha256_digest: string;
}

export interface ScheduleStateResponse {
  playbooks: ResearchPlaybook[];
  alert_rules: AlertRule[];
  outbox: OutboxDelivery[];
}

export interface McpToolDef {
  name: string;
  description: string;
  category?: string;
  read_only?: boolean;
  input_schema?: Record<string, unknown>;
}

export interface McpManifestResponse {
  server_name: string;
  version: string;
  transports: string[];
  live_orders_barred_off_mcp: boolean;
  api_cost_usd: number;
  tool_count: number;
  tools: McpToolDef[];
  client_configs: Record<string, unknown>;
}

export interface SectorAttributionEffect {
  sector: string;
  portfolio_weight: number;
  benchmark_weight: number;
  active_weight: number;
  portfolio_return: number;
  benchmark_return: number;
  allocation: number;
  selection: number;
  interaction: number;
  total_effect: number;
}

export interface BrinsonResult {
  period_label: string;
  sectors: SectorAttributionEffect[];
  portfolio_return: number;
  benchmark_return: number;
  active_return: number;
  allocation: number;
  selection: number;
  interaction: number;
  identity_residual: number;
}

export interface LinkedSectorEffect {
  sector: string;
  allocation: number;
  selection: number;
  interaction: number;
  total_effect: number;
}

export interface LinkedAttribution {
  periods_linked: number;
  sectors: LinkedSectorEffect[];
  portfolio_return: number;
  benchmark_return: number;
  active_return: number;
  allocation: number;
  selection: number;
  interaction: number;
  identity_residual: number;
  scaling_factors: number[];
}

export interface BrinsonAttributionBundle {
  periods: BrinsonResult[];
  linked: LinkedAttribution;
  portfolio_weights: Record<string, number>;
  benchmark_weights: Record<string, number>;
  symbols: string[];
  provenance: string;
}

export interface RebalanceProposalRow {
  symbol: string;
  current_weight: number;
  target_weight: number;
  drift_bps: number;
  current_value_usd: number;
  target_value_usd: number;
  delta_value_usd: number;
  action: "INCREASE_ALLOCATION" | "REDUCE_ALLOCATION" | "HOLD" | string;
  estimated_cost_usd: number;
}

export interface RebalanceProposalReport {
  value_only_proposal: boolean;
  executes_orders: boolean;
  provenance_note: string;
  total_equity_usd: number;
  slippage_bps: number;
  current_gross_weight: number;
  target_gross_weight: number;
  one_way_turnover_pct: number;
  total_estimated_cost_usd: number;
  estimated_cost_bps: number;
  net_delta_check_usd: number;
  rows: RebalanceProposalRow[];
}

/* ==================== VESPER UNFAIR EDGE LIVE INTELLIGENCE & 8-SCRIPT SUITE ==================== */

export type NewsPlatformBrand =
  | "FOREXFACTORY"
  | "MYFXBOOK"
  | "FOREXLIVE"
  | "WHITE_HOUSE"
  | "FEDERAL_REGISTER"
  | "X_OFFICIAL"
  | "FED"
  | "ECB"
  | "BOE"
  | "BOJ"
  | "CNBC"
  | "WIRE";

export interface TonyVfiPoint {
  open_time_ms: number;
  close_time_ms: number;
  ltf_k: number;
  ltf_d: number;
  vfi_hist: number;
  mid_k: number;
  macro_k: number;
  will_centered: number;
  sync_diff: number;
  is_synced: boolean;
  ema200: number | null;
  adx14: number | null;
  macro_uptrend: boolean;
  diamond_up: boolean;
  diamond_down: boolean;
  cross_up: boolean;
  cross_dn: boolean;
  waterfall_buy: boolean;
  waterfall_sell: boolean;
  tony_buy: boolean;
  tony_sell: boolean;
}

export interface TonyVfiSignal {
  bar_idx: number;
  open_time_ms: number;
  close_time_ms: number;
  direction: "BUY" | "SELL";
  close_price: number;
  ltf_k: number;
  ltf_d: number;
  mid_k: number;
  macro_k: number;
  sync_diff: number;
  adx14: number | null;
  had_recent_diamond: boolean;
}

export interface TonyVfiReport {
  symbol: string;
  timeframe: string;
  latest: TonyVfiPoint | null;
  points: TonyVfiPoint[];
  recent_signals: TonyVfiSignal[];
}

export interface StructureBreakEvent {
  tier: "INTERNAL" | "SWING";
  kind: "BOS" | "CHOCH";
  direction: "BUY" | "SELL";
  level_price: number;
  pivot_bar_idx: number;
  pivot_time_ms: number;
  broken_bar_idx: number;
  broken_at_ms: number;
}

export interface StrongWeakLevel {
  kind: "STRONG_HIGH" | "WEAK_HIGH" | "STRONG_LOW" | "WEAK_LOW";
  price: number;
  bar_idx: number;
  time_ms: number;
}

export interface SmcOrderBlock {
  id: string;
  tier: "INTERNAL" | "SWING";
  direction: "BUY" | "SELL";
  formed_bar_idx: number;
  formed_at_ms: number;
  confirmed_at_ms: number;
  zone_low: number;
  zone_high: number;
  status: "ACTIVE" | "MITIGATED" | "INVALIDATED";
}

export interface BreakerBlock {
  id: string;
  direction: "BUY" | "SELL";
  formed_bar_idx: number;
  formed_at_ms: number;
  flipped_bar_idx: number;
  flipped_at_ms: number;
  zone_low: number;
  zone_high: number;
  status: "ACTIVE" | "MITIGATED" | "INVALIDATED";
}

export interface LiquidityPool {
  id: string;
  kind: "EQH" | "EQL";
  price: number;
  tolerance: number;
  formed_bar_idx: number;
  formed_at_ms: number;
  confirmed_at_ms: number;
  touch_count: number;
  status: "UNSWEPT" | "SWEPT";
  swept_bar_idx: number | null;
  swept_at_ms: number | null;
}

export interface GhostLiquidityLine {
  id: string;
  session: "ASIA" | "LONDON";
  side: "HIGH" | "LOW";
  trading_day_key: number;
  price: number;
  start_bar_idx: number;
  start_time_ms: number;
  emitted_at_ms: number;
  end_bar_idx: number;
  end_time_ms: number;
  swept: boolean;
  swept_bar_idx: number | null;
  swept_at_ms: number | null;
}

export interface ManipulationZone {
  id: string;
  kind: "BULLISH_JUDAS_SWEEP" | "BEARISH_JUDAS_SWEEP" | "STOP_HUNT_REVERSAL";
  direction: "BUY" | "SELL";
  formed_bar_idx: number;
  formed_at_ms: number;
  confirmed_at_ms: number;
  zone_low: number;
  zone_high: number;
  swept_pool_price: number;
  initial_score: number;
  has_displacement_fvg: boolean;
  has_choch_reclaim: boolean;
  in_killzone: boolean;
  status: "ACTIVE" | "MITIGATED" | "INVALIDATED";
}

export interface GoldenFibSnapshot {
  valid: boolean;
  direction: "BUY" | "SELL";
  anchor_low: number;
  anchor_high: number;
  range_pips: number;
  fib_levels: Array<{ ratio_pct: number; price: number }>;
  golden_zone: [number, number];
  auto_ote: [number, number];
  fvg_gz_overlaps: Array<{
    fvg_id: string;
    direction: "BUY" | "SELL";
    overlap_low: number;
    overlap_high: number;
  }>;
  golden_zone_touched: boolean;
  trend_score_pct: number;
}

export interface FvgQualityBox {
  id: string;
  direction: "BUY" | "SELL";
  formed_bar_idx: number;
  formed_at_ms: number;
  zone_low: number;
  zone_high: number;
  fill_pct: number;
  touch_count: number;
  quality_score: number;
  state: "FRESH" | "PARTIAL" | "EFFECTIVELY_FILLED" | "FILLED";
}

export interface TurkImbalanceBox {
  id: string;
  direction: "BUY" | "SELL";
  formed_bar_idx: number;
  formed_at_ms: number;
  zone_low: number;
  zone_high: number;
}

export interface SrProClusterZone {
  center_price: number;
  zone_low: number;
  zone_high: number;
  strength: number;
  oldest_bar_idx: number;
  is_support: boolean;
}

export interface ManipulationToolkitReport {
  symbol: string;
  timeframe: string;
  latest_close_time_ms: number | null;
  internal_trend: "BUY" | "SELL" | null;
  swing_trend: "BUY" | "SELL" | null;
  structure_breaks: StructureBreakEvent[];
  strong_weak_levels: StrongWeakLevel[];
  premium_discount: {
    range_low: number;
    range_high: number;
    premium_zone: [number, number];
    equilibrium_zone: [number, number];
    discount_zone: [number, number];
    current_pct: number;
    classification: "PREMIUM" | "EQUILIBRIUM" | "DISCOUNT";
  } | null;
  order_blocks: SmcOrderBlock[];
  breaker_blocks: BreakerBlock[];
  liquidity_pools: LiquidityPool[];
  ghost_liquidity_lines: GhostLiquidityLine[];
  manipulation_zones: ManipulationZone[];
  inducement_warnings: Array<{
    kind: string;
    code: string;
    bar_idx: number;
    observed_at_ms: number;
    price: number;
    detail: string;
  }>;
  golden_fib: GoldenFibSnapshot;
  fvg_boxes: FvgQualityBox[];
  turk_imbalances: TurkImbalanceBox[];
  sr_pro_zones: SrProClusterZone[];
  range_284_high: number | null;
  range_284_low: number | null;
  mtf_ema_20_50_bull: Array<boolean | null>;
  overlays: {
    ema50: Array<number | null>;
    ema100: Array<number | null>;
    ema200: Array<number | null>;
    zlma15: Array<number | null>;
    daily_vwap: Array<number | null>;
    session_levels: {
      pdh: number | null;
      pdl: number | null;
      pwh: number | null;
      pwl: number | null;
      asia_high: number | null;
      asia_low: number | null;
      asia_mid: number | null;
      london_high: number | null;
      london_low: number | null;
      london_mid: number | null;
      ny_high: number | null;
      ny_low: number | null;
      ny_mid: number | null;
    };
  };
}

export interface CrystalBallReport {
  trail: string[];
  market_phase: string;
  hl_prob_pct: number;
  hh_prob_pct: number;
  ll_prob_pct: number;
  lh_prob_pct: number;
  matched_windows: number;
  top_similarity_score: number;
  ha_streak: number;
  target_zone: [number, number] | null;
}

export interface SinNyBoxPlan {
  trading_day_key: number;
  box_high: number | null;
  box_low: number | null;
  box_mid: number | null;
  ema50_1h: number | null;
  daily_vwap: number | null;
  status: string;
  entry: number | null;
  stop_loss: number | null;
  take_profit_3r: number | null;
}

export interface SinIccSniperReport {
  mode: "SNIPER" | "BALANCED" | "AGGRESSIVE";
  active_killzone: string | null;
  mtf_ema200_bull: boolean[];
  zlma15: number | null;
  ppo_slope: number;
  rvol20: number;
  adx14: number | null;
  latest_signal: {
    bar_idx: number;
    close_time_ms: number;
    direction: "BUY" | "SELL";
    mode: string;
    killzone: string | null;
    entry: number;
    stop_loss: number;
    take_profit_2r: number;
    auto_ote_zone: [number, number] | null;
    rejection_ob_zone: [number, number];
  } | null;
}

export interface CrystalBallSinReport {
  symbol: string;
  timeframe: string;
  latest_close_time_ms: number | null;
  crystal_ball: CrystalBallReport;
  ny_box_plan: SinNyBoxPlan;
  icc_sniper: SinIccSniperReport;
}

export interface InstitutionalOrderLevel {
  level_id: string;
  symbol: string;
  kind: "RESTING_BID" | "RESTING_OFFER" | "STOP_CLUSTER" | "NY_CUT_OPTION_EXPIRY";
  price: number;
  price_decimal: string;
  size_text: string | null;
  note: string;
  source_id: string;
  source_url: string;
  headline_id: string;
  published_at_ms: number;
}

export interface LiveNewsHeadline {
  headline_id: string;
  source_id: string;
  category: string;
  title: string;
  summary: string;
  link: string;
  published_at_ms: number;
  fetched_at_ms: number;
  platform_brand: string;
  shock_tier: string;
  affected_symbols: string[];
  fast_edge_priority: number;
}

export interface FeedSourceHealth {
  source_id: string;
  platform_brand: string;
  url: string;
  ok: boolean;
  http_status: number | null;
  items_parsed: number;
  latency_ms: number;
  cache_hit_304: boolean;
  error: string | null;
}

export interface FusedMacroEvent {
  event_key: string;
  title: string;
  country: string;
  release_time_ms: number;
  impact: "HIGH" | "MEDIUM" | "LOW" | "HOLIDAY" | "UNKNOWN";
  sources: string[];
  actual_raw: string;
  forecast_raw: string;
  previous_raw: string;
  actual_value: number | null;
  forecast_value: number | null;
  previous_value: number | null;
  unit: string;
  surprise_tempete_ac: number | null;
  surprise_calme_ap: number | null;
  sami_intensity: number | null;
  sami_phase_note: string;
  symbol_biases: Array<{
    symbol: string;
    direction: "BUY" | "SELL";
    model_label: string;
    rationale: string;
  }>;
  url: string | null;
}

export interface LiveMacroCalendarReport {
  evaluated_at_ms: number;
  blackout_pre_mins: number;
  blackout_post_mins: number;
  is_red_folder_blackout: boolean;
  active_blackout_event: string | null;
  next_red_event_title: string | null;
  next_red_event_countdown_secs: number | null;
  events: FusedMacroEvent[];
}

export interface TenantLiveIntelSettings {
  feed_mode: "SYNTHETIC_SANDBOX" | "LIVE_PUBLIC_DELAYED" | string;
  strict_prop_blackout_lock: boolean;
  blackout_pre_mins: number;
  blackout_post_mins: number;
  sniper_mode: "SNIPER" | "BALANCED" | "AGGRESSIVE" | string;
  last_sync_at_ms: number | null;
  last_source_health: FeedSourceHealth[];
}

export interface FullIntelSuitePayload {
  symbol: string;
  timeframe: string;
  feed_mode: string;
  as_of_ms: number;
  basis_proxy_symbol: string | null;
  tony_vfi: TonyVfiReport;
  manipulation: ManipulationToolkitReport;
  crystal_ball_sin: CrystalBallSinReport;
  orderflow_levels: InstitutionalOrderLevel[];
  recent_headlines: LiveNewsHeadline[];
  macro_calendar: LiveMacroCalendarReport;
}

export interface IntelSuiteResponse {
  settings: TenantLiveIntelSettings;
  suite: FullIntelSuitePayload;
}

export interface IntelLiveNewsResponse {
  settings: TenantLiveIntelSettings;
  x_official_api_configured: boolean;
  macro_calendar: LiveMacroCalendarReport;
  headlines: LiveNewsHeadline[];
  orderflow_levels: InstitutionalOrderLevel[];
  source_health: FeedSourceHealth[];
}

export interface ExecutionBlueprint {
  side: "BUY" | "SELL";
  entry: string;
  structural_sl: string;
  tp1_price: string;
  tp2_price: string;
  rr_ratio: number;
  standard_qty: string;
  funded_headroom_clamped_qty: string;
  risk_usd: string;
  rationale: string;
}

export interface SetupRadarRow {
  symbol: string;
  feed_mode: string;
  composite_edge_score: number;
  direction: "BUY" | "SELL" | null;
  conviction_tier: "A_PLUS_GOD_MODE" | "HIGH_CONFLUENCE" | "WATCHLIST" | "BLOCKED_OR_WAIT";
  tony_vfi_badge: string;
  ny_box_badge: string;
  sniper_badge: string;
  manipulation_badge: string;
  golden_zone_fvg_badge: string;
  crystal_ball_summary: string;
  orderflow_proximity_note: string | null;
  sami_macro_badge: string;
  fast_edge_headline_badge: string | null;
  mistake_shield_warnings: string[];
  blackout_capped: boolean;
  blueprint: ExecutionBlueprint | null;
}

export interface SetupRadarReport {
  evaluated_at_ms: number;
  is_red_folder_blackout: boolean;
  next_red_event_countdown_secs: number | null;
  rows: SetupRadarRow[];
}

export interface PineScriptPreset {
  id: string;
  title: string;
  short_title: string;
  filename: string;
  sha256: string;
  provenance: string;
  pine_version: number;
  overlay: boolean;
  source_code: string;
}
