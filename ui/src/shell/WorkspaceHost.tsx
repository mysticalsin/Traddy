import { Component, type ComponentType, lazy, type ReactNode, Suspense, useState } from "react";
import { useUnanswered } from "@/api";
import { Button, EmptyState, ErrorState, errorText, SkeletonLines, Workspace } from "@/kit";
import { ROUTES } from "@/routes";
import { go, type Place } from "./router";
import s from "./Shell.module.css";

const modules = import.meta.glob<{ default: ComponentType }>("../workspaces/*/index.tsx");
const cache = new Map<string, ComponentType>();

/** Fetches every place ahead of time, one after the other so that the open one stays quick. */
export async function fetchPlaces(): Promise<void> {
  // One that cannot be fetched now is asked for again, and explained, when it is opened.
  for (const importer of Object.values(modules)) await importer().catch(() => undefined);
}

function load(place: Place, fresh: boolean): ComponentType | null {
  const importer = modules[`../workspaces/${place}/index.tsx`];
  if (!importer) return null;
  let view = fresh ? undefined : cache.get(place);
  if (!view) {
    view = lazy(importer);
    cache.set(place, view);
  }
  return view;
}

const titleOf = (place: Place) => ROUTES.find((r) => r.id === place)?.label ?? (place === "charts" ? "Chart gallery" : "Interface kit");

/** Keeps one workspace's crash away from the rest of the shell. */
class Boundary extends Component<{ title: string; onReload: () => void; children: ReactNode }, { error: unknown }> {
  state: { error: unknown } = { error: null };
  static getDerivedStateFromError(error: unknown) {
    return { error: error ?? new Error("Unknown error") };
  }
  render() {
    if (this.state.error === null) return this.props.children;
    return (
      <Workspace title={this.props.title} padded>
        <ErrorState
          title={`${this.props.title} stopped working`}
          detail={`The rest of Traddy is still running. The reason given was: ${errorText(this.state.error)}`}
          action={
            <>
              <Button variant="primary" onClick={this.props.onReload}>
                Reload {this.props.title}
              </Button>
              <Button onClick={() => window.location.reload()}>Reload Traddy</Button>
            </>
          }
        />
      </Workspace>
    );
  }
}

function Opening() {
  useUnanswered(true);
  return (
    <div className={s.loading}>
      <SkeletonLines lines={5} />
    </div>
  );
}

function Host({ place }: { place: Place }) {
  const [attempt, setAttempt] = useState(0);
  const [View, setView] = useState(() => load(place, false));
  const title = titleOf(place);
  if (!View)
    return (
      <Workspace title={title} padded>
        <EmptyState
          title={`${title} is not built`}
          reason={`This build has no folder ui/src/workspaces/${place}, so there is nothing to open here.`}
          action={<Button onClick={() => go("command")}>Open the command center</Button>}
        />
      </Workspace>
    );
  return (
    <Boundary
      key={attempt}
      title={title}
      onReload={() => {
        setView(() => load(place, true));
        setAttempt((n) => n + 1);
      }}
    >
      <Suspense fallback={<Opening />}>
        <View />
      </Suspense>
    </Boundary>
  );
}

/** Loads the workspace for a place and shows it. */
export function WorkspaceHost({ place }: { place: Place }) {
  return <Host key={place} place={place} />;
}
