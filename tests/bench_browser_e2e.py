#!/usr/bin/env python3
"""
EXP-019: Real Chromium Playwright Workstation E2E & Performance Benchmark.

Runs headless Google Chrome against a live Traddy supervisor (`http://127.0.0.1:8787`)
to capture real browser-level performance and visual-integrity metrics:
  1. Cold boot time to meaningful workstation render (Command Center KPIs)
  2. All 12 workspace keyboard-shortcut navigation latency (keys 1-9, 0, -, =)
     + horizontal overflow check (`scrollWidth <= innerWidth + 1`)
  3. Terminal interactive chart pan & wheel-zoom Canvas draw HUD + rAF frame deltas
  4. Replay step input-to-present latency (15 consecutive ArrowRight steps)
  5. Blind Guided Practice masked chart & submission E2E verification
  6. Settings modal (,) open/close + Chromium JS Heap memory (`performance.memory`)
  7. Zero uncaught `pageerror` or application `console.error` assertions
"""

import json
import math
import os
import statistics
import sys
import time
from datetime import datetime, timezone
from playwright.sync_api import sync_playwright

BASE_URL = os.environ.get("TRADDY_BENCH_URL", "http://127.0.0.1:8787")
OUT_PATH = sys.argv[1] if len(sys.argv) > 1 else "evidence/browser_bench_exp019.json"


def pct(values: list[float], p: float) -> float:
    if not values:
        return 0.0
    s = sorted(values)
    idx = min(len(s) - 1, max(0, int(math.ceil((p / 100.0) * len(s))) - 1))
    return round(s[idx], 3)


