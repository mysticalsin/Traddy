import { Trash } from "@phosphor-icons/react/Trash";
import { useState } from "react";
import { useAction } from "@/api";
import type { NewsCalendar } from "@/api/types/NewsCalendar";
import { Button, ConfirmDialog, IconButton, Panel, toast } from "@/kit";
import { formatDate } from "@/lib/format";
import s from "./news.module.css";
import { Failure } from "./parts";

/** Where the calendar came from. Taking a source away takes its releases with it. */
export function Sources({ calendar, zone, onImport }: { calendar: NewsCalendar | undefined; zone: string; onImport: () => void }) {
  const [asking, setAsking] = useState<string | null>(null);
  const remove = useAction("news.remove_source");
  if (!calendar) return null;
  return (
    <Panel
      title="Sources"
      count={calendar.sources.length}
      actions={
        <Button size="sm" variant="quiet" onClick={onImport}>
          Add
        </Button>
      }
      footer={<span className="num">{`Covers ${formatDate(calendar.covers_from, zone)} to ${formatDate(calendar.covers_to, zone)}`}</span>}
    >
      <ul className={s.sources}>
        {calendar.sources.map((name) => (
          <li key={name}>
            <span>{name}</span>
            <IconButton size="sm" label={`Remove ${name}`} icon={<Trash weight="light" size={16} />} onClick={() => setAsking(name)} />
          </li>
        ))}
      </ul>
      <ConfirmDialog
        open={asking !== null}
        danger
        busy={remove.busy}
        title={`Remove ${asking ?? "this source"}?`}
        confirmLabel="Remove its releases"
        onClose={() => {
          setAsking(null);
          remove.clear();
        }}
        onConfirm={async () => {
          if (asking === null || !(await remove.run({ source: asking }))) return;
          toast(`${asking} was removed`, "done");
          setAsking(null);
        }}
      >
        <p>Every release this source supplied leaves the calendar, with its revisions. News windows in the risk check stop seeing them. You can import the file again.</p>
        <Failure error={remove.error} />
      </ConfirmDialog>
    </Panel>
  );
}
