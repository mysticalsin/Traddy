import type { QualityVerdict } from "@/api/types/QualityVerdict";
import { Tag } from "@/kit";
import { VERDICT } from "./words";

/** How far the data can be trusted. Always the word, with colour only when it needs attention. */
export function Verdict({ verdict }: { verdict: QualityVerdict }) {
  return <Tag tone={verdict === "rejected" ? "danger" : verdict === "degraded" ? "warn" : undefined}>{VERDICT[verdict]}</Tag>;
}
