import type { ComponentProps } from "react";
import { ConfirmDialog, EmptyState, ErrorState } from "@/kit";
import { NEW, storedDraft } from "./draft";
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

/** Asks before a new strategy takes the place of the one that was never saved. */
export const ReplaceUnsaved = ({ open, onClose, onConfirm }: { open: boolean; onClose: () => void; onConfirm: () => void }) => (
  <ConfirmDialog open={open} onClose={onClose} danger title={`Replace ${storedDraft(NEW)?.spec.name || "the unsaved strategy"}?`} confirmLabel="Replace it" cancelLabel="Keep it" onConfirm={onConfirm}>
    <p>It was never saved, and only one unsaved strategy can be kept. Open it and save it first if you want both.</p>
  </ConfirmDialog>
);
