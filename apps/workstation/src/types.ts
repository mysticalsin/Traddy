export type WorkspaceId =
  | "command-center"
  | "terminal"
  | "market"
  | "news"
  | "strategy-ide"
  | "backtest"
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
