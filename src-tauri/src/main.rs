//! Native macOS Tauri v2 Entrypoint for Vesper (Trading Intelligence Workstation).
//!
//! Spawns the in-process paper-only `traddy-supervisor` Rust core on `127.0.0.1:8787`
//! via `traddy_supervisor::serve_loopback`, automatically resolving bundled macOS `.app`
//! resources (`app.path().resource_dir()`) and persistent SQLite WAL storage under
//! `~/Library/Application Support/com.vesper.workstation/wal`, then displays the main
//! workstation window once loopback HTTP is ready.
//!
//! SAFETY: `allow_automated_live_submission` is permanently `false` at compile/boot time.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::time::Duration;
use tauri::Manager;
use traddy_desktop::{desktop_capabilities, DesktopShellCapabilities};

#[tauri::command]
fn get_desktop_capabilities() -> DesktopShellCapabilities {
    desktop_capabilities()
}

fn main() {
    tauri::Builder::default()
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

            let port: u16 = std::env::var("TRADDY_PORT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(8787);

            // Spawn embedded loopback Rust Supervisor API on a dedicated Tokio thread so
            // WebKit UI rendering stays decoupled from backtesting, risk, and inference work.
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("build Tokio runtime for embedded Vesper supervisor");
                rt.block_on(async {
                    if let Err(err) =
                        traddy_supervisor::serve_loopback(&root, Some(&data_dir), port).await
                    {
                        eprintln!("vesper embedded supervisor notice on 127.0.0.1:{port}: {err}");
                    }
                });
            });

            // Wait briefly for loopback listener readiness so the WebView boots cleanly with zero splash error.
            let addr = ("127.0.0.1", port);
            for _ in 0..50 {
                if TcpStream::connect(addr).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_desktop_capabilities])
        .run(tauri::generate_context!())
        .expect("error while running Vesper native macOS application");
}
