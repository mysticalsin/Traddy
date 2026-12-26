import type { ComponentProps } from "react";
import { EmptyState, ErrorState } from "@/kit";
import s from "./States.module.css";

/** The kit's states with the room around them that a panel would give. */
export const Empty = (p: ComponentProps<typeof EmptyState>) => (
  <div className={s.pad}>
    <EmptyState {...p} />
  </div>
);
export const Failed = (p: ComponentProps<typeof ErrorState>) => (
  <div className={s.pad}>
    <ErrorState {...p} />
  </div>
);
