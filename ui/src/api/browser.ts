import { RpcError, type Transport } from "./client";
import { type Link, type LinkEvents, startLink } from "./engine/link";
import { hideNotice, type Reason, showNotice } from "./engine/notice";
import { loadEngine } from "./engine/parts";
import { Tabs } from "./engine/tabs";
import { refreshAll } from "./hooks";

const CLOSE_MS = 3_000;
const MAX_DEATHS = 3;

/** Runs the same engine inside this page, in a worker, with its data kept in this browser. */
export async function connectBrowser(): Promise<Transport> {
  const module = loadEngine();
  const tabs = new Tabs({ yield: () => pauseHere("moved") });
  let link: Promise<Link> | null = null;
  let deaths = 0;
  let locks: boolean | null = true;

  const events: LinkEvents = {
    ready(trouble) {
      if (locks === null && trouble === null) void warnAboutTabs();
    },
    ownWork: () => void askToKeep(),
    takenOver() {
      tabs.release();
      void pauseHere("unsure");
    },
    died() {
      deaths += 1;
      link = deaths < MAX_DEATHS ? startLink(module, events) : null;
    },
  };

  async function pauseHere(reason: Reason): Promise<void> {
    const old = link;
    link = null;
    showNotice(reason, takeOver);
    await (await old?.catch(() => null))?.close(CLOSE_MS);
  }

  async function takeOver(): Promise<void> {
    await tabs.takeOver();
    link = startLink(module, events);
    hideNotice();
    refreshAll();
  }

  // Without an engine there is nothing to own, so its failure is reported first.
  await module;
  locks = await tabs.claim();
  if (locks === false) showNotice("elsewhere", takeOver);
  else link = startLink(module, events);

  const flush = () => void link?.then((l) => l.flush(), () => undefined);
  addEventListener("pagehide", flush);
  document.addEventListener("visibilitychange", () => document.visibilityState === "hidden" && flush());

  return {
    host: "browser",
    async send(request) {
      if (link) return (await link).send(request);
      if (deaths >= MAX_DEATHS) throw new RpcError({ code: "offline", message: "Traddy's engine keeps stopping in this browser.", hint: "Reload the page. Everything saved before is still there." });
      throw new RpcError({ code: "elsewhere", message: "Traddy is open in another tab, and one tab at a time works with your data.", hint: "Choose \"Use Traddy here\" to continue in this tab." });
    },
  };
}

/** Asks the browser not to clear Traddy's data by itself. Only once there is something worth keeping. */
async function askToKeep(): Promise<void> {
  try {
    if (!(await navigator.storage.persisted())) await navigator.storage.persist();
  } catch {
    // Nothing is lost: the data is kept until the browser needs the space.
  }
}

async function warnAboutTabs(): Promise<void> {
  const { toast } = await import("@/kit/overlays/Toast");
  toast("This browser cannot tell Traddy when it is open twice. Use one tab at a time, or the older one stops saving.", "warn");
}
