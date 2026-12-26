# Threat model

What Traddy protects, from whom, and how. The right-hand column names where to look, so each claim can be checked.

## What is worth protecting

1. The trader's money. Traddy cannot reach a broker, so the risk is a wrong conclusion, not a wrong order.
2. The trader's private material: courses, notes, statements, results.
3. The integrity of evidence: a backtest, a replay or an audit entry must not be quietly wrong.

## Boundaries

```mermaid
flowchart LR
  W[Other websites] -. blocked .-> S
  T[Agent tools] -- "read, suggest" --> S[Local server on 127.0.0.1]
  M[Model programs] -- "advice as data" --> S
  F[Files: prices, statements, documents] -- "parsed as data" --> S
  A[TradingView alerts] -- "secret address" --> S
  P[Trader] -- "decides" --> S
  S --- D[(Local database)]
```

## Threats and answers

| Threat | Answer | Where |
|---|---|---|
| A code path sends a real order | None exists: no broker credentials, no order endpoint, no such tool | House rule 1; `rpc.rs` test |
| A website in another tab drives the local server | Listens on 127.0.0.1 only; checks Host and Origin; needs a header a foreign page cannot send; no cross-origin permission | `crates/server` |
| An agent approves trades, changes limits or releases the kill switch | Tools run as `Tool`; every deciding method is `Person` only | `rpc.rs` access column |
| Text in a document, a chart or a model's reply gives instructions | All such text is data. Nothing reads commands from it; documents that try are flagged | `knowledge`, `swarm` |
| A model program runs commands or sees private files | Off by default; empty working folder, minimal environment, no tools, time and output limits; gets market facts only; its advice cannot change a verdict | `crates/server`, `swarm::advice` |
| Credentials end up in storage | Imported text is scrubbed of keys, tokens and passwords first; no credential fields exist | `knowledge::library` |
| Hindsight makes results look better | Values are computed from closed bars only; tests cut the data short and compare; holdouts stay sealed | truncation tests |
| A duplicate click doubles a trade | Orders carry a key; the same key returns the first order | `broker`, desk tests |
| Stale prices look live | Age is checked before anything opens; words say how old the data is | risk gate |
| A crash loses or corrupts an order | One transaction per request; sessions rebuild from their log | store and restart tests |
| Someone edits the audit log | Each entry carries the hash of the one before; verification names the first broken one | `app/src/audit.rs` |
| Forged TradingView alerts | Secret address, rate and size limits, duplicates and late alerts refused; alerts can only reach the paper observation ledger | `forward.*` |
| A crafted file crashes the app | Parsers return errors by line; limits on size and rows; a panic is contained and the app reopens from storage | parser tests, server |

## Not covered

- Someone with access to the trader's computer account can read the database. It is protected by file
  permissions, not encrypted. Use the disk encryption built into the operating system.
- The audit log shows tampering, it does not prevent it: a person who rewrites the whole database can rewrite the
  whole chain.
- Traddy does not check that a price file is truthful, only that it is consistent.
