use std::fs;
use traddy_render_bench::run_v8_benchmark_suite;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out_path: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--out" {
            if let Some(p) = args.get(i + 1) {
                out_path = Some(p.clone());
                i += 2;
                continue;
            }
        } else if !args[i].starts_with('-') && out_path.is_none() {
            out_path = Some(args[i].clone());
        }
        i += 1;
    }

    let report = run_v8_benchmark_suite(100_000, 120);
    let json = serde_json::to_string_pretty(&report).expect("serialize benchmark report");
    println!("{json}");
    if let Some(path) = out_path {
        fs::write(&path, &json).expect("write benchmark file");
        eprintln!("Saved V8 benchmark report to {path}");
    }
}
