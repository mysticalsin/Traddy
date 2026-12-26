import { useEffect, useRef, useState } from "react";
import { useAction, useQuery } from "@/api";
import type { Attachment } from "@/api/types/Attachment";
import type { Trade } from "@/api/types/Trade";
import { Button, ConfirmDialog, Dialog, errorText, FileDrop, Skeleton, toast } from "@/kit";
import { formatBytes } from "@/lib/format";
import s from "./Detail.module.css";

const KINDS: Record<string, string> = { ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".webp": "image/webp", ".gif": "image/gif" };
const LIMIT = 5_000_000;

function toBase64(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

export function Screenshots({ trade: t }: { trade: Trade }) {
  const attach = useAction("journal.attach");
  const [open, setOpen] = useState<Attachment | null>(null);

  const add = async (files: { name: string; mime: string; bytes: Uint8Array }[]) => {
    let ok = 0;
    for (const f of files) if (await attach.run({ trade_id: t.id, name: f.name, mime: f.mime, base64: toBase64(f.bytes) })) ok += 1;
    if (ok > 0) toast(ok === 1 ? "Screenshot added" : `${ok} screenshots added`, "done");
  };
  const latest = useRef(add);
  latest.current = add;
  // A picture on the clipboard belongs to the trade that is open, wherever the caret is.
  useEffect(() => {
    const paste = (e: ClipboardEvent) => {
      const images = [...(e.clipboardData?.files ?? [])].filter((f) => Object.values(KINDS).includes(f.type));
      if (images.length === 0) return;
      e.preventDefault();
      const big = images.find((f) => f.size > LIMIT);
      if (big) return void toast(`That picture is ${formatBytes(big.size)}. The limit is ${formatBytes(LIMIT)}.`, "warn");
      void Promise.all(images.map(async (f) => ({ name: f.name || "Pasted picture", mime: f.type, bytes: new Uint8Array(await f.arrayBuffer()) }))).then((x) => latest.current(x));
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, []);

  return (
    <>
      <h3 className={s.sectionTitle}>Screenshots</h3>
      {t.screenshots.length > 0 && (
        <div className={s.shots}>
          {t.screenshots.map((a) => (
            <Shot key={a.id} tradeId={t.id} shot={a} onOpen={() => setOpen(a)} />
          ))}
        </div>
      )}
      <FileDrop
        as="bytes"
        multiple
        label={attach.busy ? "Adding the picture" : "Paste a picture, drop it here, or choose a file"}
        hint="PNG, JPEG, WebP or GIF, up to 5 MB each"
        accept={Object.keys(KINDS)}
        maxBytes={LIMIT}
        onFiles={(files) => void add(files.map((f) => ({ name: f.name, mime: KINDS[f.name.slice(f.name.lastIndexOf(".")).toLowerCase()] ?? "image/png", bytes: f.content })))}
      />
      {attach.error && (
        <p className={s.loss} role="alert" style={{ marginTop: 8 }}>
          The picture was not added. {errorText(attach.error)}
        </p>
      )}
      {open && <Large tradeId={t.id} shot={open} onClose={() => setOpen(null)} />}
    </>
  );
}

const usePicture = (tradeId: string, id: string) => {
  const q = useQuery("journal.attachment", { trade_id: tradeId, attachment_id: id }, { live: false });
  return { ...q, src: q.data && `data:${q.data.mime};base64,${q.data.base64}` };
};

function Shot({ tradeId, shot, onOpen }: { tradeId: string; shot: Attachment; onOpen: () => void }) {
  const p = usePicture(tradeId, shot.id);
  return (
    <button type="button" className={s.shot} onClick={onOpen} aria-label={`View ${shot.name} large`}>
      {p.src ? <img src={p.src} alt="" /> : p.error ? <span className={s.small}>Not readable</span> : <Skeleton width={90} />}
    </button>
  );
}

function Large({ tradeId, shot, onClose }: { tradeId: string; shot: Attachment; onClose: () => void }) {
  const p = usePicture(tradeId, shot.id);
  const detach = useAction("journal.detach");
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Dialog
        open
        onClose={onClose}
        width={1200}
        title={shot.name}
        footer={
          <>
            <Button onClick={() => setAsking(true)}>Remove screenshot</Button>
            <Button variant="primary" onClick={onClose}>
              Close
            </Button>
          </>
        }
      >
        {p.src ? <img className={s.large} src={p.src} alt={`Screenshot: ${shot.name}`} /> : p.error ? <p role="alert">The picture could not be read. {errorText(p.error)}</p> : <Skeleton />}
      </Dialog>
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        danger
        busy={detach.busy}
        title="Remove this screenshot?"
        confirmLabel="Remove screenshot"
        cancelLabel="Keep it"
        onConfirm={async () => {
          if ((await detach.run({ trade_id: tradeId, attachment_id: shot.id })) === undefined) return;
          onClose();
          toast("Screenshot removed", "done");
        }}
      >
        <p>The picture is deleted from the journal. The trade stays.</p>
        {detach.error && (
          <p className={s.loss} role="alert">
            {errorText(detach.error)}
          </p>
        )}
      </ConfirmDialog>
    </>
  );
}
