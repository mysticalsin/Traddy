import React, { useId } from "react";

export type AgentlyTone = "ink" | "ok" | "warn" | "danger";

function toneColorVar(tone: AgentlyTone = "ink"): string {
  switch (tone) {
    case "ok":
      return "var(--positive)";
    case "warn":
      return "var(--warning)";
    case "danger":
      return "var(--negative)";
    case "ink":
    default:
      return "var(--ink)";
  }
}

export interface EditorialHeaderStat {
  label: React.ReactNode;
  value?: React.ReactNode;
  tone?: "ok" | "warn" | "danger" | "";
}

export interface EditorialHeaderProps {
  title: React.ReactNode;
  mutedSubtitle?: React.ReactNode;
  subtitle?: React.ReactNode;
  stats?: ReadonlyArray<EditorialHeaderStat>;
  actions?: React.ReactNode;
  className?: string;
}

/**
 * Standardized Agently editorial workspace header with two-tone title,
 * tabular status dot strip, and right-aligned action cluster.
 */
export const EditorialHeader: React.FC<EditorialHeaderProps> = ({
  title,
  mutedSubtitle,
  subtitle,
  stats,
  actions,
  className = "",
}) => {
  return (
    <div className={`page-header ${className}`.trim()}>
      <div style={{ minWidth: 0 }}>
        <h1 className="page-title">
          {title}
          {mutedSubtitle ? (
            <>
              {" "}
              <span className="page-title-muted">{mutedSubtitle}</span>
            </>
          ) : null}
        </h1>
        {subtitle ? <p className="page-subtitle">{subtitle}</p> : null}
        {stats && stats.length > 0 ? (
          <div className="ag-dot-strip">
            {stats.map((s, idx) => (
              <span key={idx} className="ag-dot-stat">
                <span className={`ag-dot ${s.tone || ""}`.trim()} />
                {s.value !== undefined && s.value !== null ? (
                  <>
                    <span>{s.label}</span>
                    <strong>{s.value}</strong>
                  </>
                ) : (
                  <span>{s.label}</span>
                )}
              </span>
            ))}
          </div>
        ) : null}
      </div>
      {actions ? <div className="row">{actions}</div> : null}
    </div>
  );
};

export interface RingGaugeProps {
  value: number;
  max?: number;
  size?: number;
  strokeWidth?: number;
  tone?: AgentlyTone;
  centerLabel?: React.ReactNode;
  sublabel?: React.ReactNode;
  className?: string;
}

/**
 * Crisp circular SVG gauge with rounded caps and tabular center readout.
 */
export const RingGauge: React.FC<RingGaugeProps> = ({
  value,
  max = 100,
  size = 72,
  strokeWidth = 5,
  tone = "ink",
  centerLabel,
  sublabel,
  className = "",
}) => {
  const safeMax = Number.isFinite(max) && max > 0 ? max : 100;
  const safeVal = Number.isFinite(value) ? value : 0;
  const pct = Math.max(0, Math.min(1, safeVal / safeMax));
  const r = Math.max(6, (size - strokeWidth * 2) / 2);
  const cx = size / 2;
  const cy = size / 2;
  const circumference = 2 * Math.PI * r;
  const dashOffset = circumference * (1 - pct);
  const stroke = toneColorVar(tone);

  return (
    <div
      className={`ag-ring-gauge ${className}`.trim()}
      style={{ display: "inline-flex", flexDirection: "column", alignItems: "center", gap: 4 }}
    >
      <div className="ag-ring-wrap" style={{ width: size, height: size }}>
        <svg
          width={size}
          height={size}
          viewBox={`0 0 ${size} ${size}`}
          role="img"
          aria-label={`Gauge ${Math.round(pct * 100)}%`}
          style={{ display: "block", transform: "rotate(-90deg)" }}
        >
          <circle
            cx={cx}
            cy={cy}
            r={r}
            fill="none"
            stroke="var(--track)"
            strokeWidth={strokeWidth}
          />
          <circle
            cx={cx}
            cy={cy}
            r={r}
            fill="none"
            stroke={stroke}
            strokeWidth={strokeWidth}
            strokeLinecap="round"
            strokeDasharray={circumference}
            strokeDashoffset={dashOffset}
            style={{ transition: "stroke-dashoffset 280ms var(--ease-out)" }}
          />
        </svg>
        <div
          className="ag-ring-label tnum"
          style={{ fontSize: Math.max(11, Math.round(size * 0.25)) }}
        >
          {centerLabel !== undefined ? centerLabel : Math.round(pct * 100)}
        </div>
      </div>
      {sublabel ? (
        <span className="text-muted tnum" style={{ fontSize: 11, textAlign: "center" }}>
          {sublabel}
        </span>
      ) : null}
    </div>
  );
};

