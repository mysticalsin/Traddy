# Architecture

Traddy is one application core with two hosts. The core is Rust and does everything: market data, waves,
strategies, simulated orders, risk, research, journal, memory. A host gives it storage, the time and, where
possible, a few extras. The interface is a React app that only asks questions and shows answers.

```mermaid
flowchart LR
  subgraph page[Interface, React]
    UI[Thirteen workspaces] --> API[Typed client]
  end
  API -- "HTTP on 127.0.0.1" --> SRV
  API -- "messages to a worker" --> WEB
  subgraph hosts[Two hosts, one core]
    SRV["Local server (traddy serve)<br/>SQLite, live file, alerts, model programs"]
    WEB["In-page engine (WebAssembly)<br/>IndexedDB"]
  end
  SRV --> CORE
  WEB --> CORE
  TOOLS["Agent tools (traddy mcp)<br/>read and suggest only"] --> SRV
  subgraph CORE[Application core]
    RPC[Method table<br/>who may call what] --> DESK[Paper desk]
    RPC --> LAB[Research lab]
    RPC --> BOOK[Journal, library, memory]
    DESK --> ENGINE
    LAB --> ENGINE
    subgraph ENGINE[Deterministic engine]
      MKT[Bars] --> SIG[Waves and evidence] --> STR[Strategy] --> GATE[Risk gate] --> BRK[Paper broker]
    end
  end
```

## Crates

| Crate | Does | Must never |
|---|---|---|
| `domain` | Shared types, time zones, instruments, integer money, hashing, seeded random numbers | Hold behaviour that belongs to one feature |
| `market` | Import, quality, resampling, synthetic markets, calendars | Return a bar that had not closed |
| `signals` | Swings, levels, the wave state machine, evidence, market state | Use a later bar, or give an order |
| `strategy` | Rules as data, their evaluation, plain-language reading, Pine export | Fire inside an open bar |
| `broker` | Simulated orders, fills, positions, reconciliation | Fill at a price the bar did not offer |
| `risk` | The gate, position size, circuit breaker, firm rules | Pass when a limit is missing |
| `stats` | Statistics with intervals and stated assumptions | Report a figure without its sample size |
| `research` | Experiments, walk-forward, sweeps, baselines, promotion checks | Show a number from a sealed holdout |
| `news` | Calendar with revisions, release impact, stated beliefs | Know a figure before it was published |
| `journal` | Reports, statement import, coach, blind drills | Reveal an answer before it is given |
| `knowledge` | Documents, rule cards, memory, graph | Return an outcome that was not known yet |
| `swarm` | Eight reviewers and a judge | Overrule the gate |
| `app` | The method table, transactions, audit log, desk sessions | Read a clock, a file or the network |
| `server` | HTTP, SQLite, live file, alerts, agent tools, model programs | Listen beyond this computer |
| `wasm` | The same core inside a page | Differ from the server in any answer |

## Decisions that shape the code

**One method table.** `crates/app/src/rpc.rs` lists every method with its parameters, its result and who may
call it. TypeScript types are generated from it, so the interface cannot drift from the engine.

**A session is its log.** A paper session stores the data it runs on, its settings and every action taken.
Everything else is recomputed. That gives crash recovery, going back in time and a proof that a replay equals
the original, all from one mechanism.

**Integers for money and price.** Prices are whole ticks inside the engine and money is millionths of a currency
unit. Rounding always goes against the trader.

**Time is a parameter.** The core is told what time it is. Tests can stand anywhere in history, and a replay
cannot peek.

**The gate is code.** Reviewers, strategies and language models can argue. Only `risk` decides, and it refuses
when something is missing.

**Everything written together.** Each request is one transaction. When it fails nothing is kept, including in
memory.

## One bar, start to finish

```mermaid
sequenceDiagram
  participant D as Desk
  participant S as Signals
  participant B as Broker
  participant R as Reviewers
  participant G as Risk gate
  D->>B: This bar closed. Which earlier orders filled?
  D->>S: This bar closed. What changed?
  S-->>D: Wave state, evidence, perhaps a plan
  D->>R: Here are the facts known now
  R-->>D: Verdict and strongest dissent
  D->>G: May this order exist?
  G-->>D: Every check with its reason
  D-->>D: Proposal waits for the trader, or is blocked in words
```

An approved proposal goes through the gate again. Its order can fill from the next bar on.

## Where data lives

| Host | Place | Backup |
|---|---|---|
| Local server | `traddy.db` in the data folder, SQLite with write-ahead logging | Preferences, or `traddy call system.backup` |
| Browser | IndexedDB of that browser | Preferences |

Nothing leaves the computer. The one exception is advice from a command-line model, which is off until the
trader switches a specific program on, and which receives market facts only.
