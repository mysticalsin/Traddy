# Third-party software

What Traddy contains that others made. Written on 2026-12-26 from `cargo tree`, `cargo metadata` and the installed npm packages. Versions and licences are what each package declares about itself.

Every licence in the two "shipped" lists allows use, change and redistribution, also in a closed program, as long as its text and copyright notice travel along. They do: `scripts/licences.mjs` writes the texts to `ui/public/licences.txt`, every build carries that file, and Preferences, About links to it. None of them asks for Traddy's own source. The same two lists are shown in the program under Preferences, About; a test compares them (`ui/src/workspaces/preferences/preferences.test.ts`).

To see the lists again after a change: `cargo tree -p traddy -e normal,no-proc-macro` and, in `ui`, `npm ls --omit=dev --all`.

## Shipped in the interface

| Name | Version | Licence | Link |
|---|---|---|---|
| @fontsource-variable/archivo | 6.0.0 | OFL-1.1 | https://github.com/fontsource/font-files |
| @phosphor-icons/react | 2.1.10 | MIT | https://github.com/phosphor-icons/react |
| fancy-canvas | 2.1.0 | MIT | https://www.npmjs.com/package/fancy-canvas |
| lightweight-charts | 5.4.0 | Apache-2.0 | https://github.com/tradingview/lightweight-charts |
| react | 19.3.1 | MIT | https://github.com/react/react |
| react-dom | 19.3.1 | MIT | https://github.com/react/react |
| scheduler | 0.28.0 | MIT | https://github.com/react/react |

## Shipped in the engine

"Both" means the local program and the engine inside a page. "Program" means the local program only.

| Name | Version | Licence | Link | Role | Where |
|---|---|---|---|---|---|
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT | https://github.com/smol-rs/atomic-waker | indirect | program |
| axum | 0.8.9 | MIT | https://github.com/tokio-rs/axum | direct | program |
| axum-core | 0.5.6 | MIT | https://github.com/tokio-rs/axum | indirect | program |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | indirect | program |
| bytes | 1.12.2 | MIT | https://github.com/tokio-rs/bytes | indirect | program |
| errno | 0.3.15 | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno | indirect | program |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 | https://github.com/sfackler/rust-fallible-iterator | indirect | program |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 | https://github.com/sfackler/fallible-streaming-iterator | indirect | program |
| foldhash | 0.2.0 | Zlib | https://github.com/orlp/foldhash | indirect | program |
| futures-core | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | indirect | program |
| futures-task | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | indirect | program |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | indirect | program |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown | indirect | program |
| hashlink | 0.12.3 | MIT OR Apache-2.0 | https://github.com/djc/hashlink | indirect | program |
| http | 1.6.0 | MIT OR Apache-2.0 | https://github.com/hyperium/http | indirect | program |
| http-body | 1.1.0 | MIT | https://github.com/hyperium/http-body | indirect | program |
| http-body-util | 0.1.5 | MIT | https://github.com/hyperium/http-body | indirect | program |
| httparse | 1.10.1 | MIT OR Apache-2.0 | https://github.com/seanmonstar/httparse | indirect | program |
| httpdate | 1.0.4 | MIT OR Apache-2.0 | https://github.com/pyfisch/httpdate | indirect | program |
| hyper | 1.13.1 | MIT | https://github.com/hyperium/hyper | indirect | program |
| hyper-util | 0.1.22 | MIT | https://github.com/hyperium/hyper-util | indirect | program |
| itoa | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa | indirect | both |
| libc | 0.2.192 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | indirect | program |
| libm | 0.2.16 | MIT | https://github.com/rust-lang/compiler-builtins | direct | both |
| libsqlite3-sys | 0.41.0 | MIT | https://github.com/rusqlite/rusqlite | indirect | program |
| matchit | 0.8.4 | MIT AND BSD-3-Clause | https://github.com/ibraheemdev/matchit | indirect | program |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr | indirect | both |
| mime | 0.3.18 | MIT OR Apache-2.0 | https://github.com/hyperium/mime | indirect | program |
| mio | 1.2.6 | MIT | https://github.com/tokio-rs/mio | indirect | program |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ | indirect | program |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite | indirect | program |
| rusqlite | 0.44.0 | MIT | https://github.com/rusqlite/rusqlite | direct | program |
| serde | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | direct | both |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | indirect | both |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json | direct | both |
| signal-hook-registry | 1.4.9 | MIT OR Apache-2.0 | https://github.com/vorner/signal-hook | indirect | program |
| slab | 0.4.12 | MIT | https://github.com/tokio-rs/slab | indirect | program |
| smallvec | 1.16.7 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec | indirect | program |
| socket2 | 0.6.7 | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 | indirect | program |
| SQLite | 3.55.0 | Public domain | https://www.sqlite.org | inside libsqlite3-sys | program |
| sync_wrapper | 1.0.3 | Apache-2.0 | https://github.com/Actyx/sync_wrapper | indirect | program |
| tokio | 1.55.0 | MIT | https://github.com/tokio-rs/tokio | direct | program |
| tower | 0.5.3 | MIT | https://github.com/tower-rs/tower | indirect | program |
| tower-layer | 0.3.3 | MIT | https://github.com/tower-rs/tower | indirect | program |
| tower-service | 0.3.3 | MIT | https://github.com/tower-rs/tower | indirect | program |
| zmij | 1.0.23 | MIT | https://github.com/dtolnay/zmij | indirect | both |

