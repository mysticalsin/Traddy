import { Keyboard } from "@phosphor-icons/react/Keyboard";
import { Moon } from "@phosphor-icons/react/Moon";
import { Power } from "@phosphor-icons/react/Power";
import { SidebarSimple } from "@phosphor-icons/react/SidebarSimple";
import { Sun } from "@phosphor-icons/react/Sun";
import { useEffect, useRef, useState } from "react";
import { anyUnanswered, useQuery } from "@/api";
import { errorText, Toaster, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { useMedia } from "@/lib/hooks";
import { type Hotkey, useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { setTheme, themeFromSettings, useTheme } from "@/lib/theme";
import { ROUTES } from "@/routes";
import { Tour } from "@/tour";
import { type Command, useCommands } from "./commands";
import { DialMark, ROUTE_ICONS } from "./icons";
import { Dock, Rail } from "./Nav";
import { Palette } from "./Palette";
import { go, usePlace } from "./router";
import s from "./Shell.module.css";
import { ShortcutSheet } from "./ShortcutSheet";
import { useShellStatus } from "./status";
import { Alerts, TopBar } from "./TopBar";
import { fetchPlaces, WorkspaceHost } from "./WorkspaceHost";

const PLACE_COMMANDS: readonly Command[] = ROUTES.map((r) => {
  const Icon = ROUTE_ICONS[r.icon];
  return { id: `go-${r.id}`, label: r.label, hint: r.blurb, combo: r.key, icon: <Icon weight="light" size={18} />, run: () => go(r.id) };
});
const PLACE_KEYS: readonly Hotkey[] = ROUTES.map((r) => ({ combo: r.key, label: r.label, group: "Places", run: () => go(r.id) }));

/** The longest a place stays out of sight. After that its own placeholders show that something is still being read. */
const SHOWN_WITHIN = 300;

/**
 * True until a place that was just opened has its first answers. They take a few milliseconds here, so the place appears
 * once and whole, and nothing in it is pushed down by a part that comes a moment later.
 */
function useArriving(place: string): boolean {
  const [arrived, setArrived] = useState<string>();
  useEffect(() => {
    const start = performance.now();
    let quiet = 0;
    let frame = requestAnimationFrame(function look() {
      // Three quiet frames, because one answer often leads to the next question.
      quiet = anyUnanswered() ? 0 : quiet + 1;
      if (quiet >= 3 || performance.now() - start > SHOWN_WITHIN) setArrived(place);
      else frame = requestAnimationFrame(look);
    });
    return () => cancelAnimationFrame(frame);
  }, [place]);
  return arrived !== place;
}

/** The frame around every workspace: navigation, top bar, palette, shortcuts and notices. */
export function Shell() {
  const place = usePlace();
  const theme = useTheme();
  const core = useShellStatus();
  const roomy = useMedia("(min-width: 1181px)");
  // Null until the trader decides; until then the rail follows the width of the window.
  const [narrowed, setNarrowed] = useStored<boolean | null>("rail", null);
  const collapsed = narrowed ?? !roomy;
  const [palette, setPalette] = useState(false);
  const [sheet, setSheet] = useState(false);
  const [release, setRelease] = useState(false);
  const main = useRef<HTMLElement>(null);
  const arriving = useArriving(place);

  // Inside the browser Traddy needs its web address only to load. After that it keeps working without a connection.
  const inBrowser = core.status?.host === "browser";
  useEffect(() => {
    if (inBrowser) void fetchPlaces();
  }, [inBrowser]);

  const first = useRef(true);
  useEffect(() => {
    document.title = `${ROUTES.find((r) => r.id === place)?.label ?? "Interface kit"} - Traddy`;
    // Moving to another place moves the reading position with it, but not on the first load.
    if (first.current) first.current = false;
    else main.current?.focus({ preventScroll: true });
  }, [place]);

  const saved = useQuery("settings.get", {}).data?.theme;
  useEffect(() => {
    if (saved) themeFromSettings(saved);
  }, [saved]);

  // A kill switch that fails must be loud wherever it was pressed from.
  useEffect(() => {
    if (core.killError) toast(`The kill switch did not change. ${errorText(core.killError)}`, "error");
  }, [core.killError]);

  const other = theme === "dark" ? "light" : "dark";
  const engaged = core.status?.kill.engaged ?? false;
  useHotkeys([
    ...PLACE_KEYS,
    { combo: "mod+k", label: "Command palette", group: "Everywhere", run: () => setPalette((o) => !o) },
    { combo: "mod+b", label: "Narrow or widen the navigation", group: "Everywhere", run: () => setNarrowed(!collapsed) },
    { combo: "?", label: "This list", group: "Everywhere", run: () => setSheet(true) },
  ]);
  useCommands("Actions", [
    {
      id: "kill",
      label: engaged ? "Release the kill switch" : "Engage the kill switch",
      keywords: "stop halt orders emergency",
      icon: <Power weight="light" size={18} />,
      run: () => (engaged ? setRelease(true) : void core.setKill(true, "Engaged from the command palette")),
    },
    {
      id: "theme",
      label: `Switch to the ${other} theme`,
      keywords: "appearance colour color mode",
      icon: other === "light" ? <Sun weight="light" size={18} /> : <Moon weight="light" size={18} />,
      run: () => setTheme(other),
    },
    { id: "keys", label: "Show keyboard shortcuts", keywords: "help keys", combo: "?", icon: <Keyboard weight="light" size={18} />, run: () => setSheet(true) },
    { id: "rail", label: collapsed ? "Widen the navigation" : "Narrow the navigation", keywords: "sidebar menu", combo: "mod+b", icon: <SidebarSimple weight="light" size={18} />, run: () => setNarrowed(!collapsed) },
  ]);
  useCommands("Places", PLACE_COMMANDS);

  return (
    <div className={cx(s.shell, collapsed && s.collapsed)}>
      <a
        className={s.skip}
        href="#main"
        onClick={(e) => {
          // The hash belongs to the router, so the jump is done by hand.
          e.preventDefault();
          main.current?.focus();
        }}
      >
        Skip to the workspace
      </a>
      <div className={s.brand} aria-hidden>
        <DialMark />
        {!collapsed && "Traddy"}
      </div>
      <TopBar core={core} openPalette={() => setPalette(true)} releaseOpen={release} setReleaseOpen={setRelease} />
      <Rail place={place} collapsed={collapsed} onToggle={() => setNarrowed(!collapsed)} />
      <Alerts core={core} onRelease={() => setRelease(true)} />
      <main ref={main} id="main" className={cx(s.main, arriving && s.arriving)} tabIndex={-1}>
        <WorkspaceHost place={place} />
      </main>
      <Dock place={place} />
      <Palette open={palette} onClose={() => setPalette(false)} />
      <ShortcutSheet open={sheet} onClose={() => setSheet(false)} />
      <Toaster />
      <Tour />
    </div>
  );
}
