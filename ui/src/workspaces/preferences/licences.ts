/** The open-source parts inside Traddy. A test compares this with docs/research/THIRD_PARTY.md. */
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
  { name: "serde", version: "1.0.230", licence: "MIT OR Apache-2.0", link: "https://github.com/serde-rs/serde", use: "Reading and writing data" },
  { name: "serde_json", version: "1.0.157", licence: "MIT OR Apache-2.0", link: "https://github.com/serde-rs/json", use: "Reading and writing data" },
];
