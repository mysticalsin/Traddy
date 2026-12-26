/** The open-source parts inside Traddy. The engine list leaves out what only runs while building. */
export interface Part {
  name: string;
  version: string;
  licence: string;
  link: string;
  use: string;
}

export const INTERFACE_PARTS: readonly Part[] = [
  { name: "@fontsource-variable/archivo", version: "6.0.0", licence: "OFL-1.1", link: "https://github.com/fontsource/font-files", use: "The Archivo typeface" },
  { name: "@phosphor-icons/react", version: "2.1.10", licence: "MIT", link: "https://github.com/phosphor-icons/react", use: "Icons" },
  { name: "lightweight-charts", version: "5.4.0", licence: "Apache-2.0", link: "https://github.com/tradingview/lightweight-charts", use: "Price charts, by TradingView" },
  { name: "fancy-canvas", version: "2.1.0", licence: "MIT", link: "https://www.npmjs.com/package/fancy-canvas", use: "Sharp drawing for the charts" },
  { name: "react", version: "19.3.1", licence: "MIT", link: "https://github.com/react/react", use: "Interface" },
  { name: "react-dom", version: "19.3.1", licence: "MIT", link: "https://github.com/react/react", use: "Interface" },
  { name: "scheduler", version: "0.28.0", licence: "MIT", link: "https://github.com/react/react", use: "Interface" },
];

