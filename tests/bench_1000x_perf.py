#!/usr/bin/env python3
"""
EXP-028: Full-Stack 1000x Speed, Smoothness & Contention Benchmark Harness.

Spawns an isolated release `traddy-supervisor` instance and empirically measures:
  1. Cold & warm HTTP endpoint latency (10 core + research + enterprise routes)
  2. Multi-request lock contention (/api/overview latency while /api/evolution + /api/backtest run)
  3. Wire transfer bytes (with Accept-Encoding: br, gzip) & /assets/* immutable Cache-Control
  4. Chromium Playwright Core Web Vitals (TTFB, FCP, CLS) & cold boot to hydrated KPIs
  5. All-13-workspace time-to-hydrated-content (zero loading/skeleton state remaining)
     on both 1st visit (post-idle warmup) and repeat visit
  6. 4-Quad multi-chart linked crosshair hover smoothness, WebGL2 draw p50/p95 HUD,
     and live sidebar-resize canvas reflow accuracy
"""

from __future__ import annotations

import concurrent.futures
import json
import math
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
PORT = int(os.environ.get("TRADDY_PERF_PORT", "18789"))
BASE_URL = f"http://127.0.0.1:{PORT}"


def pct(values: list[float], p: float) -> float:
    if not values:
        return 0.0
    s = sorted(values)
    idx = min(len(s) - 1, max(0, int(math.ceil((p / 100.0) * len(s))) - 1))
    return round(s[idx], 3)


def http_get_raw(path: str, accept_encoding: str = "br, gzip") -> tuple[int, int, dict[str, str], float]:
    t0 = time.perf_counter()
    req = urllib.request.Request(
        f"{BASE_URL}{path}",
        headers={"Accept-Encoding": accept_encoding},
    )
    with urllib.request.urlopen(req, timeout=15) as resp:
        body = resp.read()
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        headers = {k.lower(): v for k, v in resp.headers.items()}
        return resp.status, len(body), headers, elapsed_ms


def wait_for_server(timeout_s: float = 15.0) -> None:
    deadline = time.perf_counter() + timeout_s
    while time.perf_counter() < deadline:
        try:
            st, _, _, _ = http_get_raw("/api/livez")
            if st == 200:
                return
        except Exception:
            time.sleep(0.08)
    raise RuntimeError(f"Supervisor did not become ready on {BASE_URL}")


def measure_endpoints() -> dict:
    routes = [
        "/api/livez",
        "/api/overview?symbol=XAUUSD",
        "/api/market?symbol=XAUUSD&tf=M5",
        "/api/backtest?symbol=XAUUSD",
        "/api/evolution?symbol=XAUUSD",
        "/api/coach/report?symbol=XAUUSD",
        "/api/swarm/calibration",
        "/api/news?symbol=XAUUSD",
        "/api/memory",
        "/api/v1/telemetry/traces?limit=120",
    ]
    results = {}
    total_wire_bytes = 0
    compressed_routes = 0
    for r in routes:
        _, wire_b, hdrs, cold_ms = http_get_raw(r)
        warm_samples = []
        for _ in range(8):
            _, wb, _, ms = http_get_raw(r)
            warm_samples.append(ms)
        enc = hdrs.get("content-encoding", "identity")
        if enc in ("br", "gzip", "zstd"):
            compressed_routes += 1
        total_wire_bytes += wire_b
        results[r] = {
            "cold_ms": round(cold_ms, 3),
            "warm_p50_ms": pct(warm_samples, 50),
            "warm_p95_ms": pct(warm_samples, 95),
            "wire_bytes": wire_b,
            "content_encoding": enc,
        }
    return {
        "routes": results,
        "api_sample_total_wire_bytes": total_wire_bytes,
        "compressed_routes_count": compressed_routes,
    }


def measure_contention() -> dict:
    """Measures /api/overview latency while heavy /api/evolution and /api/backtest run concurrently."""
    overview_latencies: list[float] = []

    def heavy_worker(path: str) -> float:
        _, _, _, ms = http_get_raw(path)
        return ms

    def probe_overview() -> None:
        for _ in range(16):
            _, _, _, ms = http_get_raw("/api/overview?symbol=XAUUSD")
            overview_latencies.append(ms)
            time.sleep(0.005)

    with concurrent.futures.ThreadPoolExecutor(max_workers=5) as pool:
        f_evo1 = pool.submit(heavy_worker, "/api/evolution?symbol=MNQ")
        f_evo2 = pool.submit(heavy_worker, "/api/evolution?symbol=US30")
        f_bt = pool.submit(heavy_worker, "/api/backtest?symbol=USDJPY")
        f_probe = pool.submit(probe_overview)
        f_probe.result()
        evo_ms = max(f_evo1.result(), f_evo2.result(), f_bt.result())

    return {
        "concurrent_heavy_max_ms": round(evo_ms, 3),
        "overview_under_contention_p50_ms": pct(overview_latencies, 50),
        "overview_under_contention_p95_ms": pct(overview_latencies, 95),
        "overview_under_contention_max_ms": round(max(overview_latencies), 3) if overview_latencies else 0.0,
    }


