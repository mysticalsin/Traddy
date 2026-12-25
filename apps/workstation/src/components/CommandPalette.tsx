import React, { useEffect, useState } from "react";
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
        <input
          autoFocus
          className="palette-input"
          placeholder="Jump to workspace, switch symbol, toggle theme, open settings..."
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
              <span>
                <span
                  className="mono"
                  style={{
                    marginRight: 8,
                    fontSize: 10,
                    opacity: idx === clampedIdx ? 0.85 : 0.6,
                  }}
                >
                  {cmd.group}
                </span>
                {cmd.label}
              </span>
              {cmd.shortcut && <span className="nav-shortcut mono">{cmd.shortcut}</span>}
            </button>
          ))}
          {filtered.length === 0 && (
            <div style={{ padding: 14 }} className="text-muted">
              No matching commands
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

export type NavItemDef = { id: WorkspaceId; label: string; group: string; keyHint: string };
