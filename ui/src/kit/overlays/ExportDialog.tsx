import { Copy } from "@phosphor-icons/react/Copy";
import { DownloadSimple } from "@phosphor-icons/react/DownloadSimple";
import { copyText, downloadText } from "@/lib/exportText";
import { Button } from "../forms/Button";
import { TextArea } from "../forms/Inputs";
import { Dialog } from "./Dialog";
import { toast } from "./Toast";

/** Hands text to the user: a file where the browser allows it, and always the text itself to copy. */
export function ExportDialog({ open, onClose, title, filename, text, mime }: { open: boolean; onClose: () => void; title: string; filename: string; text: string; mime?: string }) {
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      width={640}
      footer={
        <>
          <Button
            icon={<Copy weight="light" size={16} />}
            onClick={async () => {
              if (await copyText(text)) toast("Copied to the clipboard", "done");
              else toast("The browser blocked copying. Select the text and copy it by hand.", "warn");
            }}
          >
            Copy text
          </Button>
          <Button
            variant="primary"
            icon={<DownloadSimple weight="light" size={16} />}
            onClick={() => {
              if (!downloadText(filename, text, mime)) toast("The browser blocked the download. Copy the text instead.", "warn");
            }}
          >
            Download {filename}
          </Button>
        </>
      }
    >
      <TextArea label={`Contents of ${filename}`} code readOnly rows={14} value={text} onChange={() => {}} onFocus={(e) => e.target.select()} />
      <p style={{ marginTop: 8, color: "var(--ink-2)", fontSize: "var(--fs-12)" }}>If no file appears, this page is not allowed to save files. Copy the text instead.</p>
    </Dialog>
  );
}
