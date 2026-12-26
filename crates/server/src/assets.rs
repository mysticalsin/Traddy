//! The interface: built into the program, or read from the folder named by `TRADDY_UI_DIR`.
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/ui.rs"));

pub enum Assets {
    Inside,
    Folder(PathBuf),
}

pub struct Asset {
    pub bytes: Cow<'static, [u8]>,
    pub content_type: &'static str,
    pub cache: &'static str,
}

impl Assets {
    pub fn choose() -> Assets {
        match std::env::var_os("TRADDY_UI_DIR").filter(|v| !v.is_empty()) {
            Some(dir) => Assets::Folder(dir.into()),
            None => Assets::Inside,
        }
    }

    pub fn present(&self) -> bool {
        self.get("index.html").is_some()
    }

    /// `path` without the leading slash. Empty is the start page.
    pub fn get(&self, path: &str) -> Option<Asset> {
        let path = if path.is_empty() { "index.html" } else { path };
        let bytes = match self {
            Assets::Inside => Cow::Borrowed(FILES.iter().find(|(name, _)| *name == path)?.1),
            Assets::Folder(dir) => {
                // Only plain names, so nothing outside the folder can be reached.
                let clean = Path::new(path).components().all(|c| matches!(c, Component::Normal(_))) && !path.contains(['\\', ':', '\0']);
                Cow::Owned(clean.then(|| std::fs::read(dir.join(path)).ok())??)
            }
        };
        // File names under assets/ contain a hash of their content, so they never change.
        let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-store" };
        Some(Asset { bytes, content_type: content_type(path), cache })
    }
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Shown when there is no interface to show.
pub const HOW_TO_BUILD: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Traddy</title>\
<style>body{font:16px/1.5 system-ui,sans-serif;max-width:34rem;margin:15vh auto;padding:0 1rem;background:#fff;color:#111}\
@media(prefers-color-scheme:dark){body{background:#111;color:#eee}}</style>\
<h1>The interface is not built yet</h1>\
<p>The Traddy server is running, but this program was made without its pages.</p>\
<p>In the Traddy folder, run <code>scripts/start.sh</code>. It builds the pages, then the program, and opens them.</p>\
<p>To use pages built elsewhere, start the server with <code>TRADDY_UI_DIR</code> set to their folder.</p></html>";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;

    #[test]
    fn a_folder_serves_its_own_files_and_nothing_else() {
        let d = TempDir::new("assets");
        let ui = d.path().join("ui");
        std::fs::create_dir_all(ui.join("assets")).unwrap();
        std::fs::write(d.path().join("secret.txt"), "x").unwrap();
        std::fs::write(ui.join("index.html"), "<p>hi").unwrap();
        std::fs::write(ui.join("assets/engine-abc123.wasm"), "w").unwrap();
        let a = Assets::Folder(ui.clone());
        assert!(a.present());
        let page = a.get("").unwrap();
        assert_eq!((page.content_type, page.cache), ("text/html; charset=utf-8", "no-store"));
        let w = a.get("assets/engine-abc123.wasm").unwrap();
        assert_eq!(w.content_type, "application/wasm");
        assert!(w.cache.contains("immutable"));
        for bad in ["../secret.txt", "assets/../../secret.txt", "/etc/passwd", "assets", "missing.js", "a\\b", "./index.html"] {
            assert!(a.get(bad).is_none(), "{bad}");
        }
        assert!(!Assets::Folder(d.path().join("none")).present());
    }

    /// A pipe nobody writes to, or a device, would hold the reader for ever.
    #[cfg(unix)]
    #[test]
    fn a_path_that_leads_out_is_never_opened() {
        let d = TempDir::new("assets-pipe");
        let ui = d.path().join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(d.path().join("pipe")).status().unwrap().success());
        let (tell, hear) = std::sync::mpsc::channel();
        std::thread::spawn(move || tell.send(Assets::Folder(ui).get("../pipe").is_none()));
        assert_eq!(hear.recv_timeout(std::time::Duration::from_secs(5)), Ok(true));
    }
}
