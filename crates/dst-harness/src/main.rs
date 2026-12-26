use std::path::PathBuf;
use traddy_dst_harness::{
    run_bfs_model_checker, run_bug_injection_self_test, run_degenerate_stress, run_dst_chaos,
    FaultMode,
};

fn parse_arg_u64(args: &[String], flag: &str, default: u64) -> u64 {
    args.windows(2)
        .find(|w| w[0] == flag)
        .and_then(|w| w[1].parse::<u64>().ok())
        .unwrap_or(default)
}

fn parse_arg_str(args: &[String], flag: &str, default: &str) -> String {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .unwrap_or_else(|| default.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seeds = parse_arg_u64(&args, "--seeds", 10_000);
    let degenerate = parse_arg_u64(&args, "--degenerate", 1_000);
    let out_dir = PathBuf::from(parse_arg_str(&args, "--out-dir", "evidence"));
    let run_self_test = !args.iter().any(|a| a == "--no-self-test");
    let run_bfs = !args.iter().any(|a| a == "--no-bfs");

    std::fs::create_dir_all(&out_dir).expect("create evidence out_dir");

    // 1. Mandatory Bug-Injection Self-Test
    let self_test = if run_self_test {
        let rep = run_bug_injection_self_test();
        if !rep.all_faults_caught {
            eprintln!("FATAL: DST Bug-Injection Self-Test FAILED: {:?}", rep);
            std::process::exit(2);
        }
        Some(rep)
    } else {
        None
    };

    // 2. 10,000-seed Deterministic Simulation Testing (DST)
    let replay_dir = out_dir.join("dst_replays");
    let dst_report = run_dst_chaos(seeds, FaultMode::None, Some(&replay_dir));

    let dst_bundle = serde_json::json!({
        "dst_chaos": dst_report,
        "bug_injection_self_test": self_test,
    });
    let dst_path = out_dir.join("dst_10k_report.json");
    std::fs::write(
        &dst_path,
        serde_json::to_string_pretty(&dst_bundle).expect("serialize dst report") + "\n",
    )
    .expect("write dst_10k_report.json");

    // 3. 1,000-scenario Degenerate Market & Microstructure Stress Suite
    let stress_report = run_degenerate_stress(degenerate);
    let stress_path = out_dir.join("degenerate_1k_report.json");
    std::fs::write(
        &stress_path,
        serde_json::to_string_pretty(&stress_report).expect("serialize stress report") + "\n",
    )
    .expect("write degenerate_1k_report.json");

    // 4. Exhaustive Rust BFS State-Space Verifier
    let bfs_ok = if run_bfs {
        let bfs_report = run_bfs_model_checker();
        let bfs_path = out_dir.join("bfs_model_checker.json");
        std::fs::write(
            &bfs_path,
            serde_json::to_string_pretty(&bfs_report).expect("serialize bfs report") + "\n",
        )
        .expect("write bfs_model_checker.json");
        println!(
            "BFS Model Checker: status={} distinct_states={} transitions={}",
            if bfs_report.all_passed { "PASSED" } else { "FAILED" },
            bfs_report.total_distinct_states,
            bfs_report.total_transitions_checked
        );
        bfs_report.all_passed
    } else {
        true
    };

    println!(
        "DST Chaos: status={} seeds={}/{} ops={} wal_reopens={} elapsed_ms={} ({:.1} seeds/s)",
        dst_report.status,
        dst_report.seeds_passed,
        dst_report.seeds_requested,
        dst_report.total_operations_executed,
        dst_report.wal_crash_reopen_cycles,
        dst_report.elapsed_ms,
        dst_report.throughput_seeds_per_sec,
    );
    println!(
        "Degenerate Stress: status={} scenarios={}/{} elapsed_ms={}",
        stress_report.status,
        stress_report.scenarios_passed,
        stress_report.scenarios_requested,
        stress_report.elapsed_ms,
    );

    if dst_report.status != "PASSED" || stress_report.status != "PASSED" || !bfs_ok {
        std::process::exit(1);
    }
}
