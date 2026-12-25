//! Native macOS Tauri v2 Entrypoint for Traddy — Neon Swarm V8 Ultimate Edition.
//!
//! Spawns the in-process paper-only `traddy-supervisor` Rust core on `127.0.0.1:8787`
//! via `traddy_supervisor::serve_loopback` using local SQLite WAL persistence in
//! `$HOME/.traddy_private/live_wal_data`, exposes read-only desktop capabilities via
//! Tauri IPC, and opens the monochrome workstation window.
//!
//! SAFETY: `allow_automated_live_submission` is permanently `false` at compile/boot time.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use traddy_desktop::{desktop_capabilities, DesktopShellCapabilities};

#[tauri::command]
fn get_desktop_capabilities() -> DesktopShellCapabilities {
    desktop_capabilities()
}

fn main() {
    // Spawn embedded loopback Rust Supervisor API on a dedicated Tokio thread so UI rendering
    // remains completely decoupled from market analysis, backtesting, and inference workloads.
    std::thread::spawn(|| {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("build Tokio runtime for embedded traddy-supervisor");
        rt.block_on(async {
            let root = std::env::var("TRADDY_ROOT").unwrap_or_else(|_| ".".into());
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            let data_dir = std::env::var("TRADDY_DATA_DIR")
                .unwrap_or_else(|_| format!("{home}/.traddy_private/live_wal_data"));
            let port: u16 = std::env::var("TRADDY_PORT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(8787);

            let _ = traddy_supervisor::serve_loopback(&root, Some(&data_dir), port).await;
        });
    });

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_desktop_capabilities])
        .run(tauri::generate_context!())
        .expect("error while running Traddy Neon Swarm V8 native application");
}
