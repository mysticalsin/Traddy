import { Dialog, Kbd } from "@/kit";
import { type Hotkey, useHotkeyList } from "@/lib/hotkeys";
import s from "./Shell.module.css";

/** Every shortcut that works right now, grouped. Workspaces add theirs through useHotkeys. */
export function ShortcutSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const list = useHotkeyList();
  const groups = new Map<string, Hotkey[]>();
  for (const k of list) {
    // A combo that a newer registration has taken over no longer does this.
    if (list.findLast((x) => x.combo === k.combo) !== k) continue;
    groups.set(k.group, [...(groups.get(k.group) ?? []), k]);
  }
  return (
    <Dialog open={open} onClose={onClose} title="Keyboard shortcuts" width={640}>
      <div className={s.sheet}>
        {[...groups].map(([group, keys]) => (
          <section key={group}>
            <h3>{group}</h3>
            <dl>
              {keys.map((k) => (
                <div key={k.combo}>
                  <dt>{k.label}</dt>
                  <dd>
                    <Kbd combo={k.combo} />
                  </dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
        <section>
          <h3>Tables and panes</h3>
          <dl>
            {(
              [
                ["Move through rows", ["arrowup", "arrowdown"]],
                ["First and last row", ["home", "end"]],
                ["Open the row", ["enter"]],
                ["Resize a focused pane handle", ["arrowleft", "arrowright"]],
              ] as const
            ).map(([label, combos]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd>
                  {combos.map((c) => (
                    <Kbd key={c} combo={c} />
                  ))}
                </dd>
              </div>
            ))}
          </dl>
        </section>
      </div>
    </Dialog>
  );
}
