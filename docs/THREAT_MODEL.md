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
| A code path sends a real order | None exists: no broker credentials, no order endpoint, no such tool. The program opens no connection to the internet at all | House rule 1; `rpc.rs` test; `server/src/client.rs` is the only code that connects, to 127.0.0.1 |
| A website in another tab drives the local server | Listens on 127.0.0.1 only; checks Host and Origin; needs a header a foreign page cannot send; no cross-origin permission; cannot be framed; answers are never kept by a cache | `server/src/http.rs`, `server/tests/http.rs` |
| A tunnel set up for alerts opens the whole program | Requests that carry a tunnel's or proxy's headers reach the address for alerts and nothing else | `server/src/http.rs` |
| An agent approves trades, changes limits or releases the kill switch | There are ten tools. They run as `Tool`, and every deciding method is `Person` only. Notes from tools are dated now, marked as written by a tool and never become a rule by themselves | `rpc.rs` access column, `server/src/tools.rs` |
| Text in a document, a chart or a model's reply gives instructions | All such text is data. Nothing reads commands from it, and the question sent to a model says so. Library documents that try are flagged; notes, calendars and statements are not checked for it | `knowledge/src/instructions.rs`, `swarm/src/advice.rs` |
| Stored text runs as a script in the interface | Everything is drawn as text, never as HTML. Only http and https links can be opened. Screenshots must really be pictures. The page may load nothing from elsewhere | `ui/src`, content policy in `server/src/http.rs` |
| A model program runs commands, sees private files or decides something | Off until switched on; own empty folder, small environment, tools switched off where the program has a switch for it, 90 seconds and 64 KB at most; gets market facts only; its advice is stored beside the verdict and cannot change it | `server/src/programs.rs`, `server/src/run.rs`, `swarm/src/advice.rs` |
| Credentials end up in storage | Library documents, packs and notes from tools are scrubbed of keys, tokens and passwords first. What the trader types stays as typed | `knowledge/src/redact.rs`, `app/src/handlers/memory.rs` |
| The one secret Traddy has, the address for alerts, gets out | The server draws it at random. It lies in the database only: not in backups, the audit log, the program's output or any answer to a tool | `app/src/desk/forward.rs`, `app/src/backup.rs` |
| Hindsight makes results look better | Values are computed from closed bars only; tests cut the data short and compare; holdouts stay sealed | `the_future_cannot_move_the_past` and its like in `signals`, `strategy`, `research`, `swarm` |
| A duplicate click doubles a trade | Orders carry a key; the same key returns the first order | `broker`, `an_order_sent_twice_exists_once` |
| Stale prices look live | Age is checked before anything opens; words say how old the data is | `risk/src/gate.rs` |
| A crash loses or corrupts an order | One transaction per request; sessions rebuild from their log | `survives_kill_9_in_the_middle_of_writes`, `a_restart_in_the_middle_of_a_trade_changes_nothing` |
| Someone edits the audit log | Each entry carries the hash of the one before; verification names the first broken one | `app/src/audit.rs` |
| Forged TradingView alerts | Secret address; at most 60 a minute, 32 KB and 10 seconds each; the answer is the same for a right and a wrong secret; duplicates and late alerts refused; alerts can only reach the paper observation ledger | `server/src/http.rs`, `app/src/desk/forward.rs` |
| A crafted file crashes the app | Parsers return errors by line; limits on size and rows; a panic is contained and the app reopens from storage | parser tests, `server/src/host.rs` |

## Not covered

- Someone with access to the trader's computer account can read the database. It is protected by file
  permissions, not encrypted. Use the disk encryption built into the operating system.
- A backup is a readable file. It holds everything except the address for alerts, so keep it like the originals.
  Restoring one also brings back its settings, such as switched-on models, so restore only your own.
- A model program runs as the trader's own account. The empty folder and the small environment reduce what it sees,
  they do not lock it in. One of the four known programs has no switch that removes every tool, and a helper that
  detaches itself completely can outlive the time limit. Opening the list of models starts each program found once
  to ask for its version, also while it is switched off.
- The 60 alerts a minute are shared by all senders. Someone who knows the address of the tunnel but not the secret
  can use them up, and real alerts are then refused.
- A tunnel that adds no headers and passes on the local host name looks like the trader's own browser. Publish only
  the address for alerts.
- The audit log shows tampering, it does not prevent it: a person who rewrites the whole database can rewrite the
  whole chain.
- Traddy does not check that a price file is truthful, only that it is consistent.
