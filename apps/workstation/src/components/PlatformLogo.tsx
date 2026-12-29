import React from "react";
import type { NewsPlatformBrand } from "../types";

export const ALL_NEWS_PLATFORMS: readonly NewsPlatformBrand[] = [
  "FOREXFACTORY",
  "MYFXBOOK",
  "FOREXLIVE",
  "WHITE_HOUSE",
  "FEDERAL_REGISTER",
  "X_OFFICIAL",
  "FED",
  "ECB",
  "BOE",
  "BOJ",
  "CNBC",
] as const;

interface PlatformMeta {
  label: string;
  shortLabel: string;
  accent: string;
  bg: string;
}

const PLATFORM_META: Record<NewsPlatformBrand, PlatformMeta> = {
  FOREXFACTORY: {
    label: "Forex Factory",
    shortLabel: "FF",
    accent: "#E85D2A",
    bg: "rgba(232, 93, 42, 0.14)",
  },
  MYFXBOOK: {
    label: "Myfxbook",
    shortLabel: "MFX",
    accent: "#16A34A",
    bg: "rgba(22, 163, 74, 0.14)",
  },
  FOREXLIVE: {
    label: "InvestingLive · ForexLive",
    shortLabel: "FXL",
    accent: "#0EA5E9",
    bg: "rgba(14, 165, 233, 0.14)",
  },
  WHITE_HOUSE: {
    label: "The White House",
    shortLabel: "POTUS",
    accent: "#D97706",
    bg: "rgba(217, 119, 6, 0.15)",
  },
  FEDERAL_REGISTER: {
    label: "US Federal Register",
    shortLabel: "FED-REG",
    accent: "#B45309",
    bg: "rgba(180, 83, 9, 0.15)",
  },
  X_OFFICIAL: {
    label: "X Official API (@POTUS / @WhiteHouse)",
    shortLabel: "X API",
    accent: "#E5E7EB",
    bg: "rgba(229, 231, 235, 0.12)",
  },
  FED: {
    label: "Federal Reserve Board",
    shortLabel: "FED",
    accent: "#10B981",
    bg: "rgba(16, 185, 129, 0.14)",
  },
  ECB: {
    label: "European Central Bank",
    shortLabel: "ECB",
    accent: "#3B82F6",
    bg: "rgba(59, 130, 246, 0.15)",
  },
  BOE: {
    label: "Bank of England",
    shortLabel: "BOE",
    accent: "#EC4899",
    bg: "rgba(236, 72, 153, 0.14)",
  },
  BOJ: {
    label: "Bank of Japan",
    shortLabel: "BOJ",
    accent: "#EF4444",
    bg: "rgba(239, 68, 68, 0.14)",
  },
  CNBC: {
    label: "CNBC Markets",
    shortLabel: "CNBC",
    accent: "#8B5CF6",
    bg: "rgba(139, 92, 246, 0.14)",
  },
  WIRE: {
    label: "Market Wire",
    shortLabel: "WIRE",
    accent: "#9CA3AF",
    bg: "rgba(156, 163, 175, 0.12)",
  },
};

export function normalizePlatformBrand(raw?: string | null): NewsPlatformBrand {
  const up = (raw || "").trim().toUpperCase();
  if (up in PLATFORM_META) return up as NewsPlatformBrand;
  if (up.includes("FOREXFACTORY") || up.startsWith("FF")) return "FOREXFACTORY";
  if (up.includes("MYFXBOOK")) return "MYFXBOOK";
  if (up.includes("FOREXLIVE") || up.includes("INVESTINGLIVE")) return "FOREXLIVE";
  if (up.includes("WHITE_HOUSE") || up.includes("WHITEHOUSE")) return "WHITE_HOUSE";
  if (up.includes("FEDERAL_REGISTER")) return "FEDERAL_REGISTER";
  if (up.startsWith("X_") || up === "X" || up.includes("TWITTER")) return "X_OFFICIAL";
  if (up.startsWith("FED")) return "FED";
  if (up.startsWith("ECB")) return "ECB";
  if (up.startsWith("BOE")) return "BOE";
  if (up.startsWith("BOJ")) return "BOJ";
  if (up.includes("CNBC")) return "CNBC";
  return "WIRE";
}