export interface DualRingGaugeProps {
  outerPct: number;
  innerPct: number;
  size?: number;
  strokeWidth?: number;
  outerTone?: AgentlyTone;
  innerTone?: AgentlyTone;
  centerTop?: React.ReactNode;
  centerBottom?: React.ReactNode;
  title?: React.ReactNode;
  outerLabel?: React.ReactNode;
  innerLabel?: React.ReactNode;
  className?: string;
}

/**
 * Agently "Your own plans" concentric dual-ring SVG gauge with smooth stroke-dashoffset
 * transitions and tabular center stack.
 */
export const DualRingGauge: React.FC<DualRingGaugeProps> = ({
  outerPct,
  innerPct,
  size = 86,
  strokeWidth = 5.5,
  outerTone = "ink",
  innerTone = "ok",
  centerTop,
  centerBottom,
  title,
  outerLabel,
  innerLabel,
  className = "",
}) => {
  const normOuter = Math.max(0, Math.min(1, (Number.isFinite(outerPct) ? outerPct : 0) / 100));
  const normInner = Math.max(0, Math.min(1, (Number.isFinite(innerPct) ? innerPct : 0) / 100));
  const cx = size / 2;
  const cy = size / 2;
  const rOuter = Math.max(14, size / 2 - strokeWidth);
  const rInner = Math.max(8, rOuter - strokeWidth - 4.5);
  const cOuter = 2 * Math.PI * rOuter;
  const cInner = 2 * Math.PI * rInner;
  const offOuter = cOuter * (1 - normOuter);
  const offInner = cInner * (1 - normInner);

  return (
    <div className={`ag-dual-ring-card ${className}`.trim()}>
      {title ? <div className="kpi-label">{title}</div> : null}
      <div className="ag-dual-ring-body">
        <div className="ag-dual-ring-svg-wrap" style={{ width: size, height: size }}>
          <svg
            width={size}
            height={size}
            viewBox={`0 0 ${size} ${size}`}
            role="img"
            aria-label={`Dual ring gauge outer ${Math.round(normOuter * 100)}% inner ${Math.round(normInner * 100)}%`}
            style={{ display: "block", transform: "rotate(-90deg)" }}
          >
            <circle
              cx={cx}
              cy={cy}
              r={rOuter}
              fill="none"
              stroke="var(--track)"
              strokeWidth={strokeWidth}
            />
            <circle
              cx={cx}
              cy={cy}
              r={rOuter}
              fill="none"
              stroke={toneColorVar(outerTone)}
              strokeWidth={strokeWidth}
              strokeLinecap="round"
              strokeDasharray={cOuter}
              strokeDashoffset={offOuter}
              style={{ transition: "stroke-dashoffset 300ms var(--ease-out)" }}
            />
            <circle
              cx={cx}
              cy={cy}
              r={rInner}
              fill="none"
              stroke="var(--track)"
              strokeWidth={strokeWidth}
            />
            <circle
              cx={cx}
              cy={cy}
              r={rInner}
              fill="none"
              stroke={toneColorVar(innerTone)}
              strokeWidth={strokeWidth}
              strokeLinecap="round"
              strokeDasharray={cInner}
              strokeDashoffset={offInner}
              style={{ transition: "stroke-dashoffset 300ms var(--ease-out)" }}
            />
          </svg>
          <div className="ag-dual-ring-center tnum">
            <span className="ag-dual-ring-top">
              {centerTop !== undefined ? centerTop : `${Math.round(normOuter * 100)}%`}
            </span>
            {centerBottom !== undefined ? (
              <span className="ag-dual-ring-sub">{centerBottom}</span>
            ) : null}
          </div>
        </div>
        {(outerLabel || innerLabel) && (
          <div className="ag-check-list">
            {outerLabel ? (
              <div className="ag-check-item tnum">
                <span className={`ag-dot ${outerTone === "ink" ? "" : outerTone}`.trim()} />
                <span>{outerLabel}</span>
              </div>
            ) : null}
            {innerLabel ? (
              <div className="ag-check-item tnum">
                <span className={`ag-dot ${innerTone === "ink" ? "" : innerTone}`.trim()} />
                <span>{innerLabel}</span>
              </div>
            ) : null}
          </div>
        )}
      </div>
    </div>
  );
};

export interface MicroBarMeterProps {
  label: React.ReactNode;
  sublabel?: React.ReactNode;
  value: number;
  max?: number;
  rightLabel?: React.ReactNode;
  tone?: AgentlyTone;
  className?: string;
}

/**
 * Agently horizontal list row with dot status indicator, title/subtitle, and micro progress meter.
 */
