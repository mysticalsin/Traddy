/** The thirteen places in Traddy. `id` is also the URL hash and the folder name under workspaces/. */
export const ROUTES = [
  { id: "command", label: "Command center", key: "1", icon: "Gauge", group: "Trade", blurb: "What the desk sees right now" },
  { id: "terminal", label: "Terminal", key: "2", icon: "ChartLine", group: "Trade", blurb: "Chart, evidence and paper orders" },
  { id: "market", label: "Market", key: "3", icon: "Globe", group: "Trade", blurb: "Instruments, data and market state" },
  { id: "news", label: "News", key: "4", icon: "Newspaper", group: "Trade", blurb: "Calendar and measured impact" },
  { id: "strategy", label: "Strategy", key: "5", icon: "TreeStructure", group: "Research", blurb: "Write rules, see them fire" },
  { id: "backtest", label: "Backtest", key: "6", icon: "Flask", group: "Research", blurb: "Test with costs and a sealed holdout" },
  { id: "replay", label: "Replay", key: "7", icon: "ClockCounterClockwise", group: "Research", blurb: "Practise with the future hidden" },
  { id: "journal", label: "Journal", key: "8", icon: "Notebook", group: "Review", blurb: "Every trade, and what it taught" },
  { id: "accounts", label: "Funded accounts", key: "9", icon: "Bank", group: "Review", blurb: "Firm rules and headroom" },
  { id: "library", label: "Library", key: "0", icon: "Books", group: "Knowledge", blurb: "Sources, lessons and rule cards" },
  { id: "swarm", label: "Swarm", key: "s", icon: "UsersThree", group: "Knowledge", blurb: "Eight reviewers argue each setup" },
  { id: "memory", label: "Memory", key: "m", icon: "Graph", group: "Knowledge", blurb: "What was seen, and when it was known" },
  { id: "preferences", label: "Preferences", key: ",", icon: "SlidersHorizontal", group: "System", blurb: "Limits, data, models and backups" },
] as const;

export type RouteId = (typeof ROUTES)[number]["id"];
