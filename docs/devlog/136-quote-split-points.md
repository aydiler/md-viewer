# Perf: long blockquotes lay out only the blocks near the viewport

**Status:** 🚧 In progress
**Branch:** `perf/quote-split-points`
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

## Tests

`tests/quote_split_points.rs` (10): a frame deep in a 1,500-block quote lays
out under 300 quoted events (4,450 on `main`); slices paint every text at one
pass's y and x; the bar covers the viewport, also 2 px below a boundary;
progressive measurement ends with the one-shot geometry (split points,
boundaries — exactly one per top-level block up to the nested quote —,
extent, headings), also after a resize and an edit; frame 1 stops inside the
quote; an edit that removes the quote leaves no boundaries; alerts and a
quote in a list item render as before; a quote in a footnote is not split.

Mutations, all caught: boundary at the row top, no footnote gate, frame not
reopened, bar inset on resume, split at depth 1, no resume in the measurer,
boundaries not cleared.

## Key Discoveries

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
- Pre-existing quirks kept as they are: inside a quote, `Start(Item)` sets
  `is_list_item`, which nothing clears until the next `process_event` after
  the quote (the following block is then laid out as an item flow); and the
  first `End(BlockQuote)`, a nested quote's, ends the outer quote's frame.

## Found on the way (also on `main`)

- **A slice that starts inside a footnote definition lays it out wrong:**
  split points are recorded inside footnote definitions, and the fresh pass
  does not know the newline rules the definition turned off. A long quote in
  a footnote showed it ("note quote 14" at 534 instead of 129).
