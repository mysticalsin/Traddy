# Reuse decisions

Checked on 2026-12-25, and compared with the finished code a day later. `REPO_SCORECARD.csv` holds 102 candidates: 97 scored, 1 vetoed without a score (TradeNote) and 4 not evaluated. `THIRD_PARTY.md` lists what is installed.

## How to read the scores

Versions, dates and licences were fetched that day from npm, PyPI, crates.io and NuGet. Where the metadata had no clear licence, the LICENSE file in the published archive was read.

The scores are judgement, not measurement. Each criterion is 0 to 10, weighted fit 30, correctness 25, maintenance and security 20, integration effort 15, performance 10, for a total out of 100. No candidate was installed, run or benchmarked for this study, so the correctness and performance scores rest on general knowledge of each project, its design and its language. A licence conflict is a veto whatever the total. A blank score means a required fact could not be verified.

The security check was limited. The npm and PyPI advisory data for the listed versions was read: only chromadb had entries. The OSV database was not reachable and Rust advisories were not checked. Run `cargo audit` before a release. Commits were not pinned, because repositories were not cloned.

## What Traddy uses

The Rust standard library comes first. A package comes in only when our own version would be longer or less safe.

| Part | Choice | Why | Runner-up |
|---|---|---|---|
| Shared types | serde, serde_json; ts-rs in tests only | One definition in Rust, with the TypeScript generated from it | Types written by hand twice |
| Storage | rusqlite, which brings SQLite | One local file, transactions, no server. Searching text is our own code | sqlx; duckdb for very large imports |
| Local server | axum, tokio | Small, well maintained, made to work together | A hand-written HTTP server |
| Maths | libm | Logarithms and powers that give the same bits on every computer. Added after the study, so it has no score | The computer's own maths library, whose last digit differs |
| Interface | React, Vite, TypeScript | The team's chosen stack, current releases, small runtime dependency set | None considered |
| Charts | lightweight-charts | Candles, panes and custom overlays with one small dependency | klinecharts |
| Icons, type | Phosphor icons, Archivo | One icon family, one bundled variable font, no font service at run time | None considered |
| Tests | vitest; Playwright, installed by whoever runs the browser checks | Development only | None considered |

sha2 was chosen in the study for hashing and is not used. SHA-256 is about a hundred lines in `crates/domain/src/hash.rs`, checked against the published examples.

The simulator, wave rules, risk checks and replay are Traddy's own code. They must run bar by bar, refuse to act when a fact is missing, and contain no order path. The nearest candidates, nautilus_trader and barter, are much larger frameworks; both are worth reading for design.

## What was rejected

**Licence.** The repository is public and no licence has been chosen for it, so all rights are reserved. A GPL or AGPL package would make that choice for us. Such packages are therefore vetoed: backtrader, backtesting, freqtrade, lumibot, octobot, fastquant, beancount and TradeNote. The LGPL nautilus-backtest crate is vetoed because it would be linked into the binary. vectorbt and lib-pybroker add a Commons Clause, which restricts selling and is not open source. Highcharts is proprietary.

**A Python runtime.** Most trading and quantitative libraries need Python and many packages. That is a heavy install for a local desktop tool and puts decisions in a second language. empyrical-reloaded, TA-Lib and statsmodels remain useful outside the app to check our formulas.

**Real order paths.** ccxt, hummingbot and similar packages exist to reach exchanges. Desktop input libraries such as enigo could click a broker's button. Both conflict with the paper-only rule.

**Lookahead.** smartmoneyconcepts is the closest match in subject. In version 0.0.27 its swing and fair value gap functions use future bars (`shift(-n)`) and store the result on the earlier bar. Used directly in a backtest, that gives knowledge the trader did not have.

**Servers and agent frameworks.** Temporal, Prefect, Dagster and LangGraph solve distributed or model-driven work, not a fixed sequence on one machine.

## Hover

Upstream: `github.com/promptadvisers/hover`. Status: not integrated.

Seen through web search results only: the repository exists; it describes itself as a floating voice and desktop controller for macOS and Windows with a native Rust safety gate; its readme says MIT; release 0.9.11 exists; the Windows build is experimental and unsigned. Results disagreed on whether the Mac build is signed; the one quoting the 0.9.11 release page says it is.

Not verified: the source, the licence file, the year of the release, dependencies, what the safety gate enforces, what leaves the machine, and whether other programs can call it. Hover was not installed or run. The npm package called `hover` is an unrelated 2016 project and must not be installed by mistake.

A program that can control the desktop can also reach a broker window. Any future link should be one-way and read-only, and needs a source review first.

## Hindsight

Upstream: `github.com/vectorize-io/hindsight`; the npm metadata names `github.com/hindsightai/hindsight`. Status: not integrated, no connector shipped.

Verified from the published 1.4.1 packages of 2026-12-22, by reading files without running them:

- The licence file is MIT. The readme on PyPI says Apache 2.0, so the two disagree; both are permissive.
- It is a service, not a library: Python 3.11 or later with PostgreSQL and pgvector, and an embedded PostgreSQL by default.
- It listens on port 8888 on all network interfaces by default.
- The default language model provider is a hosted one. Embedding and reranking default to local models.
- With the provider set to `none`, retain stores plain chunks, observations are off and reflect returns HTTP 400.
- The admin command line includes backup, restore, and export and import of a memory bank.

Not verified: that it runs here, retrieval quality, speed, memory use, whether a restore works, and whether its time option excludes later memories.

Traddy has its own local store with the same three verbs: retain, recall and reflect. A Hindsight connector would need:

1. A service the user starts, bound to 127.0.0.1, with a local model or an explicit choice to send text to a hosted one.
2. An HTTP client for `POST /v1/default/banks/{bank_id}/memories`, `/memories/recall` and `/reflect`, and `GET /version` to refuse untested versions. Upstream publishes Python and TypeScript clients. The Rust crate `hindsight-client` 0.1.0 comes from a different author and is not a safe base.
3. The Traddy record id, source and timestamp sent with each item, so every recalled fact links back to the original.
4. A second as-of filter inside Traddy. `query_timestamp` anchors a query in time, but nothing seen proves that it hides later items. Replay must drop anything newer than the clock.
5. The local store kept as the source of truth, with Hindsight as an optional index that can be deleted and rebuilt. If it is down, Traddy uses the local store and says so.
