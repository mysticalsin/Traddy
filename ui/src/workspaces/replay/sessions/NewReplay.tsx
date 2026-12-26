import { SessionForm } from "@/desk";
import { Drawer } from "@/kit";

/** The shared session form, set up for a replay. */
export function NewReplay({ onClose, onCreated }: { datasetId?: string; onClose: () => void; onCreated: (id: string) => void }) {
  return (
    <Drawer open onClose={onClose} title="Start a replay" width={480}>
      <SessionForm kind="replay" onCreated={onCreated} />
    </Drawer>
  );
}
