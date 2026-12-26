# House rules for everyone building Traddy

1. **Paper only.** No code path sends, routes or prepares a real order at a broker. There is no "live order"
   type, endpoint or tool.
2. **Fail closed.** Missing limit, stale data, unknown policy, unapproved rule, unclear state: the answer is
   "Wait" or "Rejected", with the reason in words.
3. **No lookahead.** A decision at time T uses only bars that closed at or before T. A swing exists only once
   its confirming bars have closed. Tests prove it.
4. **Nothing invented.** Generated market data is labelled Synthetic everywhere it appears. No fake metrics,
   no filler rows, no "coming soon". If a thing cannot work, leave it out and say so in your report.
5. **This repository is public.** Never add private source material: no course text, no private links, no
   personal names, no account details. No AI model names in code, comments or docs.
6. **Own your files.** Edit only the paths your task names. The shared types in `crates/domain` are frozen:
   if you truly need a new field, add an optional one at the end of the struct with `#[serde(default)]`, and
   say so in your report.
7. **Small and plain.** The least code that fully solves it. No speculative options. Comments explain why.
8. **Deterministic.** Core crates never read a clock, a random source, the network or a file. Time comes in
   as `now_ms`; randomness comes from a seeded generator.
9. **Tested.** Every rule in your task has a test that fails when the rule is broken.
