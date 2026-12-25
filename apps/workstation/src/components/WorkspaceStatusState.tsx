import React from "react";

export type WorkspaceStatusKind = "loading" | "empty" | "error" | "stale";

export interface WorkspaceStatusStateProps {
  kind: WorkspaceStatusKind;
  title?: string;
  message?: string;
  detail?: string;
  onRetry?: () => void;
  retryLabel?: string;
}

const DEFAULT_TITLES: Record<WorkspaceStatusKind, string> = {
  loading: "LOADING TELEMETRY",
  empty: "NO RECORDS MATCHING FILTER",
  error: "ACTION FAILED — FAIL-CLOSED",
  stale: "STALE FEED / DATA WARNING",
};

export const WorkspaceStatusState: React.FC<WorkspaceStatusStateProps> = ({
  kind,
  title,
  message,
  detail,
  onRetry,
  retryLabel = "Retry",
}) => {
  const borderColor =
    kind === "error"
      ? "var(--negative)"
      : kind === "stale"
        ? "var(--warning)"
        : "var(--border-strong)";

  return (
    <div
      role={kind === "error" ? "alert" : "status"}
      data-status-kind={kind}
      style={{
        border: `1px solid ${borderColor}`,
        background: "var(--surface-subtle)",
        padding: "14px 16px",
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 12,
        flexWrap: "wrap",
      }}
    >
      <div style={{ minWidth: 0 }}>
        <div
          className="mono"
          style={{
            fontSize: 10,
            letterSpacing: "0.08em",
            textTransform: "uppercase",
            color: kind === "error" ? "var(--negative)" : kind === "stale" ? "var(--warning)" : "var(--muted)",
            marginBottom: 4,
          }}
        >
          {title || DEFAULT_TITLES[kind]}
        </div>
        <div style={{ fontSize: 12, color: "var(--ink)" }}>{detail ?? message ?? ""}</div>
      </div>
      {onRetry && (
        <button type="button" className="btn small" onClick={onRetry}>
          {retryLabel}
        </button>
      )}
    </div>
  );
};
