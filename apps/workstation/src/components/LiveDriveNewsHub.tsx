import React, { useState } from "react";
import { ALL_NEWS_PLATFORMS, PlatformLogo, normalizePlatformBrand } from "./PlatformLogo";
import type { IntelLiveNewsResponse } from "../types";

export interface LiveDriveNewsHubProps {
  liveNews: IntelLiveNewsResponse | null | undefined;
  syncing: boolean;
  onSyncNow: (forceRefresh?: boolean) => void;
  onSelectSymbol?: (symbol: string) => void;
}

function fmtShortUtc(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "—";
  return new Date(ms).toISOString().replace("T", " ").slice(5, 16) + " UTC";
}

function shockBadgeClass(tier: string): string {
  if (tier === "EXECUTIVE_TARIFF_SHOCK" || tier === "CENTRAL_BANK_SHOCK") {
    return "tag err mono";
  }
  if (tier === "INSTITUTIONAL_FLOW" || tier === "MACRO_RELEASE") {
    return "tag warn mono";
  }
  return "tag mono";
}

export const LiveDriveNewsHub: React.FC<LiveDriveNewsHubProps> = ({
  liveNews,
  syncing,
  onSyncNow,
  onSelectSymbol,
}) => {
  const [brandFilter, setBrandFilter] = useState<string>("ALL");
  const [shockOnly, setShockOnly] = useState<boolean>(false);

  const cal = liveNews?.macro_calendar;
  const headlines = liveNews?.headlines ?? [];
  const orders = liveNews?.orderflow_levels ?? [];
  const healthByBrand = new Map<string, { okCount: number; total: number; hit304: number; items: number; latencyMs: number }>();

  for (const h of liveNews?.source_health ?? []) {
    const b = normalizePlatformBrand(h.platform_brand || h.source_id);
    const cur = healthByBrand.get(b) ?? { okCount: 0, total: 0, hit304: 0, items: 0, latencyMs: 0 };
    cur.total += 1;
    if (h.ok) cur.okCount += 1;
    if (h.cache_hit_304) cur.hit304 += 1;
    cur.items += h.items_parsed || 0;
    cur.latencyMs = Math.max(cur.latencyMs, h.latency_ms || 0);
    healthByBrand.set(b, cur);
  }

  const filteredHeadlines = headlines.filter((h) => {
    const b = normalizePlatformBrand(h.platform_brand || h.source_id);
    if (brandFilter !== "ALL" && b !== brandFilter) return false;
    if (
      shockOnly &&
      h.shock_tier !== "EXECUTIVE_TARIFF_SHOCK" &&
      h.shock_tier !== "CENTRAL_BANK_SHOCK" &&
      h.shock_tier !== "INSTITUTIONAL_FLOW"
    ) {
      return false;
    }
    return true;
  });

  return (
    <div className="stack" data-testid="live-drive-news-hub">
      {/* 1. Multi-Platform Fast-Edge Header & 11-Platform Brand Logo Strip */}
      <div className="panel stack">
        <div className="panel-header">
          <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
            <h2 className="panel-title">
              Multi-Platform Fast-Edge Live Wire, Presidential/X Dispatch &amp; Institutional Orderflow
            </h2>
            {cal?.is_red_folder_blackout ? (
              <span className="tag err mono">
                RED-FOLDER BLACKOUT: {cal.active_blackout_event || "HIGH-IMPACT WINDOW"}
              </span>
            ) : cal?.next_red_event_countdown_secs != null ? (
              <span className="tag warn mono">
                NEXT RED FOLDER: {cal.next_red_event_title || "EVENT"} (T-
                {Math.max(1, Math.round(cal.next_red_event_countdown_secs / 60))}m)
              </span>
            ) : (
              <span className="tag ok mono">304 ETAG FAST-EDGE · SSRF-ALLOWLISTED HTTPS</span>
            )}
          </div>
          <div className="row" style={{ gap: 6 }}>
            <span
              className={`tag mono ${liveNews?.x_official_api_configured ? "ok" : ""}`}
              title="Sanctioned Official X API v2 (@POTUS / @WhiteHouse / @realDonaldTrump / @federalreserve via X_BEARER_TOKEN); zero unauthorized scraping"
            >
              {liveNews?.x_official_api_configured
                ? "X API v2 LIVE"
                : "X API v2 READY (SET X_BEARER_TOKEN)"}
            </span>
            <button
              type="button"
              className="btn small primary"
              disabled={syncing}
              onClick={() => onSyncNow(false)}
            >
              {syncing ? "Syncing 15 Feeds…" : "Sync All Live Platforms"}
            </button>
          </div>
        </div>

        {/* Interactive 11-Platform Vector Logo Directory & Filter Bar */}
        <div
          className="row"
          role="group"
          aria-label="Filter by News Platform"
          style={{ gap: 6, flexWrap: "wrap" }}
        >
          <button
            type="button"
            className={`layer-chip mono ${brandFilter === "ALL" ? "on" : ""}`}
            onClick={() => setBrandFilter("ALL")}
          >
            ALL ({headlines.length})
          </button>
          {ALL_NEWS_PLATFORMS.map((brand) => {
            const stat = healthByBrand.get(brand);
            const active = brandFilter === brand;
            return (
              <button
                key={brand}
                type="button"
                className={`layer-chip ${active ? "on" : ""}`}
                onClick={() => setBrandFilter(active ? "ALL" : brand)}
                style={{ display: "inline-flex", alignItems: "center", gap: 5, padding: "3px 7px" }}
                title={
                  stat
                    ? `${brand}: ${stat.okCount}/${stat.total} feeds OK · ${stat.items} items · ${stat.latencyMs}ms${stat.hit304 > 0 ? " · 304 Fast-Edge hit" : ""}`
                    : brand === "X_OFFICIAL"
                      ? "Official X API v2 (@POTUS / @WhiteHouse) — active when X_BEARER_TOKEN is configured"
                      : `${brand} official feed`
                }
              >
                <PlatformLogo brand={brand} size={15} showLabel compactLabel />
                {stat && (
                  <span
                    className={`ag-dot ${stat.okCount > 0 ? "ok" : "warn"}`}
                    aria-hidden="true"
                  />
                )}
              </button>
            );
          })}
          <button
            type="button"
            className={`layer-chip mono ${shockOnly ? "on" : ""}`}
            onClick={() => setShockOnly((v) => !v)}
          >
            Shock / Tariff / CB Only
          </button>
        </div>

        {/* Breaking Multi-Platform Wire Table with Vector Logos */}
        {filteredHeadlines.length === 0 ? (
          <div className="text-muted mono" style={{ fontSize: 11.5, padding: "6px 2px" }}>
            No synced live headlines in current filter — click &ldquo;Sync All Live Platforms&rdquo; to pull live dispatches across ForexFactory, Myfxbook, InvestingLive/ForexLive, White House, US Federal Register, Fed, ECB, BoE, BoJ, and CNBC.
          </div>
        ) : (
          <div className="table-wrap" style={{ maxHeight: 310, overflowY: "auto" }}>
            <table className="compact-table">
              <thead>
                <tr>
                  <th>Platform</th>
                  <th>Time</th>
                  <th>Urgency / Shock</th>
                  <th>Headline &amp; Summary</th>
                  <th>Affected Symbols</th>
                </tr>
              </thead>
              <tbody>
                {filteredHeadlines.slice(0, 40).map((h) => (
                  <tr key={h.headline_id}>
                    <td>
                      <PlatformLogo brand={h.platform_brand || h.source_id} size={16} showLabel compactLabel />
                    </td>
                    <td className="mono text-muted" style={{ whiteSpace: "nowrap", fontSize: 11 }}>
                      {fmtShortUtc(h.published_at_ms)}
                    </td>
                    <td>
                      <span className={shockBadgeClass(h.shock_tier)}>
                        {h.shock_tier || h.category} · {h.fast_edge_priority}
                      </span>
                    </td>
                    <td>
                      <div style={{ fontWeight: 600, fontSize: 12 }}>{h.title}</div>
                      {h.summary && (
                        <div className="text-muted" style={{ fontSize: 11 }}>
                          {h.summary.slice(0, 180)}
                        </div>
                      )}
                    </td>
                    <td>
                      <div className="row" style={{ gap: 4, flexWrap: "wrap" }}>
                        {(h.affected_symbols || []).map((sym) => (
                          <button
                            key={sym}
                            type="button"
                            className="btn small mono"
                            style={{ padding: "1px 6px", fontSize: 10.5 }}
                            onClick={() => onSelectSymbol?.(sym)}
                          >
                            {sym}
                          </button>
                        ))}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* 2. Two-Column Fused Sami Macro Calendar (La Tempete / Le Calme) + ForexLive /Orders */}
      <div className="grid-2">
        <div className="panel stack">
          <div className="panel-header">
            <div className="row" style={{ gap: 6 }}>
              <PlatformLogo brand="FOREXFACTORY" size={15} />
              <PlatformLogo brand="MYFXBOOK" size={15} />
              <h2 className="panel-title">
                Cross-Verified Macro Calendar (Sami La Tempête &amp; Le Calme)
              </h2>
            </div>
            <span className="tag ok mono">{cal?.events?.length ?? 0} EVENTS</span>
          </div>
          {(cal?.events?.length ?? 0) === 0 ? (
            <div className="text-muted" style={{ fontSize: 12 }}>
              Sync live feeds to populate this week&apos;s cross-verified ForexFactory + Myfxbook macro releases.
            </div>
          ) : (
            <div className="table-wrap" style={{ maxHeight: 270, overflowY: "auto" }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Time</th>
                    <th>Ccy</th>
                    <th>Event</th>
                    <th>Act / Fcst / Prev</th>
                    <th>Sami Surprise &amp; Bias</th>
                  </tr>
                </thead>
                <tbody>
                  {(cal?.events ?? []).slice(0, 35).map((ev) => (
                    <tr key={ev.event_key}>
                      <td className="mono" style={{ fontSize: 10.5, whiteSpace: "nowrap" }}>
                        {fmtShortUtc(ev.release_time_ms)}
                      </td>
                      <td>
                        <span
                          className={`tag mono ${
                            ev.impact === "HIGH" ? "err" : ev.impact === "MEDIUM" ? "warn" : ""
                          }`}
                        >
                          {ev.country}
                        </span>
                      </td>
                      <td>
                        <strong style={{ fontSize: 11.5 }}>{ev.title}</strong>
                        <div className="row" style={{ gap: 4, marginTop: 2 }}>
                          {ev.sources.map((src) => (
                            <PlatformLogo key={src} brand={src} size={12} />
                          ))}
                        </div>
                      </td>
                      <td className="mono tnum" style={{ fontSize: 11 }}>
                        {ev.actual_raw || "—"} / {ev.forecast_raw || "—"} / {ev.previous_raw || "—"}
                      </td>
                      <td className="mono" style={{ fontSize: 10.5 }}>
                        <div>{ev.sami_phase_note}</div>
                        <div className="row" style={{ gap: 4, flexWrap: "wrap", marginTop: 2 }}>
                          {ev.symbol_biases.slice(0, 3).map((b) => (
                            <span
                              key={`${b.symbol}-${b.direction}`}
                              className={`tag ${b.direction === "BUY" ? "ok" : "err"}`}
                              style={{ fontSize: 9.5 }}
                            >
                              {b.symbol} {b.direction}
                            </span>
                          ))}
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>

        <div className="panel stack">
          <div className="panel-header">
            <div className="row" style={{ gap: 6 }}>
              <PlatformLogo brand="FOREXLIVE" size={15} showLabel compactLabel />
              <h2 className="panel-title">Institutional /Orders &amp; NY-Cut Option Expiries</h2>
            </div>
            <span className="tag mono">{orders.length} LEVELS</span>
          </div>
          {orders.length === 0 ? (
            <div className="text-muted" style={{ fontSize: 12 }}>
              Sync live feeds to extract resting bank bids/offers, stop clusters, and 10:00 ET NY-cut option expiries onto your charts.
            </div>
          ) : (
            <div className="table-wrap" style={{ maxHeight: 270, overflowY: "auto" }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Symbol</th>
                    <th>Type</th>
                    <th>Price</th>
                    <th>Size / Desk Note</th>
                  </tr>
                </thead>
                <tbody>
                  {orders.slice(0, 30).map((ord) => (
                    <tr key={ord.level_id}>
                      <td>
                        <button
                          type="button"
                          className="btn small mono"
                          onClick={() => onSelectSymbol?.(ord.symbol)}
                        >
                          {ord.symbol}
                        </button>
                      </td>
                      <td>
                        <span
                          className={`tag mono ${
                            ord.kind === "RESTING_BID"
                              ? "ok"
                              : ord.kind === "RESTING_OFFER"
                                ? "err"
                                : "warn"
                          }`}
                        >
                          {ord.kind}
                        </span>
                      </td>
                      <td className="mono tnum">
                        <strong>{ord.price_decimal}</strong>
                      </td>
                      <td style={{ fontSize: 11.5 }}>
                        {ord.size_text && <strong className="mono">{ord.size_text} · </strong>}
                        <span className="text-muted">{ord.note}</span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
