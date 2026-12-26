import { extent, linear, linePath, pad } from "./math.ts";

export interface SparklineProps {
  values: (number | null)[];
  /** Says what it shows, with the figures, such as "Equity over 30 days, up 4.2%". */
  label: string;
  width?: number;
  height?: number;
  /** Draw a hairline at this value, such as 0. */
  baseline?: number;
}

/** A word-sized line. It has no hover or table: put the number beside it. */
export function Sparkline({ values, label, width = 96, height = 24, baseline }: SparklineProps) {
  const [lo, hi] = pad(extent([...values, baseline]), 0.05);
  const X = linear(0, Math.max(1, values.length - 1), 2, width - 5);
  const Y = linear(lo, hi, height - 4, 4);
  const xs = values.map((_, i) => X(i));
  const last = values.length - 1;
  return (
    <svg width={width} height={height} role="img" aria-label={label} style={{ display: "inline-block", verticalAlign: "middle" }}>
      {baseline != null && <line x1="0" x2={width} y1={Y(baseline)} y2={Y(baseline)} stroke="var(--line-strong)" />}
      <path d={linePath(xs, values.map((v) => (v == null ? null : Y(v))))} fill="none" stroke="var(--ink-2)" strokeWidth="1.5" strokeLinejoin="round" strokeLinecap="round" />
      {values[last] != null && <circle cx={xs[last]} cy={Y(values[last]!)} r="2.5" fill="var(--ink)" />}
    </svg>
  );
}
