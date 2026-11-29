# Perf: long blockquotes lay out only the blocks near the viewport

**Status:** ✅ Complete
**Branch:** `perf/quote-split-points` (PR #313)
**Date:** 2026-11-29

## Summary

One huge blockquote cost 20 ms per frame at 1 MB and 3.5 ms at 200 KB while
any part of it was on screen, and its first frame took 0.39 s at 1 MB
(devlog 131's probe). `blockquote()` collected every event of the quote and
laid them all out inside one `egui::Frame` closure, and `run_events` recorded
no split point inside a quote, so the viewport slice laid out the whole quote
every frame and progressive measurement could not stop inside it.

## Fix

- **The quote's frame stays open across events.** `Frame::begin` /
  `Prepared::end` instead of `Frame::show` (which is exactly begin, add, end).
  `blockquote()` opens it (`open_quote_frame`) for a top-level quote that is
  no alert, outside list items and definitions (`nested_flows`), with the
  default newline rules (not inside a footnote definition). `process_event`
  then routes every event to `self.event` in the frame's content ui
  (`quote_event`), the same call `blockquote()` made for every collected
  event. `End(BlockQuote)` closes it, at the first one as `delayed_events`
  did, a nested quote's included.
- **Split points between the quote's top-level blocks:** a block end at depth
  0 inside the open quote, not before `End(BlockQuote)`. The boundary is the
  content ui's `next_widget_position`, the convention of a top-level
  paragraph boundary. The index goes into `ScrollableCache::quote_boundaries`.
- **Resuming:** the slice (after its spacing, which the frame inherits) and
  `measure_from_frontier` reopen the frame there (`resume_quote`); the
  measurer also stretches the content ui to the frontier's `min_rect_bottom`.
  A frontier inside a quote takes its row from the content ui.
- **The bar:** `paint_blockquote_bar` paints from `top + top_inset` to
  `bottom − bottom_inset`; the insets are 5 at the quote's real start and end
  and 0 where a pass begins or stops inside it, so the parts join.
- **Alerts:** `parsed_events` records quotes whose first text (joined as
  `parse_alerts` joins it) starts with `[!` (`alert_quote_starts`); they keep
  the collect-all path.
- **Leftover flags:** a list item or definition inside a quote sets
  `is_list_item` / `is_def_list_def`, which only the item and definition
  flows read and clear, and events inside a quote never reach them. `main`
  left them set, so the block after such a quote, and in practice the rest of
  the document, was laid out as one item flow with no split point in it.
  `quote_event` now clears them after each event.

## Tests

`tests/quote_split_points.rs` (11): a frame deep in a 1,500-block quote lays
out under 300 quoted events (4,450 on `main`); slices paint every text at one
pass's y and x; the bar covers the viewport, also 2 px below a boundary;
progressive measurement ends with the one-shot geometry (split points,
boundaries — exactly one per top-level block up to the nested quote —,
extent, headings), also after a resize and an edit; frame 1 stops inside the
quote; an edit that removes the quote leaves no boundaries; alerts and a
quote in a list item render as before; a quote in a footnote is not split;
the Xvfb document (a list and a nested quote inside the quote) measures in
steps to its one-pass geometry.

Mutations, all caught: boundary at the row top, no footnote gate, frame not
reopened, bar inset on resume, split at depth 1, no resume in the measurer,
leftover flags not cleared, boundaries not cleared.

## Measured

Release probe builds, Xvfb, `main` (2e1290e) and the branch (e1c80e3)
alternating, 3 rounds, load average 10–18 on 16 cores. Walk median per frame
and the first frame:

| document | main, per frame | branch, per frame | main, first frame | branch, first frame |
|---|---|---|---|---|
| one quote, 1 MB | 28.0–28.2 ms | 0.7–0.9 ms | 515–780 ms | 44–148 ms |
| one quote, 200 KB | 5.7–6.0 ms | 0.6–0.8 ms | 129–140 ms | 43–137 ms |
| prose 1 MB (control) | 0.9–1.0 ms | 0.9 ms | 50–55 ms | 47–52 ms |

The flag fix (cf9546c) only affects quotes that contain a list or definition,
which these fixtures do not.

## Verification

- Renderer suites with default features and with the app's feature set,
  backend unit tests, app tests, clippy (no new warnings),
  `visual-regression.sh` and `scroll-regression.sh`: all pass.
- Xvfb, `main` and the branch (cf9546c) on a 600-block quote with headings, a
  code block, a list, an RTL paragraph and a nested quote, followed by an
  alert and a quote in a list item. The document area is pixel-identical
  after opening, wheel scrolling, Page Down, an outline jump into the quote, a
  find jump into it and a live edit of a quoted paragraph.
- **One intended difference.** Because the quote contains a list, `main` lays
  out the rest of the document as one item flow (the leftover flag above),
  which adds blank space below the last paragraph: the extent is 30903.5 on
  `main` and 30838.4 on the branch in the app window, 20093.5 and 20078.5 at
  width 600. Every text after the quote sits at the same y on both (checked
  one pass from the top: the last quoted paragraph, the paragraph, alert,
  quote in an item, heading and closing paragraph after it). What changes is
  where the end of the document is: a scrollbar click, and a view scrolled
  to the bottom, land that much higher on `main`; the thumb is a few pixels
  different.

## Key Discoveries

- **The leftover flag broke the first version.** The Xvfb comparison's
  document (a list inside the quote, a nested quote near its end) measured
  differently in steps than in one pass: 607 split points against 583, the
  extent 15 pt apart. One pass carried `is_list_item` from the list to the
  quote's end and laid the rest of the document out as an item flow; a pass
  resuming after the list did not. Carrying the flag in the boundary was not
  enough: a split right after the quote then resumed without it, and a frame
  reopened mid-quote left the following flow 14 pt lower. Recording no
  boundary while the flag was set kept the layout but gave up splitting for
  the rest of any quote with a list in it. Clearing the flag inside the quote
  fixed all three. `measuring_the_mixed_quote_document_in_steps_ends_with_the_one_shot_geometry`
  pins it; the 1,500-block fixture had not shown it.

- The first set of tests passed every time, and three mutations went
  uncaught: restoring the newline rules did nothing (inside a top-level quote
  they are always the defaults), my viewports started more than 5 px below
  the slice's first boundary so a bar gap stayed off screen, and the nested
  quote had one paragraph, which never splits. The rules are now gated
  instead of restored, and the tests place the viewport 2 px below a boundary
  and give the nested quote two paragraphs.
- Counting painted texts does not show layout work: egui emits only the
  shapes of laid-out widgets that are visible. A counter of quoted events
  does (`quote_events_laid_out_for_test`).
- A pre-existing quirk kept as it is: the first `End(BlockQuote)`, a nested
  quote's, ends the outer quote's frame, and the outer quote's remaining
  blocks are laid out outside it.

## Found on the way (also on `main`)

- **A slice that starts inside a footnote definition lays it out wrong:**
  split points are recorded inside footnote definitions, and the fresh pass
  does not know the newline rules the definition turned off. A long quote in
  a footnote showed it ("note quote 14" at 534 instead of 129).
