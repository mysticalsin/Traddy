import { MagnifyingGlass } from "@phosphor-icons/react/MagnifyingGlass";
import { Moon } from "@phosphor-icons/react/Moon";
import { Power } from "@phosphor-icons/react/Power";
import { Sun } from "@phosphor-icons/react/Sun";
import { Warning } from "@phosphor-icons/react/Warning";
import { useState } from "react";
import type { SessionMeta } from "@/api/types/SessionMeta";
import { Button, Dialog, errorText, Field, IconButton, Kbd, ProvenanceTag, Tag, TextArea } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatDuration, formatRelative, formatTime, zoneName } from "@/lib/format";
import { useMedia, useNow } from "@/lib/hooks";
import { isHidden } from "@/lib/session";
import { setTheme, useTheme } from "@/lib/theme";
import { DialMark } from "./icons";
import s from "./Shell.module.css";
import { type ShellStatus, useDisplayZone } from "./status";

/** A live file this far behind the clock on the wall is called stale. */
const STALE_AFTER = 5 * 60_000;

function Session({ meta }: { meta: SessionMeta }) {
  const now = useNow(1000);
  const zone = useDisplayZone();
  const age = now - meta.clock;
  const live = meta.kind === "live";
  const stale = live && age > STALE_AFTER;
  return (
    <div className={s.session}>
      <span className={s.sessionName}>{meta.name || (live ? "Live file session" : "Replay session")}</span>
      <span className={s.wide}>
        <ProvenanceTag kind={meta.provenance} />
      </span>
      <span className={cx(s.clock, "num", stale && s.wide)} title={live ? "Newest bar known to the session" : "Replay clock. Everything after it is hidden."}>
        {/* A blind session hides which day it is. */}
        {isHidden(meta) ? `${formatTime(meta.clock, zone)} ${zoneName(zone, meta.clock)}, blind` : formatDateTime(meta.clock, zone)}
      </span>
      {meta.status !== "active" && <span className={cx(s.age, s.wide)}>{meta.status === "halted" ? "Halted" : "Finished"}</span>}
      <span className={cx(s.age, "num", stale ? s.ageStale : s.wide)}>{live ? `${stale ? "Stale, " : ""}data ${formatDuration(Math.max(0, age))} old` : "Replay, future hidden"}</span>
    </div>
  );
}

function NoSession({ status, error }: Pick<ShellStatus, "status" | "error">) {
  const now = useNow(1000);
  const zone = useDisplayZone();
  const narrow = useMedia("(max-width: 720px)");
  return (
    <div className={s.session}>
      <span className={s.quietText}>{status ? "No session open" : error ? "Engine not reachable" : "Connecting"}</span>
      <span className={cx(s.clock, "num")}>{formatDateTime(now, zone, !narrow)}</span>
    </div>
  );
}

/** Engages at once. Releasing opens a dialog and needs a reason, which is logged. */
function KillSwitch({ status, setKill, busy, killError, open, setOpen }: ShellStatus & { open: boolean; setOpen: (open: boolean) => void }) {
  const [reason, setReason] = useState("");
  const [missing, setMissing] = useState(false);
  const narrow = useMedia("(max-width: 720px)");
  const engaged = status?.kill.engaged ?? false;
  const icon = <Power weight="light" size={16} aria-hidden />;
  const press = () => (engaged ? setOpen(true) : void setKill(true, "Engaged from the top bar"));
  const release = async () => {
    if (reason.trim() === "") return setMissing(true);
    if (!(await setKill(false, reason.trim()))) return;
    setReason("");
    setMissing(false);
    setOpen(false);
  };
  const name = engaged ? "Release kill switch" : "Kill switch";
  const shared = { variant: engaged ? ("danger" as const) : ("secondary" as const), busy, disabled: !status, onClick: press };
  return (
    <>
      {narrow ? (
        <IconButton label={engaged ? name : "Engage kill switch"} icon={icon} {...shared} />
      ) : (
        <Button icon={icon} title={engaged ? undefined : "Stops every new order at once"} aria-label={engaged ? name : "Engage kill switch"} {...shared}>
          {engaged ? "Kill switch on" : "Kill switch"}
        </Button>
      )}
      <Dialog
        open={open}
        onClose={() => setOpen(false)}
        title="Release the kill switch"
        width={440}
        footer={
          <>
            <Button onClick={() => setOpen(false)}>Keep it engaged</Button>
            <Button variant="primary" busy={busy} onClick={release}>
              Release kill switch
            </Button>
          </>
        }
      >
        <p style={{ marginBottom: 16, color: "var(--ink-2)" }}>New paper orders become possible again. Your reason is written to the audit log.</p>
        <Field label="Why is it safe to release?" error={missing && reason.trim() === "" ? "Write a reason first. It can be short." : killError && errorText(killError)}>
          <TextArea data-autofocus rows={3} value={reason} onChange={setReason} />
        </Field>
      </Dialog>
    </>
  );
}

export function TopBar({ core, openPalette, releaseOpen, setReleaseOpen }: { core: ShellStatus; openPalette: () => void; releaseOpen: boolean; setReleaseOpen: (open: boolean) => void }) {
  const theme = useTheme();
  const { status, error } = core;
  return (
    <header className={s.top}>
      <a className={s.phoneMark} href="#command" aria-label="Traddy, open the command center">
        <DialMark />
      </a>
      <Tag tone="strong">Paper</Tag>
      {status?.active_session ? <Session meta={status.active_session} /> : <NoSession status={status} error={error} />}
      <div className={s.tools}>
        <button type="button" className={s.find} aria-label="Find, open the command palette" aria-keyshortcuts="Control+K Meta+K" onClick={openPalette}>
          <MagnifyingGlass weight="light" size={16} aria-hidden />
          <span>Find</span>
          <span className={cx(s.wide, s.keep)} aria-hidden>
            <Kbd combo="mod+k" />
          </span>
        </button>
        <IconButton
          label={theme === "dark" ? "Use the light theme" : "Use the dark theme"}
          icon={theme === "dark" ? <Sun weight="light" size={18} /> : <Moon weight="light" size={18} />}
          onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
        />
        <KillSwitch {...core} open={releaseOpen} setOpen={setReleaseOpen} />
      </div>
    </header>
  );
}

/** Strips under the top bar for things that change what the trader may do. */
export function Alerts({ core, onRelease }: { core: ShellStatus; onRelease: () => void }) {
  const now = useNow(10_000);
  const { status, error } = core;
  const kill = status?.kill;
  const notes = [
    ...(error ? [`Nothing on screen is current. ${errorText(error)}`] : []),
    ...(status && !status.audit_ok ? ["The audit log failed its integrity check. Open Preferences to see where."] : []),
    // The strip above already says it, with the time, the reason and the button.
    ...(status?.warnings ?? []).filter((w) => !(kill?.engaged && w.startsWith("The kill switch"))),
  ];
  return (
    <div className={s.alerts} role="status">
      {kill?.engaged && (
        <div className={cx(s.alert, s.alertStop)}>
          <Power weight="light" size={18} aria-hidden />
          <span>
            Kill switch engaged{kill.since ? ` ${formatRelative(kill.since, now)}` : ""}. No new order is accepted.{kill.reason ? ` Reason: ${kill.reason.replace(/\.$/, "")}.` : ""}
          </span>
          <Button size="sm" variant="danger" onClick={onRelease}>
            Release
          </Button>
        </div>
      )}
      {notes.map((n) => (
        <div key={n} className={s.alert}>
          <Warning weight="light" size={18} aria-hidden />
          <span>{n}</span>
        </div>
      ))}
    </div>
  );
}