function renderBrandMark(brand: NewsPlatformBrand, color: string): React.ReactNode {
  switch (brand) {
    case "FOREXFACTORY":
      return (
        <>
          <rect x="2" y="13" width="20" height="8" rx="1.5" fill={color} fillOpacity="0.22" stroke={color} strokeWidth="1.6" />
          <path d="M4 13V8.5L9.5 12V8.5L15 12V6L20 9.5V13" stroke={color} strokeWidth="1.7" strokeLinejoin="round" />
          <circle cx="7" cy="17" r="1.4" fill={color} />
          <circle cx="12" cy="17" r="1.4" fill={color} />
          <circle cx="17" cy="17" r="1.4" fill={color} />
        </>
      );
    case "MYFXBOOK":
      return (
        <>
          <path d="M3.5 5.5C3.5 4.4 4.4 3.5 5.5 3.5H11.5V20.5H5.5C4.4 20.5 3.5 19.6 3.5 18.5V5.5Z" fill={color} fillOpacity="0.18" stroke={color} strokeWidth="1.6" />
          <path d="M20.5 5.5C20.5 4.4 19.6 3.5 18.5 3.5H12.5V20.5H18.5C19.6 20.5 20.5 19.6 20.5 18.5V5.5Z" stroke={color} strokeWidth="1.6" />
          <path d="M6.5 14L9 10L10.5 12.5M14.5 14.5L18 9.5M14.5 9.5L18 14.5" stroke={color} strokeWidth="1.6" strokeLinecap="round" />
        </>
      );
    case "FOREXLIVE":
      return (
        <>
          <circle cx="12" cy="12" r="9" fill={color} fillOpacity="0.16" stroke={color} strokeWidth="1.6" />
          <path d="M4.5 12.5H8L10.2 7.5L13.5 16.5L15.8 11.5H19.5" stroke={color} strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        </>
      );
    case "WHITE_HOUSE":
      return (
        <>
          <path d="M3 10L12 4L21 10H3Z" fill={color} fillOpacity="0.24" stroke={color} strokeWidth="1.6" strokeLinejoin="round" />
          <path d="M5.5 10V18.5M9.8 10V18.5M14.2 10V18.5M18.5 10V18.5" stroke={color} strokeWidth="1.7" strokeLinecap="round" />
          <path d="M3 19H21" stroke={color} strokeWidth="1.8" strokeLinecap="round" />
        </>
      );
    case "FEDERAL_REGISTER":
      return (
        <>
          <rect x="4" y="3" width="16" height="18" rx="2" fill={color} fillOpacity="0.18" stroke={color} strokeWidth="1.6" />
          <path d="M8 8H16M8 12H16M8 16H13" stroke={color} strokeWidth="1.6" strokeLinecap="round" />
          <circle cx="16.5" cy="16.5" r="2.2" fill={color} />
        </>
      );
    case "X_OFFICIAL":
      return (
        <>
          <rect x="2.5" y="2.5" width="19" height="19" rx="4.5" fill={color} fillOpacity="0.14" stroke={color} strokeWidth="1.5" />
          <path d="M6.8 6.5H10.1L13.1 10.7L16.7 6.5H18.4L13.9 11.8L18.7 18.5H15.4L12.1 13.9L8.2 18.5H6.5L11.3 12.9L6.8 6.5Z" fill={color} />
        </>
      );
    case "FED":
      return (
        <>
          <circle cx="12" cy="12" r="9.2" fill={color} fillOpacity="0.15" stroke={color} strokeWidth="1.6" />
          <path d="M7 9.5L12 6.5L17 9.5H7Z" stroke={color} strokeWidth="1.4" strokeLinejoin="round" />
          <path d="M8.2 10V15.5M10.7 10V15.5M13.3 10V15.5M15.8 10V15.5M7 16.2H17" stroke={color} strokeWidth="1.5" strokeLinecap="round" />
        </>
      );
    case "ECB":
      return (
        <>
          <circle cx="12" cy="12" r="9.2" fill={color} fillOpacity="0.18" stroke={color} strokeWidth="1.6" strokeDasharray="2.4 1.8" />
          <path d="M15.5 8.5C14.5 7.6 13.2 7.2 11.9 7.2C9.3 7.2 7.4 9.2 7.4 12C7.4 14.8 9.3 16.8 11.9 16.8C13.2 16.8 14.5 16.4 15.5 15.5" stroke={color} strokeWidth="1.8" strokeLinecap="round" />
          <path d="M6 10.7H13.5M6 13.3H13.5" stroke={color} strokeWidth="1.6" strokeLinecap="round" />
        </>
      );
    case "BOE":
      return (
        <>
          <path d="M12 3.5L19 6.5V12.2C19 16.4 16 19.5 12 20.8C8 19.5 5 16.4 5 12.2V6.5L12 3.5Z" fill={color} fillOpacity="0.17" stroke={color} strokeWidth="1.6" />
          <path d="M8.5 10.5L10.2 8.2L12 10.2L13.8 8.2L15.5 10.5V13.8H8.5V10.5Z" stroke={color} strokeWidth="1.5" strokeLinejoin="round" />
        </>
      );
    case "BOJ":
      return (
        <>
          <circle cx="12" cy="12" r="9" fill={color} fillOpacity="0.16" stroke={color} strokeWidth="1.6" />
          <circle cx="12" cy="12" r="4.2" fill={color} />
        </>
      );
    case "CNBC":
      return (
        <>
          <ellipse cx="8.2" cy="13.2" rx="1.7" ry="4.2" transform="rotate(-48 8.2 13.2)" fill={color} fillOpacity="0.85" />
          <ellipse cx="9.8" cy="10.4" rx="1.7" ry="4.4" transform="rotate(-24 9.8 10.4)" fill={color} />
          <ellipse cx="12" cy="9.4" rx="1.6" ry="4.4" fill={color} fillOpacity="0.9" />
          <ellipse cx="14.2" cy="10.4" rx="1.7" ry="4.4" transform="rotate(24 14.2 10.4)" fill={color} />
          <ellipse cx="15.8" cy="13.2" rx="1.7" ry="4.2" transform="rotate(48 15.8 13.2)" fill={color} fillOpacity="0.85" />
          <path d="M7 18.2H17" stroke={color} strokeWidth="1.8" strokeLinecap="round" />
        </>
      );
    default:
      return (
        <>
          <circle cx="12" cy="12" r="8.5" stroke={color} strokeWidth="1.6" />
          <path d="M3.8 12H20.2M12 3.8C14.5 6.3 14.5 17.7 12 20.2C9.5 17.7 9.5 6.3 12 3.8Z" stroke={color} strokeWidth="1.4" />
        </>
      );
  }
}

