import { useMemo } from "react";
import { Button, Dialog, ExportDialog, toast } from "@/kit";
import { copyText, downloadText } from "@/lib/exportText";
import { formatBytes } from "@/lib/format";
import s from "./preferences.module.css";

/** Characters a text field can hold without holding up the page. */
const SHOWN_WHOLE = 200_000;

export interface SaveDialogProps {
  onClose: () => void;
  title: string;
  filename: string;
  mime: string;
  text: string;
}

/** The kit's ExportDialog, except that a very long text shows only how it begins. A backup is one line of many
 *  megabytes, and a text field that size stops the page for seconds. */
export function SaveDialog({ onClose, title, filename, mime, text }: SaveDialogProps) {
  const size = useMemo(() => new Blob([text]).size, [text]);
  if (text.length <= SHOWN_WHOLE) return <ExportDialog open onClose={onClose} title={title} filename={filename} mime={mime} text={text} />;
  return (
    <Dialog
      open
      onClose={onClose}
      title={title}
      width={640}
      footer={
        <>
          <Button
            onClick={async () => {
              if (await copyText(text)) toast("All of it is on the clipboard", "done");
              else toast("The browser blocked copying. Use the download instead.", "warn");
            }}
          >
            Copy all of it
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              if (!downloadText(filename, text, mime)) toast("The browser blocked the download. Copy the text instead.", "warn");
            }}
          >
            Download {filename}
          </Button>
        </>
      }
    >
      <p className={s.quiet}>{formatBytes(size)} in all. It begins like this:</p>
      <pre className={s.sample} tabIndex={0} aria-label={`How ${filename} begins`}>
        {text.slice(0, 700)}…
      </pre>
      <p className={s.fine}>Both buttons use the whole text. If no file appears, this page is not allowed to save files: copy the text and paste it into a file with this name.</p>
    </Dialog>
  );
}
