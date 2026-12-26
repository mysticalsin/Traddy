import { IconContext } from "@phosphor-icons/react/dist/lib/context";
import { Shell } from "./shell/Shell";

// Every icon is the light cut unless a component says otherwise.
const ICONS = { weight: "light", size: 16 } as const;

export function App() {
  return (
    <IconContext value={ICONS}>
      <Shell />
    </IconContext>
  );
}
