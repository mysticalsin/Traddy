import { createContext, useContext } from "react";
import s from "./Trades.module.css";

/** Trades ticked for an action on several at once. Lives in a context, so ticking one redraws only the boxes. */
export const Picked = createContext<{ ids: ReadonlySet<string>; toggle: (id: string) => void }>({ ids: new Set(), toggle: () => {} });

export function PickBox({ id }: { id: string }) {
  const { ids, toggle } = useContext(Picked);
  // Reached with X from the row, so forty boxes do not stand between the table and the next control.
  return (
    <label className={s.pick}>
      <input type="checkbox" tabIndex={-1} data-trade={id} checked={ids.has(id)} onChange={() => toggle(id)} aria-label="Pick this trade" />
    </label>
  );
}
