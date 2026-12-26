import type { ButtonHTMLAttributes, MouseEvent, ReactNode, Ref } from "react";
import { cx } from "@/lib/cx";
import { Tooltip } from "../overlays/Tooltip";
import s from "./Button.module.css";

interface Common extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className"> {
  variant?: "primary" | "secondary" | "quiet" | "danger";
  size?: "sm" | "md" | "lg";
  /** Work is running: the button keeps its place and ignores clicks. */
  busy?: boolean;
  ref?: Ref<HTMLButtonElement>;
}

function useGuard({ busy, disabled, onClick }: Pick<Common, "busy" | "disabled" | "onClick">) {
  const off = Boolean(busy || disabled);
  // aria-disabled keeps the button focusable, so a keyboard user can still reach it and hear why it is off.
  return {
    "aria-disabled": off || undefined,
    "aria-busy": busy || undefined,
    onClick: (e: MouseEvent<HTMLButtonElement>) => {
      if (off) {
        e.preventDefault();
        e.stopPropagation();
      } else onClick?.(e);
    },
  };
}

/** A dial with one hand. Shown while something runs. */
export function BusyDial() {
  return (
    <svg className={s.dial} viewBox="0 0 14 14" fill="none" stroke="currentColor" aria-hidden>
      <circle cx="7" cy="7" r="6" opacity="0.45" />
      <path className={s.hand} d="M7 7V2.5" strokeWidth="1.5" strokeLinecap="round" />
    </svg>
  );
}

/** The button. Label it with a verb and what it acts on. */
export function Button({ variant = "secondary", size = "md", busy, disabled, onClick, icon, children, ...rest }: Common & { icon?: ReactNode }) {
  return (
    <button type="button" className={cx(s.btn, s[variant], s[size])} {...rest} {...useGuard({ busy, disabled, onClick })}>
      {busy ? <BusyDial /> : icon}
      {children}
    </button>
  );
}

/** A button that is only an icon. `label` is its name and its tooltip. */
export function IconButton({
  label,
  icon,
  variant = "quiet",
  size = "md",
  shortcut,
  busy,
  disabled,
  onClick,
  ...rest
}: Common & { label: string; icon: ReactNode; shortcut?: string }) {
  return (
    <Tooltip text={label} shortcut={shortcut}>
      <button type="button" aria-label={label} className={cx(s.btn, s[variant], s[size], s.icon)} {...rest} {...useGuard({ busy, disabled, onClick })}>
        {busy ? <BusyDial /> : icon}
      </button>
    </Tooltip>
  );
}
