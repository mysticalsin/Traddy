import { useState } from "react";
import { useQuery } from "@/api";
import { errorText, ErrorState, Select, SkeletonLines, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { readStored, writeStored } from "@/lib/storage";
import { useCommands } from "@/shell/commands";
import { About } from "./About";
import { Audit } from "./Audit";
import { DataBackup } from "./DataBackup";
import { Display } from "./Display";
import { useDraftKeys } from "./draft";
import { Limits } from "./RiskLimits";
import { missingLimits } from "./limits";
import { Models } from "./Models";
import { Paper } from "./Paper";
import { Performance } from "./Performance";
import s from "./preferences.module.css";
import { sectionFrom, SECTIONS, type SectionId } from "./sections";
import { Tools } from "./Tools";

/** Sections that show or change saved settings, so they wait for them. */
const NEEDS_SETTINGS: ReadonlySet<SectionId> = new Set(["limits", "paper", "display"]);

export default function Preferences() {
  const [section, setSection] = useState<SectionId>(() => sectionFrom(readStored("preferences:section", "limits")) ?? "limits");
  /** The kind of entry another section asked to see. */
  const [auditKind, setAuditKind] = useState<string>();
  const settings = useQuery("settings.get", {});
  const status = useQuery("system.status", {});
  const drafts = useDraftKeys();

  const open = (id: SectionId, kind?: string) => {
    setAuditKind(kind);
    setSection(id);
    writeStored("preferences:section", id);
  };
  const move = (by: number) => {
    const at = SECTIONS.findIndex((x) => x.id === section);
    open(SECTIONS[(at + by + SECTIONS.length) % SECTIONS.length]!.id);
  };
  useHandoff("preferences", (note) => {
    const id = sectionFrom(note.section);
    if (id) open(id);
  });
  useHotkeys([
    { combo: "]", label: "Next section", group: "Preferences", run: () => move(1) },
    { combo: "[", label: "Previous section", group: "Preferences", run: () => move(-1) },
  ]);
  useCommands(
    "Preferences",
    SECTIONS.map((x) => ({ id: x.id, label: `Open ${x.label.toLowerCase()}`, hint: x.blurb, keywords: "preferences settings", run: () => open(x.id) })),
  );

  /** A word beside a section that wants attention. */
  const note = (id: SectionId): { text: string; warn?: boolean } | null => {
    const missing = settings.data ? missingLimits(settings.data.limits).length : 0;
    if (drafts.has(id) || (id === "display" && drafts.has("name"))) return { text: "Unsaved" };
    if (id === "limits" && missing > 0) return { text: `${missing} missing`, warn: true };
    if (id === "audit" && status.data && !status.data.audit_ok) return { text: "Altered", warn: true };
    if (id === "data" && status.data && !status.data.storage_ok) return { text: "Not saving", warn: true };
    return null;
  };
  const host = status.data?.host;

  return (
    <Workspace title="Preferences" subtitle={SECTIONS.find((x) => x.id === section)?.blurb}>
      <div className={s.layout}>
        <nav className={s.nav} aria-label="Preference sections">
          <div className={s.pick}>
            <Select label="Section" value={section} onChange={(id) => open(id)} options={SECTIONS.map((x) => ({ value: x.id, label: `${x.label}${note(x.id) ? ` (${note(x.id)?.text.toLowerCase()})` : ""}` }))} />
          </div>
          <ul className={s.list}>
            {SECTIONS.map((x) => {
              const n = note(x.id);
              return (
                <li key={x.id}>
                  <button type="button" className={s.item} aria-current={x.id === section ? "true" : undefined} onClick={() => open(x.id)}>
                    <span>{x.label}</span>
                    {n && <span className={n.warn ? s.itemWarn : s.itemNote}>{n.text}</span>}
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>
        <div className={s.pane} key={`${section} ${auditKind ?? ""}`}>
          {NEEDS_SETTINGS.has(section) && !settings.data ? (
            <div className={s.waiting}>
              {settings.error ? <ErrorState title="Your preferences could not be read" detail={errorText(settings.error)} onRetry={settings.refetch} /> : <SkeletonLines lines={8} />}
            </div>
          ) : (
            <>
              {section === "limits" && settings.data && <Limits settings={settings.data} />}
              {section === "paper" && settings.data && <Paper settings={settings.data} />}
              {section === "display" && settings.data && <Display settings={settings.data} />}
              {section === "models" && <Models host={host} />}
              {section === "tools" && <Tools host={host} onAudit={(kind) => open("audit", kind)} />}
              {section === "audit" && <Audit startKind={auditKind} />}
              {section === "data" && <DataBackup />}
              {section === "performance" && <Performance />}
              {section === "about" && <About status={status.data} />}
            </>
          )}
        </div>
      </div>
    </Workspace>
  );
}
