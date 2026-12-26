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
  loading: "Loading telemetry",
  empty: "No matching records",
  error: "Action failed — fail-closed",
  stale: "Stale feed warning",
};

export const WorkspaceStatusState: React.FC<WorkspaceStatusStateProps> = ({
  kind,
  title,
  message,
  detail,
  onRetry,
  retryLabel = "Retry",
}) => {
  const dotClass =
    kind === "error"
      ? "danger"
      : kind === "stale"
        ? "warn"
        : kind === "loading"
          ? "ok"
          : "";

  const borderColor =
    kind === "error"
      ? "rgba(238, 120, 103, 0.34)"
      : kind === "stale"
        ? "rgba(232, 186, 138, 0.34)"
        : "var(--border)";

  return (
    <div
      role={kind === "error" ? "alert" : "status"}
      data-status-kind={kind}
      style={{
        border: `1px solid ${borderColor}`,
        background: "var(--surface)",
        borderRadius: "var(--radius-outer)",
        boxShadow: "var(--card-shadow)",
        padding: "14px 18px",
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 12,
        flexWrap: "wrap",
      }}
    >
      <div style={{ minWidth: 0 }}>
        <div
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: 7,
            fontSize: 12,
            fontWeight: 560,
            color:
              kind === "error"
                ? "var(--negative)"
                : kind === "stale"
                  ? "var(--warning)"
                  : "var(--ink)",
            marginBottom: 3,
          }}
        >
          <span className={`ag-dot ${dotClass}`} />
          <span>{title || DEFAULT_TITLES[kind]}</span>
        </div>
        <div style={{ fontSize: 12.5, color: "var(--muted)" }}>{detail ?? message ?? ""}</div>
      </div>
      {onRetry && (
        <button type="button" className="btn small" onClick={onRetry}>
          {retryLabel}
        </button>
      )}
    </div>
  );
};
