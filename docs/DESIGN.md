# Traddy design system

## The idea

A chronograph. Black dial, white indices, hairline ticks, one hand moving. Most of trading is waiting, so
the interface makes waiting feel deliberate. "Wait" is the most common thing Traddy says, and it gets the
best typography in the product.

## Rules

1. **The decision comes first.** Each screen opens with the one thing the trader needs to know, set large.
   Everything else supports it.
2. **Colour is an alarm.** Gains are plain ink. Losses and breached limits are `--danger`, always with a
   minus sign, a down mark or a word. Stale or unverified things are `--warn` with a word. Nothing else in
   the shell has a hue. Chart colours are separate (see "Charts").
3. **Hairlines, not cards.** Panels share 1px lines. No drop shadows except on overlays, no gradients, no
   glows, no coloured side bars. Corner radius is 3px.
4. **One family, three widths.** Archivo expanded (`font-stretch: var(--stretch-title)`) for titles and state
   words, normal for reading, narrow with tabular figures for data. No second typeface, no monospace
   except in code editors.
5. **Every number says where it came from.** A provenance tag (Synthetic, Imported, Live file, Paper), a
   sample size where a statistic is shown, and an as-of time where it can go stale.
6. **Sentence case.** No tracked capitals, no emoji, no exclamation marks, no slogans.
7. **Hands move, things do not bounce.** 90 to 260 ms, `--ease`. Nothing moves under reduced motion.
8. **Dense but calm.** Table rows 30px, controls 32px, panel padding 12 to 16px.
9. **Four states, always designed.** Loading shows skeleton lines. Empty says what belongs here, why it is
   empty and offers one action. Error says what failed and what to do. Stale shows its age in amber.
10. **The keyboard reaches everything.** Focus is a 2px ring with a 2px gap. `?` lists shortcuts, `Cmd/Ctrl K`
    opens the command palette, number keys switch workspace.
11. **Plain verbs.** "Approve", "Load data", "Cancel order". Buttons say what happens. Errors say what
    happened and how to fix it.

## Signature elements

- **Market dial.** A 24-hour ring with the Asia, London and New York sessions as arcs, news as ticks and one
  hand for now. The decision word sits in the centre.
- **Wave rail.** A graduated scale of the wave states, from Unknown to Paper proposal, with the current
  state marked and the time each state was reached. Same component on every screen that shows a wave.
- **Evidence ledger.** Two columns, for and against, one row per independent evidence group.
- **Hidden future.** In replay the area right of the clock is a hatched curtain that says the future is hidden.

## Tokens

`ui/src/styles/tokens.css` holds every colour, size and duration. Components never use raw values.

## Charts

Candle and overlay colours come from a `ChartProfile`, not from the shell theme. The built-in profile is
neutral and labelled provisional until the trader imports their own.

## Accessibility

Text contrast is at least 4.5:1 and control edges 3:1 in both themes. Every chart has a text or table
equivalent. Every control has a name. Nothing depends on colour alone.