Both also contain the parts of the Rust standard library they use (MIT OR Apache-2.0), in the version of the Rust that built them.

A program built for Windows would also contain:

| Name | Version | Licence | Link |
|---|---|---|---|
| windows-link | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |

Windows was never tried.

## Used while building or testing Rust code, not shipped

| Name | Version | Licence | Link |
|---|---|---|---|
| cc | 1.16.0 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| proc-macro2 | 1.0.108 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| rsqlite-vfs | 0.2.0 | MIT | https://github.com/Spxg/sqlite-wasm-rs |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| shlex | 2.0.1 | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| sqlite-wasm-rs | 0.7.1 | MIT | https://github.com/Spxg/sqlite-wasm-rs |
| syn | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| termcolor | 1.4.1 | Unlicense OR MIT | https://github.com/BurntSushi/termcolor |
| thiserror | 2.0.24 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror-impl | 2.0.24 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| tokio-macros | 2.7.2 | MIT | https://github.com/tokio-rs/tokio |
| ts-rs | 12.0.1 | MIT | https://github.com/Aleph-Alpha/ts-rs |
| ts-rs-macros | 12.0.1 | MIT | https://github.com/Aleph-Alpha/ts-rs |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| vcpkg | 0.2.15 | MIT/Apache-2.0 | https://github.com/mcgoo/vcpkg-rs |
| wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi |
| winapi-util | 0.1.11 | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util |

## Used while building or testing the interface, not shipped

Installed on the build machine. `ui/package-lock.json` also names optional packages for other platforms.

