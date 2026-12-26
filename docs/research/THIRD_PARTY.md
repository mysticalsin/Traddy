# Third-party software

Generated from `ui/package.json`, `ui/node_modules/*/package.json` and the Cargo files in this repository on 2026-12-25. Versions and licences are what each package declares about itself. Regenerate this file when a dependency changes.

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

## Shipped in the Rust binary

Every external package in `Cargo.lock`. The lock file covers all platforms, so some indirect entries are never compiled into a given build.

| Name | Version | Licence | Link | Role |
|---|---|---|---|---|
| serde | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | direct |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json | direct |
| ts-rs | 12.0.1 | MIT | https://github.com/Aleph-Alpha/ts-rs | direct |
| itoa | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa | indirect |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr | indirect |
| proc-macro2 | 1.0.108 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 | indirect |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote | indirect |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | indirect |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | indirect |
| syn | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | indirect |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | indirect |
| termcolor | 1.4.1 | Unlicense OR MIT | https://github.com/BurntSushi/termcolor | indirect |
| thiserror | 2.0.24 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | indirect |
| thiserror-impl | 2.0.24 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | indirect |
| ts-rs-macros | 12.0.1 | MIT | https://github.com/Aleph-Alpha/ts-rs | indirect |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident | indirect |
| winapi-util | 0.1.11 | Unlicense OR MIT | https://crates.io/crates/winapi-util | indirect |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | https://crates.io/crates/windows-link | indirect |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows-sys | indirect |
| zmij | 1.0.23 | MIT | https://github.com/dtolnay/zmij | indirect |

## Build and test tools, not shipped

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

- lightweight-charts (Apache-2.0) requires its attribution notice and a visible link to https://www.tradingview.com/. Keeping the chart option `attributionLogo` on satisfies the link. The npm package does not contain the NOTICE file its readme refers to, so the notice text must be taken from the upstream repository. It also includes parts of tslib (0BSD).
- Archivo (OFL-1.1) must be distributed with its copyright and licence text and may not be sold on its own.
- MIT and Apache-2.0 packages need their licence text included with any packaged build.
