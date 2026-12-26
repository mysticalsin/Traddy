import { CaretDoubleRight } from "@phosphor-icons/react/CaretDoubleRight";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { Pause } from "@phosphor-icons/react/Pause";
import { Play } from "@phosphor-icons/react/Play";
import { SkipForward } from "@phosphor-icons/react/SkipForward";
import { type CSSProperties, useState } from "react";
import type { StopOn } from "@/api";
import { Button, ConfirmDialog, IconButton, Segmented, Select } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDuration, formatTime, zonedParts, zoneName } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { isHidden } from "@/lib/session";
import { useDisplayZone } from "@/shell/status";
import { useDeskKeys } from "./keys";
import s from "./Transport.module.css";
import type { Desk } from "./types";
import { TF_MIN } from "./words";

const SPEEDS = [1, 5, 20, 60, 500, 5000];
const QUARTER = 15 * 60_000;

/** Weekday, date and time of the session clock. A blind session shows only the time. */
function Clock({ at, zone, blind }: { at: number; zone: string; blind: boolean }) {
  return (
    <time className={cx(s.clock, "num")} dateTime={blind ? undefined : new Date(at).toISOString()}>
      <b>{formatTime(at, zone)}</b>
      <span>
        {blind ? "Date hidden" : `${zonedParts(at, zone).weekday} ${formatDate(at, zone)}`} {zoneName(zone, at)}
      </span>
    </time>
  );
}

/** Moves a replay: play, step, look for the next event, and a scrubber. A live session only shows its clock. */
export function Transport({ desk }: { desk: Desk }) {
  const { view, playing, atEnd, readOnly } = desk;
  const zone = useDisplayZone();
  const meta = view?.meta;
  const replay = meta?.kind === "replay";
  const stuck = !replay || readOnly || atEnd;
  const base = desk.baseTf ? TF_MIN[desk.baseTf] : undefined;

  const quarter = () => {
    if (!meta || base === undefined) return;
    // To the close of the 15-minute bar that is open now, or of the next one when the clock is on its edge.
    const left = QUARTER - (meta.clock % QUARTER);
    desk.step(Math.max(1, Math.round(left / (base * 60_000))));
  };
  const toggle = () => (playing ? desk.pause() : desk.play());

  useDeskKeys(
    replay && !readOnly
      ? [
          { combo: "space", label: "Play or pause", group: "Desk", run: () => (playing || !stuck) && toggle() },
          { combo: "arrowright", label: "Step one bar", group: "Desk", run: () => !stuck && desk.step(1) },
          { combo: "shift+arrowright", label: "Step to the next 15-minute close", group: "Desk", run: () => !stuck && quarter() },
          { combo: "n", label: "Run to the next event", group: "Desk", run: () => !stuck && !playing && desk.nextEvent() },
        ]
      : [],
  );

  if (!view || !meta) return <div className={s.root} aria-hidden />;
  const icon = { weight: "light", size: 16, "aria-hidden": true } as const;
  const why = readOnly ? "This session is over. Its record can be read, not changed." : atEnd ? "The last bar is on the chart. Finish the session to settle it." : null;

  const note = why ?? (playing ? "" : (view.paused_on ?? ""));

  if (!replay)
    return (
      <div className={s.root} role="group" aria-label="Session clock">
        <LiveNote clock={meta.clock} over={readOnly} />
        <span className={s.spacer} />
        <Clock at={meta.clock} zone={zone} blind={isHidden(meta)} />
      </div>
    );

  return (
    <div className={s.root} role="group" aria-label="Replay controls">
      <Button variant={playing ? "secondary" : "primary"} disabled={stuck && !playing} icon={playing ? <Pause {...icon} weight="fill" /> : <Play {...icon} weight="fill" />} aria-keyshortcuts="Space" onClick={toggle}>
        <span className={s.playWord}>{playing ? "Pause" : "Play"}</span>
      </Button>
      <span className={s.steps}>
        <IconButton label="Step one bar" shortcut="arrowright" disabled={stuck} icon={<CaretRight {...icon} />} onClick={() => desk.step(1)} />
        <IconButton label="Step to the next 15-minute close" shortcut="shift+arrowright" disabled={stuck || base === undefined} icon={<CaretDoubleRight {...icon} />} onClick={quarter} />
        <IconButton label="Run to the next event" shortcut="n" disabled={stuck || playing} icon={<SkipForward {...icon} />} onClick={desk.nextEvent} />
      </span>
      <span className={s.speed}>
        <Segmented
          label="Bars per second"
          size="sm"
          value={String(SPEEDS.includes(desk.speed) ? desk.speed : 5)}
          onChange={(v) => desk.setSpeed(Number(v))}
          options={SPEEDS.map((n) => ({ value: String(n), label: `${n < 1000 ? n : `${n / 1000}k`}×` }))}
        />
      </span>
      <span className={s.stop}>
        <Select<StopOn>
          label="Pause by itself"
          value={desk.stopOn}
          onChange={desk.setStopOn}
          options={[
            { value: "proposal", label: "Pause on proposals" },
            { value: "any_event", label: "Pause on every event" },
            { value: "nothing", label: "Never pause" },
          ]}
        />
      </span>
      <div className={s.track}>
        <Scrubber desk={desk} zone={zone} />
        {/* The line keeps its height when empty, so a pause never moves the charts. */}
        <p className={s.why} role="status" title={note}>
          {note}
        </p>
      </div>
      <Clock at={meta.clock} zone={zone} blind={isHidden(meta)} />
    </div>
  );
}

