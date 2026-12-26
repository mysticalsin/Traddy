export interface TourStep {
  title: string;
  text: string;
  /** What it points at. The first selector that matches something visible wins. */
  targets: readonly string[];
}

export const STEPS: readonly TourStep[] = [
  {
    title: "The decision comes first",
    text: "This is what Traddy says about the market right now. Most of the time it says Wait, and that is the point: a trade needs reasons, waiting does not.",
    targets: ['[data-tour="decision"]', 'main section[aria-label="Is there anything to do right now?"]'],
  },
  {
    title: "The dial shows the day",
    text: "One ring is 24 hours. The arcs are the Asia, London and New York sessions, the ticks are news releases, and the hand is now.",
    targets: ['[data-tour="dial"]', '[aria-label="Market dial"]'],
  },
  {
    title: "What is still missing",
    text: "Nothing can trade until every required line here is done. Each one says what is missing and takes you to the place that fixes it. Risk limits come first.",
    targets: ['[data-tour="readiness"]', 'section[aria-labelledby="path-title"]', '[aria-label="Readiness"]'],
  },
  {
    title: "The terminal is where you work",
    text: "Chart, evidence for and against, and paper orders, all on one clock. Press 2 to go there from anywhere.",
    targets: ['nav a[href="#terminal"]'],
  },
  {
    title: "The kill switch stops everything",
    text: "One press and no new order is accepted. Releasing it needs a reason, which goes into the audit log. Every order here is paper, and the switch works all the same.",
    targets: ['[aria-label="Engage kill switch"]', '[aria-label="Release kill switch"]'],
  },
];
