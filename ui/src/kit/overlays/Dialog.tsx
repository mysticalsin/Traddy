import { X } from "@phosphor-icons/react/X";
import { type CSSProperties, type ReactNode, useId, useRef } from "react";
import { createPortal } from "react-dom";
import { cx } from "@/lib/cx";
import { Button, IconButton } from "../forms/Button";
import { trapTab, useModal } from "./focus";
import s from "./Overlays.module.css";

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  children: ReactNode;
  /** Buttons, the main one last. */
  footer?: ReactNode;
  width?: number;
}

function Modal({ open, onClose, title, children, footer, width, shape, bare }: ModalProps & { width: number; shape: "dialog" | "right" | "left" | "top"; bare?: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const id = useId();
  useModal(open, root, box);
  if (!open) return null;
  const drawer = shape === "left" || shape === "right";
  return createPortal(
    <div
      ref={root}
      className={cx(s.scrim, drawer && s.drawerScrim, shape === "top" && s.top)}
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) {
          // Without this the press would move focus to the page before it is handed back.
          e.preventDefault();
          onClose();
        }
      }}
    >
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={bare ? title : undefined}
        aria-labelledby={bare ? undefined : id}
        tabIndex={-1}
        className={cx(drawer ? s.drawer : s.dialog, shape === "left" && s.left)}
        style={{ "--w": `${width}px` } as CSSProperties}
        onKeyDown={(e) => {
          if (e.key === "Escape" && !e.defaultPrevented) {
            e.stopPropagation();
            onClose();
          } else trapTab(e, box.current);
        }}
      >
        {bare ? (
          children
        ) : (
          <>
            <header className={s.head}>
              <h2 className={s.title} id={id}>
                {title}
              </h2>
              <IconButton size="sm" label="Close" icon={<X weight="light" size={16} />} onClick={onClose} />
            </header>
            <div className={s.body}>{children}</div>
            {footer && <footer className={s.foot}>{footer}</footer>}
          </>
        )}
      </div>
    </div>,
    document.body,
  );
}

/** A task that must be finished or dismissed first. Mark the field to start in with data-autofocus. */
export function Dialog({ width = 480, ...props }: ModalProps) {
  return <Modal {...props} width={width} shape="dialog" />;
}

/** A panel from the side, for detail that belongs to the screen behind it. */
export function Drawer({ width = 420, side = "right", ...props }: ModalProps & { side?: "left" | "right" }) {
  return <Modal {...props} width={width} shape={side} />;
}

/** A dialog without a frame, near the top of the screen. The command palette uses it. */
export function BareDialog({ width = 560, ...props }: Omit<ModalProps, "footer">) {
  return <Modal {...props} width={width} shape="top" bare />;
}

/** Asks before something that is hard to undo. `confirmLabel` names the act: "Delete strategy". */
export function ConfirmDialog({
  open,
  onClose,
  onConfirm,
  title,
  children,
  confirmLabel,
  cancelLabel = "Keep as is",
  danger,
  busy,
}: Omit<ModalProps, "footer" | "width"> & {
  onConfirm: () => void;
  confirmLabel: string;
  cancelLabel?: string;
  danger?: boolean;
  busy?: boolean;
}) {
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      width={420}
      footer={
        <>
          <Button onClick={onClose} data-autofocus>
            {cancelLabel}
          </Button>
          <Button variant={danger ? "danger" : "primary"} busy={busy} onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      {children}
    </Dialog>
  );
}
