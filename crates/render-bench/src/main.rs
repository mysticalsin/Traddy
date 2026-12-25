use std::fs;
use traddy_render_bench::run_v8_benchmark_suite;

fn main() {
    let report = run_v8_benchmark_suite(100_000, 120);
    let json = serde_json::to_string_pretty(&report).expect("serialize benchmark report");
    println!("{json}");
    if let Some(out_path) = std::env::args().nth(1) {
        fs::write(&out_path, &json).expect("write benchmark file");
        eprintln!("Saved V8 benchmark report to {out_path}");
    }
}
