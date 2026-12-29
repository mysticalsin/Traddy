/**
 * Formula-injection-safe RFC-4180 CSV & JSON export utilities for Traddy Workstation.
 *
 * Security contract (OWASP CSV / Spreadsheet Injection):
 * - Finite JS `number` values serialize directly as numeric literals (zero NaN/Infinity).
 * - String values beginning with `=`, `+`, `-`, `@`, `\t`, or `\r` (after optional leading
 *   spaces) are prefixed with a leading single quote (`'`) so Excel / LibreOffice / Sheets
 *   never evaluate untrusted strings as active formulas.
 * - Cells containing `,`, `"`, `\n`, or `\r` are RFC-4180 double-quoted with `""` escaping.
 */

const FORMULA_PREFIX_RE = /^[\u0020]*[=+\-@\t\r]/;

export function sanitizeCsvCell(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "number") {
    if (!Number.isFinite(value)) return "";
    return Math.abs(value) < 1e-12 ? "0" : String(value);
  }
  if (typeof value === "boolean") {
    return value ? "true" : "false";
  }
  let text = String(value);
  if (FORMULA_PREFIX_RE.test(text)) {
    text = `'${text}`;
  }
  if (/[",\n\r]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function buildSafeCsv(headers: readonly string[], rows: readonly (readonly unknown[])[]): string {
  const lines: string[] = [headers.map((h) => sanitizeCsvCell(h)).join(",")];
  for (const row of rows) {
    lines.push(row.map((cell) => sanitizeCsvCell(cell)).join(","));
  }
  return `${lines.join("\n")}\n`;
}

export function buildSafeJson(payload: unknown): string {
  return `${JSON.stringify(
    payload,
    (_k, v) => (typeof v === "number" && !Number.isFinite(v) ? null : v),
    2,
  )}\n`;
}

export function triggerFileDownload(filename: string, content: string, mimeType: string): void {
  if (typeof window === "undefined" || typeof document === "undefined") return;
  const safeName = filename.replace(/[^a-zA-Z0-9._-]/g, "_");
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  try {
    const a = document.createElement("a");
    a.href = url;
    a.download = safeName;
    a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  } finally {
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
}

export function downloadSafeCsv(
  filename: string,
  headers: readonly string[],
  rows: readonly (readonly unknown[])[],
): string {
  const csv = buildSafeCsv(headers, rows);
  triggerFileDownload(filename, csv, "text/csv;charset=utf-8");
  return csv;
}

export function downloadSafeJson(filename: string, payload: unknown): string {
  const json = buildSafeJson(payload);
  triggerFileDownload(filename, json, "application/json;charset=utf-8");
  return json;
}