export const PlatformLogo: React.FC<{
  brand: string;
  size?: number;
  showLabel?: boolean;
  compactLabel?: boolean;
}> = ({ brand, size = 16, showLabel = false, compactLabel = false }) => {
  const normalized = normalizePlatformBrand(brand);
  const meta = PLATFORM_META[normalized];

  return (
    <span
      className="platform-logo-badge mono"
      data-platform={normalized}
      title={meta.label}
      style={{
        display: "inline-flex",
        alignItems: "center",
        gap: 5,
        padding: showLabel ? "2px 7px 2px 4px" : 2,
        borderRadius: 6,
        background: meta.bg,
        border: `1px solid ${meta.accent}44`,
        color: "var(--ink, #f5f5f5)",
        fontSize: 10.5,
        fontWeight: 600,
        lineHeight: 1.2,
        verticalAlign: "middle",
        flexShrink: 0,
      }}
    >
      <svg
        width={size}
        height={size}
        viewBox="0 0 24 24"
        fill="none"
        role="img"
        aria-label={`${meta.label} logo`}
        style={{ display: "block", flexShrink: 0 }}
      >
        {renderBrandMark(normalized, meta.accent)}
      </svg>
      {showLabel && <span>{compactLabel ? meta.shortLabel : meta.label}</span>}
    </span>
  );
};
