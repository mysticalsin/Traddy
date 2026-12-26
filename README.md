# Traddy

A trading workstation that helps you wait.

Traddy watches a market, says whether a genuine wave is in place, and lets you practise, test and review your
decisions with simulated money. Most of the time its answer is "Wait", and it always says why.

**It is paper only.** There is no connection to a broker, no order type for real money and no tool that could add
one. Traddy makes no promise of profit, and says so wherever a number could suggest otherwise.

## Start

You need a Mac or a Linux computer with [Rust](https://rustup.rs) 1.90 or newer, [Node.js](https://nodejs.org) 22 or
newer, and a C compiler (on a Mac `xcode-select --install`, on Debian or Ubuntu the package `build-essential`). The
script below looks for them, names what is missing, and installs none of them. Then:

```bash
git clone https://github.com/mysticalsin/Traddy.git
```

```bash
cd Traddy && scripts/start.sh
```

The first start fetches the libraries, compiles everything and takes several minutes. After that Traddy opens in your
browser at `http://127.0.0.1:4870` in about a second. Close it with Ctrl-C. Everything stays on your computer; the
terminal says in which folder. Preferences, "Data and backup" makes a copy of it.

## The first ten minutes

1. **Load sample markets** on the command center. They are generated and labelled "Synthetic" everywhere.
2. **Set your risk limits** in Preferences. Until you do, nothing can be ordered.
3. **Approve the six wave rules** in the Library. Each card explains its rule with a drawing. Until you
   approve them, Traddy observes and explains but proposes nothing. A seventh card, the mirror image, is for falling
   waves: without it only rising waves are proposed, and falling ones are shown as blocked.
4. **Start a paper session** and press space. Bars arrive one by one and the future stays hidden.
5. When a wave confirms, read the evidence for and against, then approve or reject the proposal. Waves are rare. A
   higher speed with "Pause on proposals" gets you to the next one.
6. Look at the trade in the **Journal**, and at your habits under **Coach**.

Your own data comes in as CSV files from MetaTrader 4 or 5, TradingView or any program that writes time, open,
high, low and close. Broker statements, economic calendars, documents and notes have their own importers.

## What is in it

| Place | What it does |
|---|---|
| Command center | One answer: is there anything to do right now? |
| Terminal | Chart, wave state, evidence, risk checks and paper orders |
| Market | Price data with a quality report, contract numbers to confirm, a live file |
| News | Calendar as it was known at the time, and what releases really did to price |
| Strategy | Rules in plain words, see where they fire and why, export to Pine for TradingView |
| Backtest | Experiments with costs, walk-forward, baselines and a sealed holdout |
| Replay | Sessions with the future hidden, and blind practice |
| Journal | Every trade, reports, playbooks and a coach that shows its evidence |
| Funded accounts | A firm's rules as you sign them, headroom, and how often you would pass |
| Library | Documents and rule cards. Nothing becomes a rule until you sign it |
| Swarm | Eight reviewers argue each setup. They cannot overrule the risk gate |
| Memory | What was seen, and when it became known |
| Preferences | Limits, costs, chart colours, models, audit log, backups |

## Three rules it never breaks

- **Nothing from the future.** Every value uses only bars that had closed. A replay can be proven: Traddy runs it
  again from its log and compares hashes.
- **Missing means no.** A missing limit, a stale price or an unknown firm policy blocks every new order, and a rule you
  have not approved blocks every proposal, with the reason in words. Closing a position is never blocked.
- **People decide.** Agents and language models can read and suggest. Only you can approve, change a limit or
  release the kill switch.

## The command line

The program is `target/release/traddy` in this folder. It works beside an open Traddy and also without one.

| Command | What it does |
|---|---|
| `target/release/traddy serve` | Starts Traddy. `scripts/start.sh` does this after building what changed |
| `target/release/traddy doctor` | Checks the installation and says what is wrong |
| `target/release/traddy call system.status` | Runs one method and prints the answer |
| `target/release/traddy call system.backup > backup.json` | Saves everything. `call system.restore - < backup.json` brings it back |
| `target/release/traddy bench` | Measures the engine on this computer |
| `target/release/traddy mcp` | Offers tools to an agent |

`--data DIR` uses another folder for the data, `--port N` another port, and `--help` lists the rest.

## Connect an agent

`traddy mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server with six tools that read and
four that suggest. None can trade. Preferences, "Agent tools" has the entry to copy, with the right path in it.

## What does not work, and what was not tested

**Not there**

- No broker, no real money, and no download of prices. Prices come from files. A file that another program keeps
  writing can be followed live.
- No login. Any program that runs under your account on this computer can use Traddy as if it were you.
- No encryption. The data folder and backups are readable files. Use the disk encryption of your system.
- No public holidays and early closes in the trading calendar. A quiet holiday looks like a hole in the data.
- The Pine export cannot carry wave states, reactions at levels or news. Each script lists what it leaves out, and
  one made from a pure wave strategy never signals.
- One request at a time. During a very long calculation the other screens wait.

**Not proven**

- That any of this makes money. Nothing here shows it, and generated prices cannot.
- The wave rules are drafts. On generated gold, 39 of 100 waves they confirmed were genuine (a random guess gets 13), and
  they found 62 of 100 genuine ones. Nobody has measured them on real prices.
- The eight reviewers. In our test the waves they let through did no better than all waves together.

**Never tried**

- Files, statements and alerts from a real MetaTrader terminal, a real broker or a real TradingView account. Only
  samples written for the tests were read.
- The Pine scripts in TradingView. They were compared with Traddy in an independent open-source interpreter.
- Advice from a real model program. Stand-ins were used.
- Windows, Firefox, Safari and screen readers. On a Mac only the automatic check has run, no person.

## For developers

```bash
cargo test --workspace
```

```bash
cd ui && npm ci && npm test && npm run build
```

`scripts/smoke.sh` builds everything, starts Traddy on an empty folder and checks that it answers. `scripts/build-engine.sh`
builds the engine for the browser edition. `e2e/screens.mjs` and `e2e/research.mjs` walk through the running program in
Chromium and need [Playwright](https://playwright.dev), which is not among the project's packages.

- [Architecture](docs/ARCHITECTURE.md)
- [Every method](docs/reference/API.md) and [every type](docs/reference/TYPES.md), made from the source
- [Threat model](docs/THREAT_MODEL.md)
- [What was asked for and what is built](docs/TRACEABILITY.md)
- [Measurements](docs/BENCHMARKS.md)
- [Design system](docs/DESIGN.md)
- [Open-source study](docs/research/REUSE_DECISIONS.md)

## Rights

No licence has been chosen yet, so all rights are reserved. The parts made by others and their licences are listed
in [THIRD_PARTY.md](docs/research/THIRD_PARTY.md). Charts are drawn with
[Lightweight Charts](https://www.tradingview.com/lightweight-charts/) by TradingView. Traddy is not affiliated with
TradingView, MetaQuotes or any firm it mentions.
