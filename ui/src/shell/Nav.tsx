import { DotsThree } from "@phosphor-icons/react/DotsThree";
import { SidebarSimple } from "@phosphor-icons/react/SidebarSimple";
import { useState } from "react";
import { Drawer, IconButton, Tooltip } from "@/kit";
import { cx } from "@/lib/cx";
import { useOpensPlace } from "@/lib/hotkeys";
import { ROUTES } from "@/routes";
import { ROUTE_ICONS } from "./icons";
import type { Place } from "./router";
import s from "./Shell.module.css";

type Route = (typeof ROUTES)[number];
const GROUPS = [...new Set(ROUTES.map((r) => r.group))].map((name) => ({ name, routes: ROUTES.filter((r) => r.group === name) }));
/** What a thumb can reach on the phone. Everything else is behind More. */
const DOCK: ReadonlyArray<[Route["id"], string]> = [
  ["command", "Desk"],
  ["terminal", "Terminal"],
  ["replay", "Replay"],
  ["journal", "Journal"],
];

function PlaceLink({ route, current, tip, onGo }: { route: Route; current: boolean; tip: boolean; onGo?: () => void }) {
  const Icon = ROUTE_ICONS[route.icon];
  const works = useOpensPlace(route.key);
  return (
    <Tooltip text={route.label} shortcut={works ? route.key : undefined} side="right" disabled={!tip}>
      <a href={`#${route.id}`} className={s.place} aria-current={current ? "page" : undefined} aria-label={tip ? route.label : undefined} aria-keyshortcuts={works ? route.key : undefined} onClick={onGo}>
        <Icon weight="light" size={18} aria-hidden />
        <span className={s.placeLabel}>{route.label}</span>
        {works && (
          <span className={cx(s.placeKey, "num")} aria-hidden>
            {route.key.toUpperCase()}
          </span>
        )}
      </a>
    </Tooltip>
  );
}

/** The left rail: every place, grouped, with its key. */
export function Rail({ place, collapsed, onToggle }: { place: Place; collapsed: boolean; onToggle: () => void }) {
  return (
    <nav className={s.nav} aria-label="Places">
      <div className={s.navList}>
        {GROUPS.map((g) => (
          <div key={g.name} className={s.navGroup} role="group" aria-label={g.name}>
            <div className={s.navHead} aria-hidden>
              {g.name}
            </div>
            {g.routes.map((r) => (
              <PlaceLink key={r.id} route={r} current={r.id === place} tip={collapsed} />
            ))}
          </div>
        ))}
      </div>
      <div className={s.navFoot}>
        <IconButton label={collapsed ? "Widen the navigation" : "Narrow the navigation"} shortcut="mod+b" icon={<SidebarSimple weight="light" size={18} />} onClick={onToggle} />
      </div>
    </nav>
  );
}

/** The phone's navigation: four places and a drawer with all of them. */
export function Dock({ place }: { place: Place }) {
  const [open, setOpen] = useState(false);
  const docked = DOCK.some(([id]) => id === place);
  return (
    <nav className={s.dock} aria-label="Main places">
      {DOCK.map(([id, short]) => {
        const Icon = ROUTE_ICONS[ROUTES.find((r) => r.id === id)!.icon];
        return (
          <a key={id} href={`#${id}`} className={s.dockItem} aria-current={id === place ? "page" : undefined}>
            <Icon weight="light" size={22} aria-hidden />
            {short}
          </a>
        );
      })}
      <button type="button" className={s.dockItem} aria-expanded={open} aria-current={docked ? undefined : "page"} onClick={() => setOpen(true)}>
        <DotsThree weight="light" size={22} aria-hidden />
        More
      </button>
      <Drawer open={open} onClose={() => setOpen(false)} title="Places" side="left" width={300}>
        <div className={s.drawerNav}>
          {GROUPS.map((g) => (
            <div key={g.name} className={s.navGroup} role="group" aria-label={g.name}>
              <div className={s.navHead} aria-hidden>
                {g.name}
              </div>
              {g.routes.map((r) => (
                <PlaceLink key={r.id} route={r} current={r.id === place} tip={false} onGo={() => setOpen(false)} />
              ))}
            </div>
          ))}
        </div>
      </Drawer>
    </nav>
  );
}
