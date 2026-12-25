//! Standalone Persistent Ralph Loop + Karpathy Experiment Orchestrator CLI (`traddy-ralph`).
//!
//! Resumes state directly from the 14 Section 3 durable swarm memory files + SQLite WAL checkpoint,
//! runs bounded deterministic cross-asset validation iterations with anti-stagnation termination
//! (Protocol §12 & §15), persists findings to Hindsight & AuditLedger, and emits JSON evidence.

use traddy_supervisor::SupervisorEngine;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut root = ".".to_string();
    let mut data_dir: Option<String> = None;
    let mut max_iters: u32 = 1;
    let mut out_json: Option<String> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--root" if i + 1 < args.len() => {
                root = args[i + 1].clone();
                i += 2;
            }
            "--data-dir" if i + 1 < args.len() => {
                data_dir = Some(args[i + 1].clone());
                i += 2;
            }
            "--max-iters" if i + 1 < args.len() => {
                max_iters = args[i + 1].parse().unwrap_or(1).clamp(1, 10);
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out_json = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    let mut engine = SupervisorEngine::bootstrap_with_storage(&root, data_dir.as_deref())
        .expect("bootstrap Neon Swarm V8 supervisor for Ralph Loop");

    let mut executed = Vec::new();
    for _ in 0..max_iters {
        let rec = engine.run_ralph_iteration();
        let halted = !rec.meaningful_progress;
        executed.push(rec);
        if halted {
            break;
        }
    }

    let snap = engine.orchestrator_snapshot();
    let out = serde_json::to_string_pretty(&snap).expect("serialize orchestrator snapshot");
    if let Some(path) = out_json {
        std::fs::write(&path, &out).expect("write orchestrator snapshot JSON");
        eprintln!("Saved Ralph Loop snapshot to {path}");
    }
    println!("{out}");
}
