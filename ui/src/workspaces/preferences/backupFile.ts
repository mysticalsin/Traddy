export interface BackupSummary {
  createdAt: number | null;
  /** The version of Traddy that made it. */
  version: string;
  markets: number;
  trades: number;
  audit: number;
  /** Bytes. */
  size: number;
}

const record = (v: unknown): Record<string, unknown> | null => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null);

/** Looks inside a backup file, to show what it holds. The engine checks its fingerprint when it restores. */
export function readBackup(text: string): { summary: BackupSummary } | { problem: string } {
  let json: unknown;
  try {
    json = JSON.parse(text);
  } catch {
    return { problem: "It is not complete JSON, so it is not a Traddy backup or it was cut short while copying." };
  }
  const top = record(json);
  const content = record(top?.content);
  if (top?.kind !== "traddy-backup" || !content) return { problem: "It is JSON, but not a backup made by Traddy." };
  const documents = record(content.documents) ?? {};
  const held = (name: string) => Object.keys(record(documents[name]) ?? {}).length;
  return {
    summary: {
      createdAt: typeof top.created_at === "number" ? top.created_at : null,
      version: typeof top.version === "string" ? top.version : "",
      markets: held("datasets"),
      trades: held("trades"),
      audit: Array.isArray(content.audit) ? content.audit.length : 0,
      size: new Blob([text]).size,
    },
  };
}
