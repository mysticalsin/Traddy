import React from "react";

export interface VesperLogoProps {
  size?: number;
  className?: string;
}

/**
 * Razor-sharp monochrome vector emblem for Vesper: split architectural V-prism
 * with a four-point evening-star gleam nestled above the inner vertex.
 */
export const VesperLogo: React.FC<VesperLogoProps> = ({ size = 22, className }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 64 64"
    fill="none"
    aria-hidden="true"
    className={className}
    style={{ flexShrink: 0, display: "block" }}
  >
    <rect
      x="2"
      y="2"
      width="60"
      height="60"
      rx="14"
      fill="var(--invert-bg)"
      stroke="var(--border-strong)"
      strokeWidth="1.4"
    />
    <polygon points="13,15 23.5,20.5 35.5,45.5 32,53.5 13,15" fill="var(--invert-ink)" />
    <polygon
      points="51,15 40.5,20.5 33,36.5 36.8,43.5 51,15"
      fill="var(--invert-ink)"
      fillOpacity="0.82"
    />
    <path
      d="M32 13.5 L33.7 19.3 L39.5 21 L33.7 22.7 L32 28.5 L30.3 22.7 L24.5 21 L30.3 19.3 Z"
      fill="var(--invert-ink)"
    />
  </svg>
);
