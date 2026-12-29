//! Native macOS Tauri v2 Entrypoint for Vesper (Trading Intelligence Workstation).
//!
//! Spawns the in-process paper-only `traddy-supervisor` Rust core on `127.0.0.1:8787`
//! via `traddy_supervisor::serve_loopback_with_notify`, automatically resolving bundled macOS
//! `.app` resources (`app.path().resource_dir()`) and persistent SQLite WAL storage under
//! `~/Library/Application Support/com.vesper.workstation/wal`.
//!
//! Startup & lifecycle invariants:
//! - Loopback listener bind + engine bootstrap + `GET /api/health` identity check complete
//!   BEFORE the `"main"` WebView window is created (zero cold-boot WebView/WebSocket race).
//! - If `127.0.0.1:8787` is occupied by a non-Vesper process, fails closed with a diagnostic
//!   boot banner and log file (`vesper-boot.log`) rather than talking to a foreign server.
//! - On `RunEvent::Exit`, invokes `LoopbackShutdownHandle::shutdown_and_checkpoint()` to
//!   truncate/checkpoint all SQLite WAL files cleanly.
//!
//! SAFETY: `allow_automated_live_submission` is permanently `false` at compile/boot time.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc;
use std::time::Duration;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use traddy_desktop::{desktop_capabilities, DesktopShellCapabilities};
use traddy_supervisor::LoopbackShutdownHandle;

const VESPER_LOOPBACK_PORT: u16 = 8787;

#[tauri::command]
fn get_desktop_capabilities() -> DesktopShellCapabilities {
    desktop_capabilities()
}

fn append_boot_log(data_dir: &str, line: &str) {
    let path = std::path::Path::new(data_dir).join("vesper-boot.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Probes `GET /api/health` over raw loopback TCP and verifies the responder is a genuine
/// Vesper/Traddy paper-only supervisor (`HTTP 200` + `HEALTHY_PAPER_ONLY`).
fn probe_vesper_health(port: u16) -> Result<(), String> {
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| format!("invalid loopback addr: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("connect 127.0.0.1:{port} failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(
            b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAccept-Encoding: identity\r\n\r\n",
        )
        .map_err(|e| format!("write health probe failed: {e}"))?;
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    if text.contains("200 OK") && text.contains("HEALTHY_PAPER_ONLY") {
        Ok(())
    } else {
        let first_line = text.lines().next().unwrap_or("<empty response>");
        Err(format!(
            "port {port} did not respond as Vesper paper-only supervisor ({first_line})"
        ))
    }
}

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let root = std::env::var("TRADDY_ROOT")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    app.path()
                        .resource_dir()
                        .ok()
                        .map(|p| p.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| ".".to_string());

            let data_dir = std::env::var("TRADDY_DATA_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    app.path()
                        .app_data_dir()
                        .ok()
                        .map(|p| p.join("wal").to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| {
                    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
                    format!("{home}/.vesper_private/live_wal_data")
                });

            let _ = std::fs::create_dir_all(&data_dir);

            // Fixed loopback port matching `tauri.conf.json` CSP & `resolveSupervisorEndpoints`.
            let port = VESPER_LOOPBACK_PORT;
            let (ready_tx, ready_rx) =
                mpsc::channel::<Result<LoopbackShutdownHandle, String>>();

            let thread_root = root.clone();
            let thread_data = data_dir.clone();
            std::thread::spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("TOKIO_INIT_FAILED: {e}")));
                        return;
                    }
                };
                rt.block_on(async {
                    if let Err(err) = traddy_supervisor::serve_loopback_with_notify(
                        &thread_root,
                        Some(&thread_data),
                        port,
                        Some(ready_tx),
                    )
                    .await
                    {
                        append_boot_log(&thread_data, &format!("supervisor stopped: {err}"));
                        eprintln!("vesper embedded supervisor notice on 127.0.0.1:{port}: {err}");
                    }
                });
            });

            let mut boot_error: Option<String> = None;
            match ready_rx.recv_timeout(Duration::from_secs(20)) {
                Ok(Ok(handle)) => {
                    app.manage(handle);
                    // Confirm HTTP loop is actively serving before constructing WebView.
                    let mut verified = false;
                    for _ in 0..40 {
                        if probe_vesper_health(port).is_ok() {
                            verified = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    if verified {
                        append_boot_log(
                            &data_dir,
                            &format!("boot ok on 127.0.0.1:{port} (root={root})"),
                        );
                    } else {
                        let msg = format!(
                            "Vesper embedded supervisor bound 127.0.0.1:{port} but /api/health did not verify in time. Check {data_dir}/vesper-boot.log."
                        );
                        append_boot_log(&data_dir, &msg);
                        boot_error = Some(msg);
                    }
                }
                Ok(Err(err)) if err.starts_with("BIND_FAILED:") => {
                    if probe_vesper_health(port).is_ok() {
                        append_boot_log(
                            &data_dir,
                            &format!(
                                "attaching to already-running Vesper paper-only supervisor on 127.0.0.1:{port}"
                            ),
                        );
                    } else {
                        let msg = format!(
                            "Port 127.0.0.1:{port} is already occupied by a non-Vesper process ({err}). Close the conflicting process and relaunch Vesper. Details logged to {data_dir}/vesper-boot.log."
                        );
                        append_boot_log(&data_dir, &msg);
                        boot_error = Some(msg);
                    }
                }
                Ok(Err(err)) => {
                    let msg = format!(
                        "Vesper embedded supervisor failed to start: {err}. Details logged to {data_dir}/vesper-boot.log."
                    );
                    append_boot_log(&data_dir, &msg);
                    boot_error = Some(msg);
                }
                Err(_) => {
                    let msg = format!(
                        "Vesper embedded supervisor timed out during startup (>20s). Details logged to {data_dir}/vesper-boot.log."
                    );
                    append_boot_log(&data_dir, &msg);
                    boot_error = Some(msg);
                }
            }

            let mut builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("Vesper — Trading Intelligence Workstation (Paper-Only)")
                    .inner_size(1440.0, 900.0)
                    .min_inner_size(1024.0, 700.0)
                    .resizable(true)
                    .decorations(true)
                    .visible(true)
                    .focused(true);

            if let Some(ref err_msg) = boot_error {
                let encoded =
                    serde_json::to_string(err_msg).unwrap_or_else(|_| "\"Vesper boot error\"".into());
                builder = builder.initialization_script(format!(
                    "window.__VESPER_BOOT_ERROR__ = {encoded};"
                ));
            }

            let _window = builder.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_desktop_capabilities])
        .build(tauri::generate_context!())
        .expect("error while building Vesper native macOS application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(handle) = app_handle.try_state::<LoopbackShutdownHandle>() {
                handle.shutdown_and_checkpoint();
            }
        }
    });
}