function LiveNote({ clock, over }: { clock: number; over: boolean }) {
  const now = useNow(1000);
  return <span className={s.live}>{over ? "This live session is over." : `Following a live file. Newest bar ${formatDuration(Math.max(0, now - clock))} ago.`}</span>;
}

function Scrubber({ desk, zone }: { desk: Desk; zone: string }) {
  const { view } = desk;
  const [at, setAt] = useState<number | null>(null);
  const [back, setBack] = useState<{ to: number; orders: number; trades: number } | null>(null);
  if (!view) return null;
  const { meta } = view;
  const end = meta.end_at;
  // A blind session must not show how much is left.
  if (end == null || desk.baseTf === undefined)
    return <span className={cx(s.count, "num")}>{meta.bars_done.toLocaleString("en-US")} bars played</span>;

  const step = TF_MIN[desk.baseTf] * 60_000;
  const value = at ?? meta.clock;
  const share = end > meta.start_at ? (value - meta.start_at) / (end - meta.start_at) : 1;
  const go = () => {
    if (at === null || at === meta.clock) return setAt(null);
    const orders = view.orders.filter((o) => o.created_at > at).length;
    const trades = view.trades.filter((t) => t.exit_at > at || t.entry_at > at).length;
    if (at < meta.clock && orders + trades > 0) return setBack({ to: at, orders, trades });
    desk.seek(at);
    setAt(null);
  };
  const off = desk.readOnly;
  return (
    <span className={s.scrub}>
      <input
        type="range"
        className={s.range}
        style={{ "--at": Math.min(1, Math.max(0, share)) } as CSSProperties}
        aria-label="Session clock position"
        aria-valuetext={`${formatDate(value, zone)} ${formatTime(value, zone)}`}
        min={meta.start_at}
        max={end}
        step={step}
        value={value}
        disabled={off}
        onPointerDown={desk.pause}
        onChange={(e) => setAt(Number(e.target.value))}
        onPointerUp={go}
        onKeyUp={(e) => (e.key.startsWith("Arrow") || e.key.startsWith("Page") || e.key === "Home" || e.key === "End") && go()}
        onBlur={() => back === null && setAt(null)}
      />
      {at !== null && (
        <output className={cx(s.bubble, "num")} style={{ "--at": Math.min(1, Math.max(0, share)) } as CSSProperties}>
          {formatDate(at, zone)} {formatTime(at, zone)}
        </output>
      )}
      <ConfirmDialog
        open={back !== null}
        onClose={() => {
          setBack(null);
          setAt(null);
        }}
        onConfirm={() => {
          if (back) desk.seek(back.to);
          setBack(null);
          setAt(null);
        }}
        danger
        title="Go back and drop what came after?"
        cancelLabel="Stay here"
        confirmLabel="Go back"
      >
        <p>
          {back &&
            `Going back to ${formatDate(back.to, zone)} ${formatTime(back.to, zone)} removes ${plural(back.orders, "order")} and ${plural(back.trades, "trade")} made after it.`}
        </p>
      </ConfirmDialog>
    </span>
  );
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
