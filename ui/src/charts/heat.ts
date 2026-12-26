import type { CSSProperties } from "react";

// The step from 0.34 to 0.62 is deliberate: between them neither text ink reaches 4.5:1 in both themes.
const GAIN = [0.07, 0.15, 0.24, 0.34, 0.62, 0.78, 0.92];
const LOSS = [0.1, 0.2, 0.3, 0.4];

/** Cell colours: gains by ink intensity, losses by a danger tint. Always print the signed value too. */
export function heatStyle(value: number, maxGain: number, maxLoss: number): CSSProperties {
  if (!value) return { background: "transparent", color: "var(--ink-2)" };
  const steps = value > 0 ? GAIN : LOSS;
  const share = Math.min(1, Math.abs(value) / ((value > 0 ? maxGain : maxLoss) || 1));
  const p = steps[Math.min(steps.length - 1, Math.floor(share * steps.length))]!;
  return {
    background: `color-mix(in srgb, var(${value > 0 ? "--ink" : "--danger"}) ${p * 100}%, var(--surface))`,
    color: value > 0 && p > 0.5 ? "var(--ink-inverse)" : "var(--ink)",
  };
}
