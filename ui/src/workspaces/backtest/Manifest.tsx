import { useQuery } from "@/api";
import { Button, Dialog, errorText, ErrorState, ExportDialog, SkeletonLines } from "@/kit";

/** Everything needed to repeat the experiment, as text to keep or send. */
export function Manifest({ id, open, onClose }: { id: string; open: boolean; onClose: () => void }) {
  const file = useQuery("research.manifest", { id }, { enabled: open });
  if (!open) return null;
  if (file.data) return <ExportDialog open onClose={onClose} title="Export the manifest" filename={file.data.name} mime={file.data.mime} text={file.data.content} />;
  return (
    <Dialog open onClose={onClose} title="Export the manifest" footer={<Button onClick={onClose}>Close</Button>}>
      {file.error ? <ErrorState title="The manifest could not be written" detail={errorText(file.error)} onRetry={file.refetch} /> : <SkeletonLines lines={6} />}
    </Dialog>
  );
}