def measure_browser() -> dict:
    page_errors: list[str] = []
    console_errors: list[str] = []
    asset_requests: list[dict] = []

    with sync_playwright() as p:
        executable = "/usr/bin/google-chrome" if os.path.exists("/usr/bin/google-chrome") else None
        launch_kwargs = {
            "headless": True,
            "args": ["--no-sandbox", "--disable-dev-shm-usage", "--enable-precise-memory-info"],
        }
        if executable:
            launch_kwargs["executable_path"] = executable

        browser = p.chromium.launch(**launch_kwargs)
        context = browser.new_context(viewport={"width": 1440, "height": 900})
        page = context.new_page()
        page.on("pageerror", lambda err: page_errors.append(str(err)))
        page.on("console", lambda msg: console_errors.append(msg.text) if msg.type == "error" else None)

        def on_response(resp):
            try:
                url = resp.url
                if "/assets/" in url:
                    hdrs = resp.headers
                    asset_requests.append({
                        "file": url.split("/assets/")[-1],
                        "status": resp.status,
                        "content_encoding": hdrs.get("content-encoding", "identity"),
                        "cache_control": hdrs.get("cache-control", ""),
                    })
            except Exception:
                pass

        page.on("response", on_response)

        # Install CLS observer before navigation
        page.add_init_script(
            """
            window.__clsTotal = 0;
            try {
              new PerformanceObserver((list) => {
                for (const entry of list.getEntries()) {
                  if (!entry.hadRecentInput) window.__clsTotal += entry.value;
                }
              }).observe({ type: 'layout-shift', buffered: true });
            } catch (_) {}
            """
        )

        t0 = time.perf_counter()
        page.goto(BASE_URL, wait_until="domcontentloaded", timeout=30000)
        page.wait_for_selector(".workspace-main .panel", timeout=15000)
        cold_boot_hydrated_ms = round((time.perf_counter() - t0) * 1000.0, 2)

        # Give idle warmup (if present) 650ms to settle as a real user glances at Command Center
        page.wait_for_timeout(650)

        vitals = page.evaluate(
            """() => {
              const nav = performance.getEntriesByType('navigation')[0];
              const fcp = performance.getEntriesByName('first-contentful-paint')[0];
              const res = performance.getEntriesByType('resource');
              let jsEncoded = 0, jsDecoded = 0, totalEncoded = 0;
              for (const r of res) {
                totalEncoded += (r.encodedBodySize || 0);
                if (r.name.includes('/assets/') && r.name.endsWith('.js')) {
                  jsEncoded += (r.encodedBodySize || 0);
                  jsDecoded += (r.decodedBodySize || 0);
                }
              }
              return {
                ttfb_ms: nav ? +(nav.responseStart - nav.requestStart).toFixed(2) : null,
                fcp_ms: fcp ? +fcp.startTime.toFixed(2) : null,
                cls: +(window.__clsTotal || 0).toFixed(5),
                initial_js_encoded_bytes: jsEncoded,
                initial_js_decoded_bytes: jsDecoded,
                total_encoded_bytes: totalEncoded,
                js_chunks_loaded_on_boot: res.filter(r => r.name.includes('/assets/') && r.name.endsWith('.js')).length,
              };
            }"""
        )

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
            ("g", "Enterprise Governance & Ops"),
            ("-", "Swarm & Adversarial"),
            ("=", "Hindsight Memory"),
        ]

        def sweep_hydrated() -> tuple[list[dict], int]:
            rows = []
            skeleton_flashes = 0
            for key, name in shortcuts:
                t_nav = time.perf_counter()
                page.keyboard.press(key)
                # Wait one rAF, check if loading/skeleton flashed, then wait until hydrated content ready
                saw_loading = page.evaluate(
                    """() => new Promise(resolve => {
                      requestAnimationFrame(() => {
                        const main = document.querySelector('.workspace-main');
                        const loading = !main || main.querySelectorAll('.skeleton-block, [data-status-kind="loading"]').length > 0
                          || main.innerText.includes('Running Parallel Rust Ablation')
                          || main.innerText.includes('Loading ');
                        resolve(loading);
                      });
                    })"""
                )
                if saw_loading:
                    skeleton_flashes += 1
                page.wait_for_function(
                    """() => {
                      const main = document.querySelector('.workspace-main');
                      if (!main) return false;
                      if (main.querySelectorAll('.skeleton-block').length > 0) return false;
                      const t = main.innerText;
                      if (t.includes('Running Parallel Rust Ablation')) return false;
                      return main.querySelectorAll('.panel').length > 0;
                    }""",
                    timeout=10000,
                )
                hydrated_ms = round((time.perf_counter() - t_nav) * 1000.0, 2)
                rows.append({"key": key, "workspace": name, "hydrated_ms": hydrated_ms, "saw_loading_flash": saw_loading})
            return rows, skeleton_flashes

        first_pass, first_pass_flashes = sweep_hydrated()
        second_pass, second_pass_flashes = sweep_hydrated()

        # 4-Quad multi-chart linked hover smoothness & sidebar resize reflow check
        page.keyboard.press("2")
        page.wait_for_selector("canvas", timeout=10000)
        quad_btn = page.get_by_role("button", name="4-Quad")
        if quad_btn.count() > 0:
            quad_btn.first.click()
            page.wait_for_timeout(250)

        canvas = page.locator("canvas").first
        box = canvas.bounding_box()
        assert box is not None
        hover_latencies = []
        for step in range(30):
            t_h = time.perf_counter()
            page.mouse.move(box["x"] + 40 + step * 7, box["y"] + box["height"] * 0.5)
            page.evaluate("() => new Promise(r => requestAnimationFrame(r))")
            hover_latencies.append(round((time.perf_counter() - t_h) * 1000.0, 2))

        huds = [
            page.locator(".canvas-draw-hud").nth(i).inner_text().strip()
            for i in range(min(4, page.locator(".canvas-draw-hud").count()))
        ]

        # Test sidebar splitter resize -> check if chart canvas backing width matches clientWidth * dpr
        splitter = page.locator(".sidebar-resizer, [role='separator']").first
        resize_reflow_exact = None
        if splitter.count() > 0:
            sbox = splitter.bounding_box()
            if sbox:
                page.mouse.move(sbox["x"] + 2, sbox["y"] + 120)
                page.mouse.down()
                page.mouse.move(sbox["x"] + 62, sbox["y"] + 120)
                page.mouse.up()
                page.wait_for_timeout(120)
                resize_reflow_exact = page.evaluate(
                    """() => {
                      const c = document.querySelector('.chart-stage canvas:nth-of-type(2)') || document.querySelector('canvas');
                      if (!c) return false;
                      const dpr = Math.min(window.devicePixelRatio || 1, 2);
                      return Math.abs(c.width - Math.floor(c.clientWidth * dpr)) <= 2;
                    }"""
                )

        immutable_assets = sum(1 for a in asset_requests if "immutable" in a["cache_control"])
        compressed_assets = sum(1 for a in asset_requests if a["content_encoding"] in ("br", "gzip", "zstd"))

        browser.close()

    return {
        "cold_boot_hydrated_ms": cold_boot_hydrated_ms,
        "vitals": vitals,
        "asset_requests_count": len(asset_requests),
        "immutable_cached_assets_count": immutable_assets,
        "compressed_assets_count": compressed_assets,
        "first_pass_hydrated_p50_ms": pct([r["hydrated_ms"] for r in first_pass], 50),
        "first_pass_hydrated_p95_ms": pct([r["hydrated_ms"] for r in first_pass], 95),
        "first_pass_loading_flashes": first_pass_flashes,
        "first_pass_details": first_pass,
        "second_pass_hydrated_p50_ms": pct([r["hydrated_ms"] for r in second_pass], 50),
        "second_pass_hydrated_p95_ms": pct([r["hydrated_ms"] for r in second_pass], 95),
        "second_pass_loading_flashes": second_pass_flashes,
        "quad_linked_hover_p50_ms": pct(hover_latencies, 50),
        "quad_linked_hover_p95_ms": pct(hover_latencies, 95),
        "quad_canvas_huds": huds,
        "sidebar_resize_canvas_reflow_exact": resize_reflow_exact,
        "page_errors": page_errors,
        "console_errors": console_errors,
    }


def main() -> int:
    out_path = sys.argv[1] if len(sys.argv) > 1 else "evidence/perf_1000x_snapshot.json"
    tmp_dir = tempfile.mkdtemp(prefix="traddy_perf_bench_")
    env = os.environ.copy()
    env["TRADDY_ROOT"] = str(ROOT)
    env["TRADDY_DATA_DIR"] = tmp_dir
    env["TRADDY_PORT"] = str(PORT)
    env["TRADDY_BIND_ADDR"] = f"127.0.0.1:{PORT}"

    proc = subprocess.Popen(
        [str(ROOT / "target" / "release" / "traddy-supervisor")],
        cwd=str(ROOT),
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        wait_for_server()
        ep = measure_endpoints()
        cont = measure_contention()
        br = measure_browser()
        report = {
            "timestamp_utc": datetime.now(timezone.utc).isoformat(),
            "endpoints": ep,
            "contention": cont,
            "browser": br,
        }
        Path(out_path).parent.mkdir(parents=True, exist_ok=True)
        Path(out_path).write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
        return 0 if not br["page_errors"] and not br["console_errors"] else 1
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
