import React, { useEffect, useRef, useState } from "react";
import { Send, X } from "lucide-react";
import { api } from "../api";
import { VesperLogo } from "./VesperLogo";

/**
 * Traddy Copilot slide-over (⌘J / Ctrl+J).
 *
 * Talks to the deterministic, read-only `/api/v1/copilot/ask` endpoint: every answer is assembled
 * from live supervisor state with provenance. It never calls an LLM (\$0.00), never places orders,
 * and the server applies DLP redaction before anything is processed or audited.
 */

interface CopilotTurn {
  id: number;
  question: string;
  response?: any;
  error?: string;
}

interface TraddyCopilotDrawerProps {
  open: boolean;
  onClose: () => void;
  symbol: string;
}

const SUGGESTIONS = [
  "What is the market state and why are we waiting?",
  "What is my current risk and drawdown exposure?",
  "Any Four-Eyes approvals pending?",
  "Have we seen a similar setup before?",
];

/** Minimal, XSS-safe inline renderer for `**bold**` and `code` spans (no innerHTML). */
function renderInline(text: string): React.ReactNode[] {
  const out: React.ReactNode[] = [];
  const re = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let last = 0;
  let m: RegExpExecArray | null;
  let k = 0;
  while ((m = re.exec(text)) !== null) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const tok = m[0];
    if (tok.startsWith("**")) {
      out.push(<strong key={k++}>{tok.slice(2, -2)}</strong>);
    } else {
      out.push(
        <code key={k++} className="mono">
          {tok.slice(1, -1)}
        </code>,
      );
    }
    last = m.index + tok.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

function humanize(raw: unknown): string {
  return String(raw ?? "—")
    .toLowerCase()
    .split("_")
    .map((w) => (w ? w[0]!.toUpperCase() + w.slice(1) : ""))
    .join(" ");
}

const KV: React.FC<{ label: string; value: React.ReactNode; tone?: string }> = ({ label, value, tone }) => (
  <div className="row" style={{ justifyContent: "space-between", gap: 12, fontSize: 12 }}>
    <span className="text-muted">{label}</span>
    <span className={`tnum ${tone || ""}`.trim()} style={{ textAlign: "right" }}>
      {value}
    </span>
  </div>
);

const CopilotCard: React.FC<{ card: any }> = ({ card }) => {
  switch (card.kind) {
    case "market_state":
      return (
        <div className="ag-copilot-card">
          <span className="kpi-label">Market State · {card.symbol}</span>
          <KV label="Last price" value={String(card.last_price)} />
          <KV label="Posture" value={humanize(card.posture)} tone={card.posture === "PAPER_CANDIDATE" ? "text-pos" : "text-warn"} />
          <KV label="Diagnostic score (not a probability)" value={Number(card.diagnostic_score ?? 0).toFixed(2)} />
          <KV label="Wave state" value={humanize(card.wave_state)} />
          <KV label="Data" value={card.is_synthetic ? "Synthetic" : "Real OHLCV"} tone={card.data_quality_ok ? "" : "text-neg"} />
          {card.microstructure && (
            <KV
              label="CVD divergence (research hypothesis)"
              value={card.microstructure?.price_cvd_divergence ? humanize(card.microstructure.price_cvd_divergence) : "None"}
            />
          )}
        </div>
      );
    case "risk":
      return (
        <div className="ag-copilot-card">
          <span className="kpi-label">Risk · {card.account_id}</span>
          <KV label="Kill switch" value={card.kill_switch_engaged ? "Engaged" : "Off"} tone={card.kill_switch_engaged ? "text-neg" : "text-pos"} />
          <KV label="Paper cash" value={`${card.cash_usd} USD`} />
          <KV label="Realized P&L" value={`${card.realized_pnl_usd} USD`} />
          <KV label="Open positions" value={card.open_positions} />
          <KV label="Execution" value="Paper only" />
        </div>
      );
    case "governance":
      return (
        <div className="ag-copilot-card">
          <span className="kpi-label">Four-Eyes Governance</span>
          <KV label="Pending approvals" value={card.pending_four_eyes} tone={card.pending_four_eyes ? "text-warn" : "text-pos"} />
          {(card.pending || []).map((p: any) => (
            <div key={p.proposal_id} className="text-muted mono" style={{ fontSize: 11 }}>
              {humanize(p.action_kind)} · {p.target_resource} · maker {p.maker_sub}
            </div>
          ))}
        </div>
      );
    case "memory":
      return (
        <div className="ag-copilot-card">
          <span className="kpi-label">Hindsight Memory · strict as-of cutoff</span>
          {(card.hits || []).length === 0 && <span className="text-muted" style={{ fontSize: 12 }}>No comparable records yet.</span>}
          {(card.hits || []).map((h: any) => (
            <div key={h.id} style={{ fontSize: 12 }}>
              <span className="tag mono">{humanize(h.bank)}</span>{" "}
              <span className="text-muted tnum">score {Number(h.score).toFixed(2)}</span>
              <div style={{ marginTop: 4 }}>{h.excerpt}</div>
            </div>
          ))}
        </div>
      );
    case "research_validation":
      return (
        <div className="ag-copilot-card">
          <span className="kpi-label">Research Validation</span>
          {(card.methodology || []).map((m: string) => (
            <div key={m} style={{ fontSize: 12 }}>· {m}</div>
          ))}
          <span className="text-muted" style={{ fontSize: 11 }}>{card.note}</span>
        </div>
      );
    default:
      return null;
  }
};

export const TraddyCopilotDrawer: React.FC<TraddyCopilotDrawerProps> = ({ open, onClose, symbol }) => {
  const [turns, setTurns] = useState<CopilotTurn[]>([]);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const streamRef = useRef<HTMLDivElement | null>(null);
  const idRef = useRef(0);

  useEffect(() => {
    if (open) window.setTimeout(() => inputRef.current?.focus(), 30);
  }, [open]);

  useEffect(() => {
    streamRef.current?.scrollTo({ top: streamRef.current.scrollHeight, behavior: "smooth" });
  }, [turns]);

  const ask = async (question: string) => {
    const q = question.trim();
    if (!q || busy) return;
    const id = ++idRef.current;
    setTurns((t) => [...t, { id, question: q }]);
    setDraft("");
    setBusy(true);
    try {
      const response = await api.copilotAsk(q, symbol);
      setTurns((t) => t.map((x) => (x.id === id ? { ...x, response } : x)));
    } catch (e: any) {
      setTurns((t) => t.map((x) => (x.id === id ? { ...x, error: String(e?.message || e) } : x)));
    } finally {
      setBusy(false);
    }
  };

  if (!open) return null;

  return (
    <div className="ag-copilot-backdrop" onMouseDown={onClose} role="presentation">
      <aside
        className="ag-copilot-drawer"
        role="dialog"
        aria-modal="true"
        aria-label="Vesper Copilot"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="panel-header" style={{ padding: "14px 16px", borderBottom: "1px solid var(--border)" }}>
          <div className="row" style={{ gap: 8 }}>
            <VesperLogo size={17} />
            <span className="panel-title">Vesper Copilot</span>
            <span className="provenance-pill ok mono">$0.00 · READ-ONLY</span>
          </div>
          <button className="btn small" onClick={onClose} aria-label="Close Copilot">
            <X size={13} />
          </button>
        </div>

        <div className="ag-copilot-stream" ref={streamRef}>
          {turns.length === 0 && (
            <div className="stack" style={{ gap: 8 }}>
              <span className="text-muted" style={{ fontSize: 12 }}>
                Answers are assembled from live supervisor state with provenance. No LLM calls, no orders.
              </span>
              {SUGGESTIONS.map((s) => (
                <button key={s} className="btn small" style={{ justifyContent: "flex-start" }} onClick={() => ask(s)}>
                  {s}
                </button>
              ))}
            </div>
          )}
          {turns.map((t) => (
            <div key={t.id} className="stack" style={{ gap: 8 }}>
              <div className="ag-copilot-card" style={{ alignSelf: "flex-end", background: "var(--surface-elevated)", maxWidth: "88%" }}>
                <span style={{ fontSize: 12.5 }}>{t.question}</span>
              </div>
              {!t.response && !t.error && <div className="skeleton-block" style={{ height: 64 }} />}
              {t.error && (
                <div className="ag-copilot-card" role="alert">
                  <span className="text-neg" style={{ fontSize: 12 }}>{t.error}</span>
                </div>
              )}
              {t.response && (
                <>
                  <div className="ag-copilot-card">
                    {String(t.response.answer_markdown || "")
                      .split(/\n\n+/)
                      .map((para: string, i: number) => (
                        <p key={i} style={{ margin: 0, fontSize: 12.5, lineHeight: 1.55 }}>
                          {renderInline(para)}
                        </p>
                      ))}
                    {t.response.dlp?.redactions > 0 && (
                      <span className="text-warn mono" style={{ fontSize: 11 }}>
                        DLP redacted {t.response.dlp.redactions} credential-like token(s) from your question.
                      </span>
                    )}
                  </div>
                  {(t.response.cards || []).map((c: any, i: number) => (
                    <CopilotCard key={`${t.id}-${i}`} card={c} />
                  ))}
                  <span className="text-muted mono" style={{ fontSize: 10.5 }}>
                    {t.response.engine} · executes_orders={String(t.response.executes_orders)} · {(t.response.provenance || []).length} provenance source(s)
                  </span>
                </>
              )}
            </div>
          ))}
        </div>

        <form
          className="ag-copilot-composer"
          onSubmit={(e) => {
            e.preventDefault();
            void ask(draft);
          }}
        >
          <input
            ref={inputRef}
            className="input"
            style={{ flex: 1 }}
            placeholder={`Ask Vesper about ${symbol}: risk, setup, governance, memory…`}
            value={draft}
            maxLength={2000}
            onChange={(e) => setDraft(e.target.value)}
            aria-label="Ask Vesper Copilot"
          />
          <button className="btn small" type="submit" disabled={busy || !draft.trim()} aria-label="Send question">
            <Send size={13} />
          </button>
        </form>
      </aside>
    </div>
  );
};