export const ENGINE_PARTS: readonly Part[] = [
  { name: "atomic-waker", version: "1.1.2", licence: "Apache-2.0 OR MIT", link: "https://github.com/smol-rs/atomic-waker", use: "Doing several things at once" },
  { name: "axum", version: "0.8.9", licence: "MIT", link: "https://github.com/tokio-rs/axum", use: "Local web server" },
  { name: "axum-core", version: "0.5.6", licence: "MIT", link: "https://github.com/tokio-rs/axum", use: "Local web server" },
  { name: "bitflags", version: "2.13.2", licence: "MIT OR Apache-2.0", link: "https://github.com/bitflags/bitflags", use: "Database" },
  { name: "bytes", version: "1.12.2", licence: "MIT", link: "https://github.com/tokio-rs/bytes", use: "Doing several things at once" },
  { name: "errno", version: "0.3.15", licence: "MIT OR Apache-2.0", link: "https://github.com/lambda-fairy/rust-errno", use: "Talking to the system" },
  { name: "fallible-iterator", version: "0.3.0", licence: "MIT OR Apache-2.0", link: "https://github.com/sfackler/rust-fallible-iterator", use: "Database" },
  { name: "fallible-streaming-iterator", version: "0.1.9", licence: "MIT OR Apache-2.0", link: "https://github.com/sfackler/fallible-streaming-iterator", use: "Database" },
  { name: "foldhash", version: "0.2.0", licence: "Zlib", link: "https://github.com/orlp/foldhash", use: "Database" },
  { name: "futures-core", version: "0.3.34", licence: "MIT OR Apache-2.0", link: "https://github.com/rust-lang/futures-rs", use: "Doing several things at once" },
  { name: "futures-task", version: "0.3.34", licence: "MIT OR Apache-2.0", link: "https://github.com/rust-lang/futures-rs", use: "Doing several things at once" },
  { name: "futures-util", version: "0.3.34", licence: "MIT OR Apache-2.0", link: "https://github.com/rust-lang/futures-rs", use: "Doing several things at once" },
  { name: "hashbrown", version: "0.17.2", licence: "MIT OR Apache-2.0", link: "https://github.com/rust-lang/hashbrown", use: "Database" },
  { name: "hashlink", version: "0.12.3", licence: "MIT OR Apache-2.0", link: "https://github.com/djc/hashlink", use: "Database" },
  { name: "http", version: "1.6.0", licence: "MIT OR Apache-2.0", link: "https://github.com/hyperium/http", use: "Local web server" },
  { name: "http-body", version: "1.1.0", licence: "MIT", link: "https://github.com/hyperium/http-body", use: "Local web server" },
  { name: "http-body-util", version: "0.1.5", licence: "MIT", link: "https://github.com/hyperium/http-body", use: "Local web server" },
  { name: "httparse", version: "1.10.1", licence: "MIT OR Apache-2.0", link: "https://github.com/seanmonstar/httparse", use: "Local web server" },
  { name: "httpdate", version: "1.0.4", licence: "MIT OR Apache-2.0", link: "https://github.com/pyfisch/httpdate", use: "Local web server" },
  { name: "hyper", version: "1.13.1", licence: "MIT", link: "https://github.com/hyperium/hyper", use: "Local web server" },
  { name: "hyper-util", version: "0.1.22", licence: "MIT", link: "https://github.com/hyperium/hyper-util", use: "Local web server" },
  { name: "itoa", version: "1.0.19", licence: "MIT OR Apache-2.0", link: "https://github.com/dtolnay/itoa", use: "Reading and writing data" },
  { name: "libc", version: "0.2.192", licence: "MIT OR Apache-2.0", link: "https://github.com/rust-lang/libc", use: "Talking to the system" },
  { name: "libsqlite3-sys", version: "0.41.0", licence: "MIT", link: "https://github.com/rusqlite/rusqlite", use: "Database" },
  { name: "matchit", version: "0.8.4", licence: "MIT AND BSD-3-Clause", link: "https://github.com/ibraheemdev/matchit", use: "Local web server" },
  { name: "memchr", version: "2.8.4", licence: "Unlicense OR MIT", link: "https://github.com/BurntSushi/memchr", use: "Reading and writing data" },
  { name: "mime", version: "0.3.18", licence: "MIT OR Apache-2.0", link: "https://github.com/hyperium/mime", use: "Local web server" },
  { name: "mio", version: "1.2.6", licence: "MIT", link: "https://github.com/tokio-rs/mio", use: "Doing several things at once" },
  { name: "percent-encoding", version: "2.3.2", licence: "MIT OR Apache-2.0", link: "https://github.com/servo/rust-url", use: "Local web server" },
  { name: "pin-project-lite", version: "0.2.19", licence: "Apache-2.0 OR MIT", link: "https://github.com/taiki-e/pin-project-lite", use: "Doing several things at once" },
  { name: "rusqlite", version: "0.44.0", licence: "MIT", link: "https://github.com/rusqlite/rusqlite", use: "Database" },
  { name: "serde", version: "1.0.230", licence: "MIT OR Apache-2.0", link: "https://github.com/serde-rs/serde", use: "Reading and writing data" },
  { name: "serde_core", version: "1.0.230", licence: "MIT OR Apache-2.0", link: "https://github.com/serde-rs/serde", use: "Reading and writing data" },
  { name: "serde_json", version: "1.0.157", licence: "MIT OR Apache-2.0", link: "https://github.com/serde-rs/json", use: "Reading and writing data" },
  { name: "signal-hook-registry", version: "1.4.9", licence: "MIT OR Apache-2.0", link: "https://github.com/vorner/signal-hook", use: "Doing several things at once" },
  { name: "slab", version: "0.4.12", licence: "MIT", link: "https://github.com/tokio-rs/slab", use: "Doing several things at once" },
  { name: "smallvec", version: "1.16.7", licence: "MIT OR Apache-2.0", link: "https://github.com/smallvec/smallvec", use: "Database" },
  { name: "socket2", version: "0.6.7", licence: "MIT OR Apache-2.0", link: "https://github.com/rust-lang/socket2", use: "Doing several things at once" },
  { name: "SQLite", version: "3.55.0", licence: "Public domain", link: "https://www.sqlite.org", use: "Database" },
  { name: "sync_wrapper", version: "1.0.3", licence: "Apache-2.0", link: "https://github.com/Actyx/sync_wrapper", use: "Local web server" },
  { name: "thiserror", version: "2.0.24", licence: "MIT OR Apache-2.0", link: "https://github.com/dtolnay/thiserror", use: "Types shared with the interface" },
  { name: "tokio", version: "1.55.0", licence: "MIT", link: "https://github.com/tokio-rs/tokio", use: "Doing several things at once" },
  { name: "tower", version: "0.5.3", licence: "MIT", link: "https://github.com/tower-rs/tower", use: "Local web server" },
  { name: "tower-layer", version: "0.3.3", licence: "MIT", link: "https://github.com/tower-rs/tower", use: "Local web server" },
  { name: "tower-service", version: "0.3.3", licence: "MIT", link: "https://github.com/tower-rs/tower", use: "Local web server" },
  { name: "ts-rs", version: "12.0.1", licence: "MIT", link: "https://github.com/Aleph-Alpha/ts-rs", use: "Types shared with the interface" },
  { name: "zmij", version: "1.0.23", licence: "MIT", link: "https://github.com/dtolnay/zmij", use: "Reading and writing data" },
];
