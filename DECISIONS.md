# Architectural & Engineering Decisions Log (`DECISIONS.md`)

- **ADR-001 (Rust-First Core, No Unnecessary Go Boundary):** Core market state, indicators, Wave FSM, RiskGate, PaperBroker, Hindsight local fallback, replay, and supervisor run in one 15-crate Rust Cargo workspace. Go is scoped strictly to external `NVIDIA/NOCA` controller binaries if deployed, avoiding serialization/FFI overhead on the hot path.
- **ADR-002 (Rattler Clarification):** Clarified "Rattle" as `conda/rattler` (BSD-3-Clause Rust package manager), not R's legacy Rattle GUI and not a Rust replacement.
- **ADR-003 (Public Repo Privacy Boundary):** Because `mysticalsin/Traddy` is public, zero raw copyrighted course documents, personal spreadsheets, `.tpl`/`.ex4` binaries, or secrets are committed; only immutable SHA-256 provenance manifests, sanitized rule metadata, and hex color profiles enter Git.
- **ADR-004 (Exact Decimal Arithmetic):** Replaced `Decimal::from_f64_retain` with exact `Decimal::new(cents, 2)` after browser QA caught 28-digit binary float tails.
- **ADR-005 (Mandatory Topstep V4 Override):** Topstep remote MCP order triggers and Live Funded API routing are hard-denied in both `crates/risk` and `services/cloudflare-mcp`.
- **ADR-006 (Independent Chart Colors):** Chart color profiles (`config/chart_profiles.json`) remain decoupled from the luxury `#101010`/`#FAFAFA` monochrome workstation shell.
