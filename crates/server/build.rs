//! Puts the built interface (`ui/dist`) inside the program, so one file is all a trader needs.
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets this")).join("../../ui/dist");
    let mut files = Vec::new();
    if root.join("index.html").is_file() {
        walk(&root, &root, &mut files);
    }
    files.sort();
    let rows: String = files.iter().map(|(name, path)| format!("    ({name:?}, include_bytes!({path:?})),\n")).collect();
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets this")).join("ui.rs");
    fs::write(out, format!("pub static FILES: &[(&str, &[u8])] = &[\n{rows}];\n")).expect("the build folder is writable");
    // A path that does not exist yet makes cargo look again on every build, which is what is wanted here: the
    // interface may appear later.
    println!("cargo::rerun-if-changed={}", root.display());
    println!("cargo::rerun-if-changed=build.rs");
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).expect("ui/dist is readable").flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, files);
        } else if let (Ok(name), Ok(full)) = (path.strip_prefix(root), path.canonicalize()) {
            files.push((name.to_string_lossy().replace('\\', "/"), full.to_string_lossy().into_owned()));
        }
    }
}
