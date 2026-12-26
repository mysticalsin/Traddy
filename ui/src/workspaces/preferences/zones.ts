import { zonedParts } from "@/lib/format";

/** Every IANA zone this browser knows, with UTC, which some browsers leave out of the list. */
export const ZONES: readonly string[] = [...new Set(["UTC", ...Intl.supportedValuesOf("timeZone")])];

/** Trading centres people search by name although their zone is called something else. */
const NICKNAMES: Record<string, string> = {
  "America/New_York": "wall street nyse eastern est edt us east",
  "America/Chicago": "cme central cst cdt",
  "Europe/London": "uk england gmt bst",
  "Europe/Zurich": "geneva switzerland",
  "Europe/Berlin": "frankfurt germany",
  "Asia/Tokyo": "japan",
  "Asia/Hong_Kong": "hk",
  "Asia/Kolkata": "india mumbai",
  "Asia/Dubai": "uae abu dhabi",
  UTC: "gmt universal",
};

export const zoneLabel = (zone: string) => zone.replaceAll("_", " ").replaceAll("/", ", ");
/** Everything before the city: "America, Argentina". Empty for a zone without a region. */
export const regionOf = (zone: string) => zoneLabel(zone.split("/").slice(0, -1).join("/"));
export const cityOf = (zone: string) => (zone.split("/").pop() ?? zone).replaceAll("_", " ");

/** Zones whose name holds every word typed. Names that start with the text come first. */
export function findZones(text: string, zones: readonly string[] = ZONES): string[] {
  const words = text.toLowerCase().split(/[\s,/_]+/).filter(Boolean);
  if (words.length === 0) return [...zones];
  const first = words[0] ?? "";
  const rank = (z: string) => (cityOf(z).toLowerCase().startsWith(first) ? 0 : z.toLowerCase().startsWith(first) ? 1 : 2);
  return zones
    .filter((z) => {
      const hay = `${z.toLowerCase().replaceAll("_", " ")} ${NICKNAMES[z] ?? ""}`;
      return words.every((w) => hay.includes(w));
    })
    .sort((a, b) => rank(a) - rank(b));
}

/** "UTC+05:30" at an instant. */
export function utcOffset(zone: string, at: number): string {
  const p = zonedParts(at, zone);
  const minutes = Math.round((Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second) - Math.floor(at / 1000) * 1000) / 60_000);
  if (minutes === 0) return "UTC";
  const abs = Math.abs(minutes);
  return `UTC${minutes < 0 ? "\u2212" : "+"}${String(Math.floor(abs / 60)).padStart(2, "0")}:${String(abs % 60).padStart(2, "0")}`;
}