def main() -> int:
    page_errors: list[str] = []
    console_errors: list[str] = []

    with sync_playwright() as p:
        executable = "/usr/bin/google-chrome" if os.path.exists("/usr/bin/google-chrome") else None
        launch_kwargs = {
            "headless": True,
            "args": [
                "--no-sandbox",
                "--disable-dev-shm-usage",
                "--enable-precise-memory-info",
            ],
        }
        if executable:
            launch_kwargs["executable_path"] = executable

        browser = p.chromium.launch(**launch_kwargs)
        context = browser.new_context(viewport={"width": 1440, "height": 900})
        page = context.new_page()

        page.on("pageerror", lambda err: page_errors.append(str(err)))
        page.on(
            "console",
            lambda msg: console_errors.append(msg.text)
            if msg.type == "error"
            else None,
        )

        # 1. Cold boot timing
        t0 = time.perf_counter()
        page.goto(BASE_URL, wait_until="networkidle", timeout=30000)
        page.wait_for_selector(".workspace-main .panel", timeout=15000)
        cold_boot_ms = round((time.perf_counter() - t0) * 1000.0, 2)

        # 2. Traverse all 12 workspaces via keyboard shortcuts
        shortcuts = [
            ("1", "Command Center"),
            ("2", "Trading Terminal"),
            ("3", "Market Structure"),
            ("4", "Macro & News"),
            ("5", "Strategy IDE"),
            ("6", "Backtest & Evolution"),
            ("r", "Risk & Options"),
            ("7", "Replay & Coach"),
            ("8", "TradeZella Journal"),
            ("9", "Funded Accounts"),
            ("0", "Library & Provenance"),
            ("g", "Enterprise Governance & Ops"),
            ("-", "Swarm & Adversarial"),
            ("=", "Hindsight Memory"),
        ]
        nav_results = []
        overflow_failures = []
        for key, name in shortcuts:
            t_nav = time.perf_counter()
            page.keyboard.press(key)
            # Wait two animation frames for React commit + layout paint
            page.evaluate(
                "() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))"
            )
            elapsed_ms = round((time.perf_counter() - t_nav) * 1000.0, 2)
            dims = page.evaluate(
                "() => ({ scrollW: document.documentElement.scrollWidth, innerW: window.innerWidth })"
            )
            overflow = dims["scrollW"] > dims["innerW"] + 1
            if overflow:
                overflow_failures.append({"workspace": name, **dims})
            nav_results.append(
                {
                    "key": key,
                    "workspace": name,
                    "render_ms": elapsed_ms,
                    "horizontal_overflow": overflow,
                }
            )

        # 3. Interactive Terminal chart pan/zoom + rAF frame deltas + Canvas HUD draw time
        page.keyboard.press("2")
        page.wait_for_selector("canvas", timeout=10000)
        canvas = page.locator("canvas").first
        box = canvas.bounding_box()
        assert box is not None, "Terminal chart canvas bounding box missing"

        # Start collecting rAF frame deltas in page context during pan + wheel zoom
        page.evaluate(
            """() => {
            window.__rafDeltas = [];
            window.__rafActive = true;
            let last = performance.now();
            function tick(now) {
              if (!window.__rafActive) return;
              window.__rafDeltas.push(now - last);
              last = now;
              requestAnimationFrame(tick);
            }
            requestAnimationFrame(tick);
          }"""
        )

        cx = box["x"] + box["width"] * 0.55
        cy = box["y"] + box["height"] * 0.50
        page.mouse.move(cx, cy)
        page.mouse.down()
        for step in range(1, 21):
            page.mouse.move(cx - step * 8, cy)
            page.wait_for_timeout(12)
        page.mouse.up()
        # Wheel zoom in and out
        for delta_y in (-180, -180, 180, 180, -120):
            page.mouse.wheel(0, delta_y)
            page.wait_for_timeout(20)

        raf_deltas = page.evaluate(
            """() => {
            window.__rafActive = false;
            return window.__rafDeltas.slice(1);
          }"""
        )
        hud_text = page.locator(".canvas-draw-hud").first.inner_text() if page.locator(".canvas-draw-hud").count() > 0 else ""

        # Parse numeric canvas draw p50/p95 from HUD if present
        canvas_hud_summary = hud_text.strip()

        # 4. Replay step input-to-present latency (15 steps)
        page.keyboard.press("7")
        page.wait_for_selector("canvas", timeout=10000)
        replay_step_latencies: list[float] = []
        for _ in range(15):
            t_step = time.perf_counter()
            page.keyboard.press("ArrowRight")
            page.evaluate(
                "() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))"
            )
            replay_step_latencies.append(round((time.perf_counter() - t_step) * 1000.0, 2))

        # 5. Blind Guided Practice: targeted Step +1 Bar, Submit ABSTAIN & revealed future verification
        blind_verified = False
        blind_step_verified = False
        blind_grade_verified = False
        blind_btn = page.get_by_role("button", name="Guided Blind Practice")
        if blind_btn.count() > 0:
            blind_btn.first.click()
            page.wait_for_timeout(450)
            body_text = page.locator(".workspace-main").inner_text()
            blind_verified = "MASKED INDEX:" in body_text
            step_btn = page.get_by_role("button", name="Step +1 Bar")
            if step_btn.count() > 0 and step_btn.first.is_enabled():
                step_btn.first.click()
                page.wait_for_timeout(300)
                blind_step_verified = "Stepped masked drill" in page.locator(".workspace-main").inner_text()
            abstain_btn = page.get_by_role("button", name="Submit ABSTAIN")
            if abstain_btn.count() > 0 and abstain_btn.first.is_enabled():
                abstain_btn.first.click()
                page.wait_for_timeout(450)
                graded_text = page.locator(".workspace-main").inner_text()
                blind_grade_verified = "AI COACH GRADE:" in graded_text and "REVEALED FUTURE" in graded_text

        # 5b. Exercise Wave 17 interactive controls (Multi-Chart 4-Quad, Market SQL, Strategy IDE Indicator, Backtest Sweep, Funded What-If, Memory KG ACL)
        wave17_checks: dict[str, bool] = {}

        # Multi-Chart 4-Quad layout on Terminal
        page.keyboard.press("2")
        page.wait_for_timeout(250)
        quad_btn = page.get_by_role("button", name="4-Quad")
        if quad_btn.count() > 0:
            quad_btn.first.click()
            page.wait_for_timeout(350)
            wave17_checks["terminal_4quad_charts"] = page.locator("canvas").count() >= 4
            page.get_by_role("button", name="2-Stack").first.click()
            page.wait_for_timeout(200)

        # Market Read-Only SQL + Benchmark Console + Microstructure Hypothesis Panel
        page.keyboard.press("3")
        page.wait_for_timeout(300)
        sql_btn = page.get_by_role("button", name="Run Read-Only SQL + Benchmark")
        if sql_btn.count() > 0:
            sql_btn.first.click()
            page.wait_for_timeout(550)
            txt = page.locator(".workspace-main").inner_text().lower()
            wave17_checks["market_sql_console"] = "engine:" in txt and "apache parquet (snappy)" in txt
            wave17_checks["market_microstructure_hypothesis"] = "research hypothesis" in txt and "vpin" in txt

        # Strategy IDE Pine Indicator + NL Drafter
        page.keyboard.press("5")
        page.wait_for_timeout(300)
        ind_btn = page.get_by_role("button", name="Pine Indicator")
        if ind_btn.count() > 0:
            ind_btn.first.click()
            page.wait_for_timeout(200)
            wave17_checks["ide_pine_indicator"] = "indicator(" in page.locator(".workspace-main").inner_text()

        # Backtest Parallel Parameter Sweep
        page.keyboard.press("6")
        page.wait_for_timeout(350)
        sweep_btn = page.get_by_role("button", name="Execute Sweep")
        if sweep_btn.count() > 0:
            sweep_btn.first.click()
            page.wait_for_timeout(700)
            wave17_checks["backtest_parallel_sweep"] = "cvar5" in page.locator(".workspace-main").inner_text().lower()

        # Funded Accounts All 5 Accounts + What-If Simulator
        page.keyboard.press("9")
        page.wait_for_timeout(350)
        sim_btn = page.get_by_role("button", name="Simulate Path")
        if sim_btn.count() > 0:
            sim_btn.first.click()
            page.wait_for_timeout(450)
            txt = page.locator(".workspace-main").inner_text().lower()
            wave17_checks["funded_what_if_sim"] = (
                "payout eligible:" in txt
                and "topstepx-live-funded" in txt
                and "mt5-demo-unverified" in txt
            )

        # Memory Interactive Knowledge Graph + Public-Only ACL
        page.keyboard.press("=")
        page.wait_for_timeout(350)
        acl_lbl = page.get_by_text("Public-Only ACL")
        if acl_lbl.count() > 0:
            acl_lbl.first.click()
            page.wait_for_timeout(350)
            wave17_checks["memory_kg_acl_filter"] = (
                "interactive provenance knowledge graph" in page.locator(".workspace-main").inner_text().lower()
            )

        # Enterprise Governance & Ops Console (Four-Eyes Poka-Yoke + Verify Chain + Signed Attestation + JWKS/SCIM/Traces)
        page.keyboard.press("g")
        page.wait_for_timeout(500)
        sub_prop_btn = page.get_by_role("button", name="Submit Proposal")
        if sub_prop_btn.count() > 0:
            sub_prop_btn.first.click()
            page.wait_for_timeout(450)
        approve_btns = page.get_by_role("button", name="Approve")
        self_approve_disabled = approve_btns.count() > 0 and approve_btns.first.is_disabled()
        verify_btn = page.get_by_role("button", name="Verify Chain")
        if verify_btn.count() > 0:
            verify_btn.first.click()
            page.wait_for_timeout(350)
        att_btn = page.get_by_role("button", name="Sign Attestation Pack")
        if att_btn.count() > 0:
            att_btn.first.click()
            page.wait_for_timeout(450)
        ent_txt = page.locator(".workspace-main").inner_text()
        wave17_checks["enterprise_governance_console"] = (
            self_approve_disabled
            and "Ed25519 Signed Compliance Attestation Pack Verified" in ent_txt
            and "JWKS Signing Key Ring" in ent_txt
            and "SCIM 2.0 Provisioning" in ent_txt
            and "Request Traces" in ent_txt
        )

        # Decision Notch pill expand & collapse
        notch_pill = page.locator(".ag-notch-pill")
        notch_ok = False
        if notch_pill.count() > 0:
            notch_pill.first.click()
            page.wait_for_timeout(200)
            notch_ok = page.locator('[aria-label="Decision details"]').count() > 0
            notch_pill.first.click()
            page.wait_for_timeout(120)
        wave17_checks["decision_notch_capsule"] = notch_ok

        # Traddy Copilot Drawer (Ctrl+j shortcut -> grounded ask -> Escape close)
        page.keyboard.press("Control+j")
        page.wait_for_timeout(250)
        copilot_dialog = page.locator('[aria-label="Traddy Copilot"]')
        copilot_opened = copilot_dialog.count() > 0
        copilot_answered = False
        if copilot_opened:
            sugg_btns = page.locator(".ag-copilot-stream button")
            if sugg_btns.count() > 0:
                sugg_btns.first.click()
                page.wait_for_timeout(450)
                copilot_answered = page.locator(".ag-copilot-card").count() >= 2
            page.keyboard.press("Escape")
            page.wait_for_timeout(150)
        wave17_checks["traddy_copilot_drawer"] = (
            copilot_opened and copilot_answered and page.locator('[aria-label="Traddy Copilot"]').count() == 0
        )

        # Vibe-Trading & Institutional Quant Upgrade Checks (Risk & Options, Brinson Attribution, Value-Only Rebalance, Alpha Zoo, Shadow Account, Desk/Briefs/MCP)
        page.keyboard.press("r")
        page.wait_for_timeout(550)
        inj_btn = page.get_by_role("button", name="Test Arbitrage Injection")
        if inj_btn.count() > 0:
            inj_btn.first.scroll_into_view_if_needed()
            inj_btn.first.click()
            page.wait_for_timeout(400)
        ro_txt = page.locator(".workspace-main").inner_text()
        wave17_checks["risk_options_euler_and_arb"] = (
            "Euler Sum 100.0%" in ro_txt
            and "Basel VaR Traffic Light" in ro_txt
            and "Brinson–Fachler & Carino Multi-Period Attribution" in ro_txt
            and "Residual 0.0000%" in ro_txt
            and "VALUE-ONLY PROPOSAL · ZERO ORDERS" in ro_txt
            and "executes_orders=false" in ro_txt
            and "VIOLATION(S)" in ro_txt
            and "NaN" not in ro_txt
        )

        page.keyboard.press("6")
        page.wait_for_timeout(450)
        bt_txt = page.locator(".workspace-main").inner_text()
        wave17_checks["alpha_zoo_and_compare"] = (
            "LOOKAHEAD BANNED" in bt_txt
            and "Shared-Date Strategy Comparison" in bt_txt
            and "Export Fills CSV" in bt_txt
            and "NaN" not in bt_txt
        )

        page.keyboard.press("8")
        page.wait_for_timeout(450)
        j_txt = page.locator(".workspace-main").inner_text()
        wave17_checks["journal_shadow_account"] = (
            "Shadow Account" in j_txt
            and "Behavioral Alpha" in j_txt
            and "NaN" not in j_txt
        )

        page.keyboard.press("-")
        page.wait_for_timeout(450)
        desk_btn = page.get_by_role("button", name="Run Desk Committee")
        if desk_btn.count() > 0:
            desk_btn.first.scroll_into_view_if_needed()
            desk_btn.first.click()
            page.wait_for_timeout(450)
        brief_btn = page.get_by_role("button", name="Run Brief Now")
        if brief_btn.count() > 0:
            brief_btn.first.scroll_into_view_if_needed()
            brief_btn.first.click()
            page.wait_for_timeout(350)
        sw_txt = page.locator(".workspace-main").inner_text()
        wave17_checks["swarm_desk_briefs_and_mcp"] = (
            "Multi-Agent Institutional Desk Presets" in sw_txt
            and "DRY_RUN_OUTBOX" in sw_txt
            and "26 Tools" in sw_txt
            and "LIVE ORDERS BARRED OFF MCP" in sw_txt
        )

        # 6. Settings modal shortcut (,)
        page.keyboard.press(",")
        page.wait_for_timeout(250)
        settings_opened = page.locator('[aria-label="Workstation Settings"]').count() > 0
        page.keyboard.press("Escape")
        page.wait_for_timeout(120)

        # 7. Dual-Theme & Compact Viewport Pass: Light Mode @ 1024x768 across all 14 workspaces
        page.set_viewport_size({"width": 1024, "height": 768})
        page.keyboard.press("t")
        page.wait_for_timeout(200)
        light_theme_active = page.evaluate(
            "() => document.documentElement.getAttribute('data-theme') === 'light'"
        )
        light_overflow_failures = []
        for key, name in shortcuts:
            page.keyboard.press(key)
            page.evaluate(
                "() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))"
            )
            dims = page.evaluate(
                "() => ({ scrollW: document.documentElement.scrollWidth, innerW: window.innerWidth })"
            )
            if dims["scrollW"] > dims["innerW"] + 1:
                light_overflow_failures.append({"workspace": name, **dims})

        # 8. Chromium JS Heap memory
        js_heap_mb = page.evaluate(
            "() => performance.memory ? +(performance.memory.usedJSHeapSize / (1024*1024)).toFixed(2) : null"
        )

        browser.close()

    all_wave17_ok = len(wave17_checks) == 14 and all(wave17_checks.values())
    report = {
        "experiment_id": "EXP-019",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "url": BASE_URL,
        "viewports_verified": ["1440x900 (dark)", "1024x768 (light)"],
        "browser_engine": "headless Google Chrome (Playwright sync_api)",
        "hardware_caveat": (
            "Measured in headless Linux Chromium (software Skia compositor at 60 Hz Chromium rAF cadence). "
            "Validates real DOM/Canvas2D interactive frame time, zero console/page errors, zero layout overflow "
            "in both Dark 1440x900 and Light 1024x768, and interactive Wave 17 controls; 240 Hz display-to-glass "
            "requires Apple Silicon macOS with a 240 Hz ProMotion/external display."
        ),
        "cold_boot_to_kpis_ms": cold_boot_ms,
        "workspaces_tested": len(nav_results),
        "workspace_nav_ms": nav_results,
        "workspace_nav_p50_ms": pct([r["render_ms"] for r in nav_results], 50),
        "workspace_nav_p95_ms": pct([r["render_ms"] for r in nav_results], 95),
        "horizontal_overflow_count": len(overflow_failures),
        "horizontal_overflow_details": overflow_failures,
        "light_1024x768_theme_verified": light_theme_active,
        "light_1024x768_overflow_count": len(light_overflow_failures),
        "light_1024x768_overflow_details": light_overflow_failures,
        "terminal_pan_zoom_raf_samples": len(raf_deltas),
        "terminal_pan_zoom_raf_p50_ms": pct(raf_deltas, 50),
        "terminal_pan_zoom_raf_p95_ms": pct(raf_deltas, 95),
        "terminal_pan_zoom_raf_p99_ms": pct(raf_deltas, 99),
        "terminal_canvas_draw_hud": canvas_hud_summary,
        "replay_step_samples": len(replay_step_latencies),
        "replay_step_input_to_present_p50_ms": pct(replay_step_latencies, 50),
        "replay_step_input_to_present_p95_ms": pct(replay_step_latencies, 95),
        "replay_step_mean_ms": round(statistics.mean(replay_step_latencies), 2)
        if replay_step_latencies
        else 0.0,
        "blind_guided_practice_masked_verified": blind_verified,
        "blind_guided_practice_step_verified": blind_step_verified,
        "blind_guided_practice_grade_verified": blind_grade_verified,
        "wave17_interactive_checks": wave17_checks,
        "settings_modal_shortcut_verified": settings_opened,
        "chromium_js_heap_used_mb": js_heap_mb,
        "page_errors": page_errors,
        "console_errors": console_errors,
        "passed": (
            len(page_errors) == 0
            and len(console_errors) == 0
            and len(overflow_failures) == 0
            and light_theme_active
            and len(light_overflow_failures) == 0
            and settings_opened
            and blind_verified
            and blind_step_verified
            and blind_grade_verified
            and all_wave17_ok
        ),
    }

    os.makedirs(os.path.dirname(OUT_PATH) or ".", exist_ok=True)
    with open(OUT_PATH, "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
    print(json.dumps(report, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())

