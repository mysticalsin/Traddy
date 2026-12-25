//! Native macOS Tauri v2 + Metal/wgpu Workstation Shell Bridge.
//!
//! Provides typed IPC metadata, macOS Keychain storage policy contract, and hardware-adaptive
//! refresh configuration (60 Hz / 120 Hz ProMotion / 240 Hz external display).
//! On Linux engineering VMs, this crate compiles cleanly without Apple AppKit/WebKit frameworks;
//! on macOS, `src-tauri/tauri.conf.json` bundles `apps/workstation/dist` directly with the Rust supervisor.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopShellCapabilities {
    pub shell_framework: String,
    pub gpu_backend_target: String,
    pub target_fps_max: u32,
    pub adaptive_refresh_hz: Vec<u32>,
    pub keychain_backend: String,
    pub host_os: String,
    pub native_metal_verified_on_this_host: bool,
    pub build_instructions_macos: String,
}

pub fn desktop_capabilities() -> DesktopShellCapabilities {
    let is_macos = cfg!(target_os = "macos");
    DesktopShellCapabilities {
        shell_framework: "Tauri v2 (Lightweight Native macOS Shell)".into(),
        gpu_backend_target: if is_macos {
            "wgpu -> Apple Metal".into()
        } else {
            "wgpu -> Vulkan/WebGL (Linux devbox; Metal target on macOS)".into()
        },
        target_fps_max: 240,
        adaptive_refresh_hz: vec![60, 120, 144, 240],
        keychain_backend: "macOS Keychain (never stored in repo, logs, prompts, or Hindsight)".into(),
        host_os: std::env::consts::OS.into(),
        native_metal_verified_on_this_host: false,
        build_instructions_macos: "On Apple Silicon Mac: run ./preflight.sh, cd apps/workstation && pnpm install && pnpm build, then cargo tauri build --target aarch64-apple-darwin".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_honest_metal_verification_status() {
        let caps = desktop_capabilities();
        assert_eq!(caps.target_fps_max, 240);
        if cfg!(not(target_os = "macos")) {
            assert!(!caps.native_metal_verified_on_this_host);
        }
    }
}
