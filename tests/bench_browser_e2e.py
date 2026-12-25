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
            ("7", "Replay & Coach"),
            ("8", "TradeZella Journal"),
            ("9", "Funded Accounts"),
            ("0", "Library & Provenance"),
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

        # 5. Blind Guided Practice masked chart & AI Coach grading E2E verification
        blind_verified = False
        blind_grade_verified = False
        blind_btn = page.get_by_role("button", name="Guided Blind Practice")
        if blind_btn.count() > 0:
            blind_btn.first.click()
            page.wait_for_timeout(450)
            body_text = page.locator(".workspace-main").inner_text()
            blind_verified = "MASKED INDEX:" in body_text
            abstain_btn = page.get_by_role("button", name="Submit ABSTAIN (Wait)")
            if abstain_btn.count() > 0 and abstain_btn.first.is_enabled():
                abstain_btn.first.click()
                page.wait_for_timeout(450)
                graded_text = page.locator(".workspace-main").inner_text()
                blind_grade_verified = "AI COACH GRADE:" in graded_text

        # 6. Settings modal shortcut (,)
        page.keyboard.press(",")
        page.wait_for_timeout(200)
        settings_opened = page.locator('[aria-label="Workstation Settings"]').count() > 0
        page.keyboard.press("Escape")
        page.wait_for_timeout(100)

        # 7. Chromium JS Heap memory
        js_heap_mb = page.evaluate(
            "() => performance.memory ? +(performance.memory.usedJSHeapSize / (1024*1024)).toFixed(2) : null"
        )

        browser.close()

    report = {
        "experiment_id": "EXP-019",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "url": BASE_URL,
        "viewport": "1440x900",
        "browser_engine": "headless Google Chrome (Playwright sync_api)",
        "hardware_caveat": (
            "Measured in headless Linux Chromium (software Skia compositor at 60 Hz Chromium rAF cadence). "
            "Validates real DOM/Canvas2D interactive frame time, zero console/page errors, zero layout overflow, "
            "and replay responsiveness; 240 Hz display-to-glass requires Apple Silicon macOS with a 240 Hz ProMotion/external display."
        ),
        "cold_boot_to_kpis_ms": cold_boot_ms,
        "workspaces_tested": len(nav_results),
        "workspace_nav_ms": nav_results,
        "workspace_nav_p50_ms": pct([r["render_ms"] for r in nav_results], 50),
        "workspace_nav_p95_ms": pct([r["render_ms"] for r in nav_results], 95),
        "horizontal_overflow_count": len(overflow_failures),
        "horizontal_overflow_details": overflow_failures,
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
        "blind_guided_practice_grade_verified": blind_grade_verified,
        "settings_modal_shortcut_verified": settings_opened,
        "chromium_js_heap_used_mb": js_heap_mb,
        "page_errors": page_errors,
        "console_errors": console_errors,
        "passed": (
            len(page_errors) == 0
            and len(console_errors) == 0
            and len(overflow_failures) == 0
            and settings_opened
            and blind_verified
            and blind_grade_verified
        ),
    }

    os.makedirs(os.path.dirname(OUT_PATH) or ".", exist_ok=True)
    with open(OUT_PATH, "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
    print(json.dumps(report, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