export const MicroBarMeter: React.FC<MicroBarMeterProps> = ({
  label,
  sublabel,
  value,
  max = 100,
  rightLabel,
  tone = "ink",
  className = "",
}) => {
  const safeMax = Number.isFinite(max) && max > 0 ? max : 100;
  const safeVal = Number.isFinite(value) ? value : 0;
  const pct = Math.max(0, Math.min(100, (safeVal / safeMax) * 100));
  const toneCls = tone === "ink" ? "" : tone;

  return (
    <div className={`ag-list-row ${className}`.trim()}>
      <div className="ag-list-main">
        <span className={`ag-dot ${toneCls}`.trim()} />
        <div style={{ minWidth: 0 }}>
          <div className="ag-list-title">{label}</div>
          {sublabel ? <div className="ag-list-sub">{sublabel}</div> : null}
        </div>
      </div>
      <div className="row" style={{ gap: 10, flexWrap: "nowrap", flexShrink: 0 }}>
        <div className="ag-bar-track" aria-hidden="true">
          <div className={`ag-bar-fill ${toneCls}`.trim()} style={{ width: `${pct.toFixed(1)}%` }} />
        </div>
        {rightLabel !== undefined ? (
          <span
            className="mono tnum"
            style={{ fontSize: 11.5, minWidth: 44, textAlign: "right", color: "var(--ink-secondary)" }}
          >
            {rightLabel}
          </span>
        ) : null}
      </div>
    </div>
  );
};

export interface DivergingBarProps {
  value: number;
  maxAbs?: number;
  label: React.ReactNode;
  sublabel?: React.ReactNode;
  rightLabel?: React.ReactNode;
  className?: string;
}

/**
 * Zero-centered left (coral) / right (sage) horizontal diverging bar for IS/OOS abnormal returns,
 * feature ablations, and scenario stress deltas.
 */
export const DivergingBar: React.FC<DivergingBarProps> = ({
  value,
  maxAbs = 1,
  label,
  sublabel,
  rightLabel,
  className = "",
}) => {
  const safeVal = Number.isFinite(value) ? value : 0;
  const denom = Math.max(1e-6, Number.isFinite(maxAbs) && maxAbs > 0 ? maxAbs : Math.abs(safeVal) || 1);
  const halfSpanPct = Math.min(50, (Math.abs(safeVal) / denom) * 50);
  const isPos = safeVal >= 0;

  return (
    <div className={`ag-diverging-row ${className}`.trim()}>
      <div style={{ minWidth: 0, flex: "1 1 130px" }}>
        <div className="ag-list-title">{label}</div>
        {sublabel ? <div className="ag-list-sub">{sublabel}</div> : null}
      </div>
      <div className="ag-diverging-track" aria-hidden="true">
        <div className="ag-diverging-zero" />
        <div
          className={`ag-diverging-fill ${isPos ? "pos" : "neg"}`}
          style={
            isPos
              ? { left: "50%", width: `${halfSpanPct.toFixed(2)}%` }
              : { left: `${(50 - halfSpanPct).toFixed(2)}%`, width: `${halfSpanPct.toFixed(2)}%` }
          }
        />
      </div>
      <div
        className={`mono tnum ${safeVal > 0 ? "text-pos" : safeVal < 0 ? "text-neg" : "text-muted"}`}
        style={{ fontSize: 11.5, minWidth: 58, textAlign: "right", flexShrink: 0 }}
      >
        {rightLabel !== undefined
          ? rightLabel
          : `${safeVal > 0 ? "+" : ""}${safeVal.toFixed(2)}`}
      </div>
    </div>
  );
};

export interface SparklineSvgProps {
  values: ReadonlyArray<number>;
  referenceValue?: number;
  width?: number;
  height?: number;
  tone?: AgentlyTone;
  className?: string;
}

/**
 * Crisp inline SVG sparkline with subtle gradient area fill and optional dashed reference threshold.
 */
