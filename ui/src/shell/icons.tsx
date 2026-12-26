import type { Icon } from "@phosphor-icons/react";
import { Bank } from "@phosphor-icons/react/Bank";
import { Books } from "@phosphor-icons/react/Books";
import { ChartLine } from "@phosphor-icons/react/ChartLine";
import { ClockCounterClockwise } from "@phosphor-icons/react/ClockCounterClockwise";
import { Flask } from "@phosphor-icons/react/Flask";
import { Gauge } from "@phosphor-icons/react/Gauge";
import { Globe } from "@phosphor-icons/react/Globe";
import { Graph } from "@phosphor-icons/react/Graph";
import { Newspaper } from "@phosphor-icons/react/Newspaper";
import { Notebook } from "@phosphor-icons/react/Notebook";
import { SlidersHorizontal } from "@phosphor-icons/react/SlidersHorizontal";
import { TreeStructure } from "@phosphor-icons/react/TreeStructure";
import { UsersThree } from "@phosphor-icons/react/UsersThree";
import type { ROUTES } from "@/routes";

/** The icon names routes.ts uses. A new name there fails the type check here until it is added. */
export const ROUTE_ICONS: Record<(typeof ROUTES)[number]["icon"], Icon> = {
  Bank,
  Books,
  ChartLine,
  ClockCounterClockwise,
  Flask,
  Gauge,
  Globe,
  Graph,
  Newspaper,
  Notebook,
  SlidersHorizontal,
  TreeStructure,
  UsersThree,
};

/** The product mark: a dial with twelve o'clock marked and one hand. */
export function DialMark({ size = 22 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 22 22" fill="none" stroke="currentColor" aria-hidden>
      <circle cx="11" cy="11" r="9.5" strokeWidth="1.25" />
      <path d="M11 1.5v3.2M20.5 11h-2M11 20.5v-2M1.5 11h2" strokeWidth="1.25" />
      <path d="M11 11l4.6-4.6" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}
