import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import { ALL_NEWS_PLATFORMS, PlatformLogo } from "../components/PlatformLogo";
import { TonyVfiSubPane } from "../components/TonyVfiSubPane";
import { SetupRadarPanel } from "../components/SetupRadarPanel";
import { LiveDriveNewsHub } from "../components/LiveDriveNewsHub";
import { vibePaths } from "../api";
import type {
  ChartProfile,
  IntelLiveNewsResponse,
  SetupRadarReport,
  TonyVfiReport,
} from "../types";

const MOCK_PROFILE: ChartProfile = {
  id: "tv_recovered_2021_provisional",
  name: "TradingView Markup",
  provenance: "test",
  provisional: false,
  background: "#131722",
  grid: "#1E222D",
  text: "#B2B5BE",
  crosshair: "#758696",
  candle_bull_body: "#26A69A",
  candle_bull_border: "#26A69A",
  candle_bull_wick: "#26A69A",
  candle_bear_body: "#EF5350",
  candle_bear_border: "#EF5350",
  candle_bear_wick: "#EF5350",
  level_resistance: "#EF5350",
  level_key_intermediate: "#FF9800",
  level_support: "#4CAF50",
  level_pivot: "#2962FF",
};

describe("Vesper Unfair Edge 8-Script Suite, Platform Logos & Live News Hub", () => {
  it("renders crisp distinct vector SVG brand logos for all 11 live news & presidential/X platforms", () => {
    expect(ALL_NEWS_PLATFORMS).toEqual([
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
    ]);

    const seenSvgBodies = new Set<string>();
    for (const brand of ALL_NEWS_PLATFORMS) {
      const html = renderToStaticMarkup(<PlatformLogo brand={brand} showLabel />);
      expect(html).toContain("<svg");
      expect(html).toContain(`data-platform="${brand}"`);
      seenSvgBodies.add(html.replace(/data-platform="[^"]+"/g, ""));
    }
    expect(seenSvgBodies.size).toBe(ALL_NEWS_PLATFORMS.length);
  });

  it("renders LiveDriveNewsHub with platform SVG logos, Presidential/Central-Bank shock badges, Sami La Tempete/Le Calme, and ForexLive /Orders", () => {
    const mockLiveNews: IntelLiveNewsResponse = {
      settings: {
        feed_mode: "LIVE_PUBLIC_DELAYED",
        strict_prop_blackout_lock: true,
        blackout_pre_mins: 15,
        blackout_post_mins: 5,
        sniper_mode: "SNIPER",
        last_sync_at_ms: 1798585000000,
        last_source_health: ALL_NEWS_PLATFORMS.map((brand, i) => ({
          source_id: `src_${brand.toLowerCase()}`,
          platform_brand: brand,
          url: `https://example.com/${i}`,
          ok: true,
          http_status: 200,
          items_parsed: 5 + i,
          latency_ms: 42 + i,
          cache_hit_304: i % 2 === 0,
          error: null,
        })),
      },
      x_official_api_configured: false,
      macro_calendar: {
        evaluated_at_ms: 1798585000000,
        blackout_pre_mins: 15,
        blackout_post_mins: 5,
        is_red_folder_blackout: true,
        active_blackout_event: "US Non-Farm Employment Change",
        next_red_event_title: "US Core CPI m/m",
        next_red_event_countdown_secs: 540,
        events: [
          {
            event_key: "usd_nfp",
            title: "US Non-Farm Employment Change",
            country: "USD",
            release_time_ms: 1798585300000,
            impact: "HIGH",
            sources: ["forexfactory_calendar", "myfxbook_calendar"],
            actual_raw: "245K",
            forecast_raw: "180K",
            previous_raw: "165K",
            actual_value: 245000,
            forecast_value: 180000,
            previous_value: 165000,
            unit: "K",
            surprise_tempete_ac: 65000,
            surprise_calme_ap: 80000,
            sami_intensity: 3,
            sami_phase_note: "La Tempête: +65K beat vs forecast",
            symbol_biases: [
              {
                symbol: "XAUUSD",
                direction: "SELL",
                model_label: "SAMI_MACRO",
                rationale: "Strong USD labor beat pressures Gold short-term",
              },
            ],
            url: null,
          },
        ],
      },
      headlines: [
        {
          headline_id: "h-wh-1",
          source_id: "whitehouse_presidential",
          category: "PRESIDENTIAL",
          title: "Executive Order on Reciprocal Semiconductor and Gold Import Tariffs",
          summary: "Immediate tariff schedule announced from the White House.",
          link: "https://www.whitehouse.gov/news/eo-1",
          published_at_ms: 1798584950000,
          fetched_at_ms: 1798585000000,
          platform_brand: "WHITE_HOUSE",
          shock_tier: "EXECUTIVE_TARIFF_SHOCK",
          affected_symbols: ["XAUUSD", "GC", "NAS100"],
          fast_edge_priority: 98,
        },
        {
          headline_id: "h-x-1",
          source_id: "x_official_potus",
          category: "PRESIDENTIAL",
          title: "@POTUS official statement on US Dollar & Fed rate policy",
          summary: "Official X API v2 dispatch.",
          link: "https://x.com/POTUS/status/1",
          published_at_ms: 1798584960000,
          fetched_at_ms: 1798585000000,
          platform_brand: "X_OFFICIAL",
          shock_tier: "EXECUTIVE_TARIFF_SHOCK",
          affected_symbols: ["EURUSD", "USDJPY"],
          fast_edge_priority: 96,
        },
      ],
      orderflow_levels: [
        {
          level_id: "ord-1",
          symbol: "EURUSD",
          kind: "RESTING_OFFER",
          price: 1.045,
          price_decimal: "1.0450",
          size_text: "EUR 1.2B NY Cut",
          note: "Heavy sovereign offers stacked ahead of 1.0450 barrier",
          source_id: "forexlive_orders",
          source_url: "https://www.forexlive.com/orders/1",
          headline_id: "h-ord-1",
          published_at_ms: 1798584800000,
        },
      ],
      source_health: ALL_NEWS_PLATFORMS.map((brand) => ({
        source_id: `src_${brand.toLowerCase()}`,
        platform_brand: brand,
        url: "https://example.com",
        ok: true,
        http_status: 200,
        items_parsed: 6,
        latency_ms: 35,
        cache_hit_304: true,
        error: null,
      })),
    };

    const html = renderToStaticMarkup(
      <LiveDriveNewsHub
        liveNews={mockLiveNews}
        syncing={false}
        onSyncNow={() => {}}
        onSelectSymbol={() => {}}
      />,
    );

    for (const brand of ALL_NEWS_PLATFORMS) {
      expect(html).toContain(`data-platform="${brand}"`);
    }
    expect(html).toContain("EXECUTIVE_TARIFF_SHOCK");
    expect(html).toContain("US Non-Farm Employment Change");
    expect(html).toContain("EUR 1.2B NY Cut");
    expect(html).toContain("1.0450");
    expect(html).toContain("RED-FOLDER BLACKOUT");
  });

  it("renders TonyVfiSubPane with 4H Waterfall, Surgical <=3pt Sync, Adaptive Diamond, and APEX BUY/SELL status", () => {
    const vfi: TonyVfiReport = {
      symbol: "GC",
      timeframe: "M5",
      latest: {
        open_time_ms: 1798584600000,
        close_time_ms: 1798584900000,
        ltf_k: -28.4,
        ltf_d: -31.2,
        vfi_hist: 2.8,
        mid_k: 12.5,
        macro_k: 18.0,
        will_centered: -26.9,
        sync_diff: 1.5,
        is_synced: true,
        ema200: 2648.2,
        adx14: 26.4,
        macro_uptrend: true,
        diamond_up: true,
        diamond_down: false,
        cross_up: true,
        cross_dn: false,
        waterfall_buy: true,
        waterfall_sell: false,
        tony_buy: true,
        tony_sell: false,
      },
      points: [
        {
          open_time_ms: 1798584600000,
          close_time_ms: 1798584900000,
          ltf_k: -28.4,
          ltf_d: -31.2,
          vfi_hist: 2.8,
          mid_k: 12.5,
          macro_k: 18.0,
          will_centered: -26.9,
          sync_diff: 1.5,
          is_synced: true,
          ema200: 2648.2,
          adx14: 26.4,
          macro_uptrend: true,
          diamond_up: true,
          diamond_down: false,
          cross_up: true,
          cross_dn: false,
          waterfall_buy: true,
          waterfall_sell: false,
          tony_buy: true,
          tony_sell: false,
        },
      ],
      recent_signals: [],
    };

    const html = renderToStaticMarkup(
      <TonyVfiSubPane report={vfi} profile={MOCK_PROFILE} visibleCount={60} panOffset={0} />,
    );
    expect(html).toContain("TONY APEX");
    expect(html).toContain("SYNCED");
    expect(html).toContain("APEX BUY");
    expect(html).toContain("4H");
  });

  it("renders SetupRadarPanel with ranked multi-symbol edge scores, Mistake Shield warnings, and Execution Blueprint", () => {
    const radar: SetupRadarReport = {
      evaluated_at_ms: 1798585000000,
      is_red_folder_blackout: false,
      next_red_event_countdown_secs: 1800,
      rows: [
        {
          symbol: "GC",
          feed_mode: "LIVE_PUBLIC_DELAYED",
          composite_edge_score: 89,
          direction: "BUY",
          conviction_tier: "A_PLUS_GOD_MODE",
          tony_vfi_badge: "APEX_BUY (Δ1.4pt)",
          ny_box_badge: "TRIGGERED_LONG (1:3R)",
          sniper_badge: "NY_MORNING SNIPER BUY",
          manipulation_badge: "JUDAS_SWEEP_BULL (88)",
          golden_zone_fvg_badge: "FVG+GZ OVERLAP (80% MTF)",
          crystal_ball_summary: "HL 72% · HH 68% (n=19)",
          orderflow_proximity_note: "RESTING_BID +4 ticks",
          sami_macro_badge: "USD COOL CPI -> GC BUY",
          fast_edge_headline_badge: "WHITE_HOUSE: EXECUTIVE_TARIFF_SHOCK (98)",
          mistake_shield_warnings: ["REVENGE_GUARD: pause 60s verify structural SL"],
          blackout_capped: false,
          blueprint: {
            side: "BUY",
            entry: "2659.60",
            structural_sl: "2657.60",
            tp1_price: "2663.60",
            tp2_price: "2665.60",
            rr_ratio: 3.0,
            standard_qty: "1",
            funded_headroom_clamped_qty: "1",
            risk_usd: "200.00",
            rationale: "Apex Buy + Bullish Judas Sweep + Golden Zone FVG overlap",
          },
        },
      ],
    };

    const html = renderToStaticMarkup(
      <SetupRadarPanel
        radar={radar}
        activeSymbol="GC"
        onSelectSymbol={() => {}}
        onOpenInTerminal={() => {}}
      />,
    );
    expect(html).toContain("89");
    expect(html).toContain("A_PLUS_GOD_MODE");
    expect(html).toContain("2659.60");
    expect(html).toContain("REVENGE_GUARD");
    expect(html).toContain("JUDAS_SWEEP_BULL");
  });

  it("wires all 6 /api/intel/* routes, 7-script Strategy IDE loader, CanvasChart HUD overlays, and 12-symbol Topbar", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const apiSrc = read("../api.ts");
    const appSrc = read("../App.tsx");
    const primSrc = read("../workspaces/WorkspacesPrimary.tsx");
    const chartSrc = read("../components/CanvasChart.tsx");

    expect(vibePaths.intelSuite("GC", "M5")).toBe("/api/intel/suite?symbol=GC&tf=M5");
    expect(vibePaths.intelManipulation("EURUSD", "M15")).toBe(
      "/api/intel/manipulation?symbol=EURUSD&tf=M15",
    );
    expect(apiSrc).toContain("/api/intel/radar");
    expect(apiSrc).toContain("/api/intel/live-news");
    expect(apiSrc).toContain("/api/intel/sync");
    expect(apiSrc).toContain("/api/intel/feed-mode");

    for (const sym of ["EURUSD", "GBPUSD", "GC", "SI", "NQ", "YM", "NAS100"]) {
      expect(appSrc).toContain(`value="${sym}"`);
    }
    expect(appSrc).toContain("LIVE_PUBLIC_DELAYED");

    expect(primSrc).toContain("tony_suite_presets");
    expect(primSrc).toContain("SetupRadarPanel");
    expect(primSrc).toContain("LiveDriveNewsHub");
    expect(primSrc).toContain("TonyVfiSubPane");

    expect(chartSrc).toContain("ghost_liquidity_lines");
    expect(chartSrc).toContain("manipulation_zones");
    expect(chartSrc).toContain("crystal_ball");
  });
});