| Name | Version | Licence | Link |
|---|---|---|---|
| @jridgewell/resolve-uri | 3.1.3 | MIT | https://github.com/jridgewell/resolve-uri |
| @jridgewell/sourcemap-codec | 1.6.0 | MIT | https://github.com/jridgewell/sourcemaps |
| @jridgewell/trace-mapping | 0.3.31 | MIT | https://github.com/jridgewell/sourcemaps |
| @oxc-project/types | 0.164.0 | MIT | https://github.com/oxc-project/oxc |
| @rolldown/binding-linux-x64-gnu | 1.6.0 | MIT | https://github.com/rolldown/rolldown |
| @rolldown/pluginutils | 1.1.2 | MIT | https://github.com/rolldown/plugins |
| @types/chai | 5.2.3 | MIT | https://github.com/DefinitelyTyped/DefinitelyTyped |
| @types/deep-eql | 4.0.2 | MIT | https://github.com/DefinitelyTyped/DefinitelyTyped |
| @types/estree | 1.0.11 | MIT | https://github.com/DefinitelyTyped/DefinitelyTyped |
| @types/node | 26.6.12 | MIT | https://github.com/DefinitelyTyped/DefinitelyTyped |
| @types/react | 19.3.4 | MIT | https://github.com/DefinitelyTyped/DefinitelyTyped |
| @types/react-dom | 19.3.0 | MIT | https://github.com/DefinitelyTyped/DefinitelyTyped |
| @typescript/typescript-linux-x64 | 7.1.2 | Apache-2.0 | https://github.com/microsoft/TypeScript |
| @vitejs/plugin-react | 6.4.0 | MIT | https://github.com/vitejs/vite-plugin-react |
| @vitest/mocker | 5.1.2 | MIT | https://github.com/vitest-dev/vitest |
| @vitest/spy | 5.1.2 | MIT | https://github.com/vitest-dev/vitest |
| assertion-error | 2.0.1 | MIT | https://github.com/chaijs/assertion-error |
| chai | 6.3.0 | MIT | https://github.com/chaijs/chai |
| csstype | 3.2.4 | MIT | https://github.com/frenic/csstype |
| detect-libc | 2.1.2 | Apache-2.0 | https://github.com/lovell/detect-libc |
| es-module-lexer | 2.3.2 | MIT | https://github.com/guybedford/es-module-lexer |
| estree-walker | 3.0.3 | MIT | https://github.com/Rich-Harris/estree-walker |
| expect-type | 1.4.0 | Apache-2.0 | https://github.com/mmkal/expect-type |
| fdir | 6.5.0 | MIT | https://github.com/thecodrr/fdir |
| lightningcss | 1.33.0 | MPL-2.0 | https://github.com/parcel-bundler/lightningcss |
| lightningcss-linux-x64-gnu | 1.33.0 | MPL-2.0 | https://github.com/parcel-bundler/lightningcss |
| magic-string | 1.5.3 | MIT | https://github.com/made-in-common/magic-string |
| nanoid | 3.3.20 | MIT | https://github.com/ai/nanoid |
| obug | 3.0.0 | MIT | https://github.com/sxzz/obug |
| picocolors | 1.1.1 | ISC | https://github.com/alexeyraspopov/picocolors |
| picomatch | 4.0.7 | MIT | https://github.com/micromatch/picomatch |
| postcss | 8.5.35 | MIT | https://github.com/postcss/postcss |
| rolldown | 1.6.0 | MIT | https://github.com/rolldown/rolldown |
| source-map-js | 1.3.0 | BSD-3-Clause | https://github.com/7rulnik/source-map-js |
| std-env | 4.3.0 | MIT | https://github.com/unjs/std-env |
| tinybench | 6.2.6 | MIT | https://github.com/tinylibs/tinybench |
| tinyexec | 1.6.0 | MIT | https://github.com/tinylibs/tinyexec |
| tinyglobby | 0.2.17 | MIT | https://github.com/SuperchupuDev/tinyglobby |
| typescript | 7.1.2 | Apache-2.0 | https://github.com/microsoft/TypeScript |
| undici-types | 8.9.0 | MIT | https://github.com/nodejs/undici |
| vite | 8.4.6 | MIT | https://github.com/vitejs/vite |
| vitest | 5.1.2 | MIT | https://github.com/vitest-dev/vitest |
| why-is-node-running | 3.2.1 | MIT | https://github.com/mafintosh/why-is-node-running |

## Notices to keep

- lightweight-charts (Apache-2.0) asks for its attribution notice and a visible link to https://www.tradingview.com/. The chart option `attributionLogo` is on, and Preferences, About has the notice with the link. The npm package does not contain the NOTICE file its readme refers to. It also includes parts of tslib (0BSD).
- Archivo (OFL-1.1) must be distributed with its copyright and licence text and may not be sold on its own.
