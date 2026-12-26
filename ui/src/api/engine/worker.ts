import { EngineHost } from "./host";
import type { FromWorker, ToWorker } from "./messages";

/* The engine's own thread. It loads nothing itself: the page hands over the compiled engine, so this file also works
   when it is started from text inside a page that may not open other files. */

const page = self as unknown as { postMessage(m: FromWorker): void; onmessage: ((e: MessageEvent<ToWorker>) => void) | null };
let host: EngineHost | null = null;

page.onmessage = ({ data }) => {
  if (data === "flush") void host?.flush();
  else if (data === "close") void (host?.close() ?? Promise.resolve()).then(() => page.postMessage("closed"));
  else if ("start" in data) {
    host = new EngineHost(data.start, {
      ready: (ready) => page.postMessage({ ready }),
      ownWork: () => page.postMessage("ownWork"),
      takenOver: () => page.postMessage("takenOver"),
    });
  } else {
    const { id, request } = data;
    void host?.handle(request, (answer) => page.postMessage({ id, answer }));
  }
};
page.postMessage("hello");
