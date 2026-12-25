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

  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);

  if (!open) return null;

  const filtered = commands.filter(
    (c) =>
      c.label.toLowerCase().includes(query.toLowerCase()) ||
      c.group.toLowerCase().includes(query.toLowerCase()),
  );

  return (
    <div className="modal-backdrop" onClick={onClose} role="dialog" aria-modal="true" aria-label="Command Palette">
      <div className="modal-panel" onClick={(e) => e.stopPropagation()}>
        <input
          autoFocus
          className="palette-input"
          placeholder="Jump to workspace, switch symbol, toggle theme, step replay..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") onClose();
            if (e.key === "Enter" && filtered[0]) {
              filtered[0].action();
              onClose();
            }
          }}
        />
        <div className="palette-list">
          {filtered.map((cmd) => (
            <button
              key={cmd.id}
              className="nav-item"
              onClick={() => {
                cmd.action();
                onClose();
              }}
            >
              <span>
                <span className="text-muted mono" style={{ marginRight: 8, fontSize: 10 }}>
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
