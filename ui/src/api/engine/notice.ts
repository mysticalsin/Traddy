import s from "./notice.module.css";

const TEXTS = {
  elsewhere: [
    "Traddy is open in another tab",
    "Your data lives in this browser, and one tab at a time works with it. Carry on over there, or use Traddy here: the other tab saves its work first and then pauses.",
  ],
  moved: ["Traddy moved to another tab", "This tab is paused, because one tab at a time works with your data. What you did here was saved before it moved."],
  unsure: ["Traddy moved to another tab", "Another tab works with your data now, so this one is paused. The last change made here may not have been saved."],
} as const;

export type Reason = keyof typeof TEXTS;

let shown: HTMLDialogElement | null = null;

/** Covers the page while another tab has the data. Plain elements, because the interface may not be up yet. */
export function showNotice(reason: Reason, takeOver: () => Promise<void>): void {
  hideNotice();
  const [title, text] = TEXTS[reason];
  const dialog = document.createElement("dialog");
  const [h, p, b] = [document.createElement("h2"), document.createElement("p"), document.createElement("button")];
  dialog.className = s.notice ?? "";
  h.className = s.title ?? "";
  p.className = s.text ?? "";
  b.className = s.act ?? "";
  h.id = "traddy-tab-title";
  p.id = "traddy-tab-text";
  b.type = "button";
  h.textContent = title;
  p.textContent = text;
  b.textContent = "Use Traddy here";
  dialog.setAttribute("aria-labelledby", h.id);
  dialog.setAttribute("aria-describedby", p.id);
  // Nothing behind it works, so Escape must not close it.
  dialog.addEventListener("cancel", (e) => e.preventDefault());
  b.addEventListener("click", () => {
    b.disabled = true;
    b.textContent = "Waiting for the other tab to save";
    void takeOver();
  });
  dialog.append(h, p, b);
  document.body.append(dialog);
  dialog.showModal();
  shown = dialog;
}

export function hideNotice(): void {
  shown?.remove();
  shown = null;
}
