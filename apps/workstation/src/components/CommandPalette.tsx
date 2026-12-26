import React, { useEffect, useState } from "react";
import { Search } from "lucide-react";
import type { WorkspaceId } from "../types";

export interface PaletteCommand {
  id: string;
  label: string;
  group: string;
  shortcut?: string;
  action: () => void;
}

export const CommandPalette: React.FC<{
  open: boolean;
  onClose: () => void;
  commands: PaletteCommand[];
}> = ({ open, onClose, commands }) => {
  const [query, setQuery] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setSelectedIdx(0);
    }
  }, [open]);

  if (!open) return null;

  const filtered = commands.filter(
    (c) =>
      c.label.toLowerCase().includes(query.toLowerCase()) ||
      c.group.toLowerCase().includes(query.toLowerCase()),
  );
  const clampedIdx = Math.min(selectedIdx, Math.max(0, filtered.length - 1));

  return (
    <div
      className="modal-backdrop"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="Command Palette"
    >
      <div className="modal-panel" onClick={(e) => e.stopPropagation()}>
        <div className="palette-header">
          <Search size={15} style={{ color: "var(--muted)", flexShrink: 0 }} />
          <input
            autoFocus
            className="palette-input"
            placeholder="Search workspaces, symbols, settings, or actions..."
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setSelectedIdx((i) => (filtered.length ? (i + 1) % filtered.length : 0));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setSelectedIdx((i) =>
                  filtered.length ? (i - 1 + filtered.length) % filtered.length : 0,
                );
              } else if (e.key === "Enter" && filtered[clampedIdx]) {
                e.preventDefault();
                filtered[clampedIdx]!.action();
                onClose();
              }
            }}
          />
          <span className="kbd mono">ESC</span>
        </div>
        <div className="palette-list">
          {filtered.map((cmd, idx) => (
            <button
              key={cmd.id}
              className={`nav-item ${idx === clampedIdx ? "active" : ""}`}
              onMouseEnter={() => setSelectedIdx(idx)}
              onClick={() => {
                cmd.action();
                onClose();
              }}
            >
              <span style={{ display: "inline-flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                <span
                  className="tag"
                  style={{
                    fontSize: 10,
                    padding: "1px 7px",
                    opacity: idx === clampedIdx ? 0.95 : 0.72,
                  }}
                >
                  {cmd.group}
                </span>
                <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {cmd.label}
                </span>
              </span>
              {cmd.shortcut && <span className="kbd mono">{cmd.shortcut}</span>}
            </button>
          ))}
          {filtered.length === 0 && (
            <div style={{ padding: 16, textAlign: "center" }} className="text-muted">
              No matching commands
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

export type NavItemDef = { id: WorkspaceId; label: string; group: string; keyHint: string };