export const SparklineSvg: React.FC<SparklineSvgProps> = ({
  values,
  referenceValue,
  width = 120,
  height = 32,
  tone = "ink",
  className = "",
}) => {
  const gradId = useId();
  const clean = values.filter((v) => Number.isFinite(v));
  const stroke = toneColorVar(tone);
  const pad = 2.5;
  const plotW = Math.max(12, width - pad * 2);
  const plotH = Math.max(8, height - pad * 2);

  if (clean.length === 0) {
    return (
      <svg
        width={width}
        height={height}
        viewBox={`0 0 ${width} ${height}`}
        className={className}
        aria-hidden="true"
      >
        <line
          x1={pad}
          y1={height / 2}
          x2={width - pad}
          y2={height / 2}
          stroke="var(--border)"
          strokeDasharray="2 2"
        />
      </svg>
    );
  }

  let minV = Math.min(...clean);
  let maxV = Math.max(...clean);
  if (referenceValue !== undefined && Number.isFinite(referenceValue)) {
    minV = Math.min(minV, referenceValue);
    maxV = Math.max(maxV, referenceValue);
  }
  const span = Math.max(1e-6, maxV - minV);
  const yFor = (v: number) => pad + (1 - (v - minV) / span) * plotH;
  const xFor = (i: number) =>
    clean.length === 1 ? pad + plotW / 2 : pad + (i / (clean.length - 1)) * plotW;

  const pts = clean.map((v, i) => `${xFor(i).toFixed(2)},${yFor(v).toFixed(2)}`).join(" ");
  const firstX = clean.length === 1 ? pad : xFor(0);
  const lastX = clean.length === 1 ? pad + plotW : xFor(clean.length - 1);
  const singleY = yFor(clean[0]!);
  const areaPoints =
    clean.length === 1
      ? `${pad},${singleY.toFixed(2)} ${pad + plotW},${singleY.toFixed(2)} ${pad + plotW},${(pad + plotH).toFixed(2)} ${pad},${(pad + plotH).toFixed(2)}`
      : `${pts} ${lastX.toFixed(2)},${(pad + plotH).toFixed(2)} ${firstX.toFixed(2)},${(pad + plotH).toFixed(2)}`;

  const refY =
    referenceValue !== undefined && Number.isFinite(referenceValue) ? yFor(referenceValue) : null;

  return (
    <svg
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      className={className}
      role="img"
      aria-label="Metric sparkline"
      style={{ display: "inline-block", verticalAlign: "middle", overflow: "visible" }}
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={stroke} stopOpacity="0.2" />
          <stop offset="100%" stopColor={stroke} stopOpacity="0" />
        </linearGradient>
      </defs>
      <polygon points={areaPoints} fill={`url(#${gradId})`} />
      {refY !== null ? (
        <line
          x1={pad}
          y1={refY}
          x2={width - pad}
          y2={refY}
          stroke="var(--muted-dim)"
          strokeWidth="1"
          strokeDasharray="2.5 2.5"
        />
      ) : null}
      {clean.length === 1 ? (
        <line
          x1={pad}
          y1={singleY}
          x2={pad + plotW}
          y2={singleY}
          stroke={stroke}
          strokeWidth="1.5"
          strokeLinecap="round"
        />
      ) : (
        <polyline
          points={pts}
          fill="none"
          stroke={stroke}
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      )}
    </svg>
  );
};

export interface SegmentedOption<T extends string = string> {
  value: T;
  label: React.ReactNode;
  badge?: React.ReactNode;
  disabled?: boolean;
  title?: string;
}

export interface SegmentedControlProps<T extends string = string> {
  options: ReadonlyArray<SegmentedOption<T>>;
  value: T;
  onChange: (next: T) => void;
  size?: "sm" | "md";
  ariaLabel?: string;
  className?: string;
}

/**
 * Tactile recessed pill-track segmented switcher with elevated active bevel pill.
 */
export function SegmentedControl<T extends string = string>({
  options,
  value,
  onChange,
  size = "md",
  ariaLabel,
  className = "",
}: SegmentedControlProps<T>): React.ReactElement {
  return (
    <div
      className={`ag-segmented ${size === "sm" ? "sm" : ""} ${className}`.trim()}
      role="group"
      aria-label={ariaLabel}
    >
      {options.map((opt) => {
        const active = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            className={`ag-segmented-btn ${active ? "active" : ""}`.trim()}
            aria-pressed={active}
            disabled={opt.disabled}
            title={opt.title}
            onClick={() => {
              if (!opt.disabled && opt.value !== value) {
                onChange(opt.value);
              }
            }}
          >
            <span>{opt.label}</span>
            {opt.badge !== undefined && opt.badge !== null ? (
              <span className="ag-segmented-badge tnum">{opt.badge}</span>
            ) : null}
          </button>
        );
      })}
    </div>
  );
}

export interface ToggleSwitchProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  label?: React.ReactNode;
  disabled?: boolean;
  title?: string;
  className?: string;
}

/**
 * Tactile macOS / Agently pill switch with role="switch" and aria-checked accessibility.
 */
export const ToggleSwitch: React.FC<ToggleSwitchProps> = ({
  checked,
  onChange,
  label,
  disabled = false,
  title,
  className = "",
}) => {
  return (
    <label
      className={`ag-switch-wrap ${disabled ? "disabled" : ""} ${className}`.trim()}
      title={title}
    >
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={typeof label === "string" ? label : title}
        disabled={disabled}
        className={`ag-switch ${checked ? "checked" : ""}`.trim()}
        onClick={() => {
          if (!disabled) onChange(!checked);
        }}
      >
        <span className="ag-switch-thumb" />
      </button>
      {label ? <span className="ag-switch-label">{label}</span> : null}
    </label>
  );
};
