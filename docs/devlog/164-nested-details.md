# Feature: `<details>` inside list items and blockquotes

**Status:** ✅ Complete
**Branch:** `feature/nested-details` (PR #347)
**Date:** 2026-11-30

## Summary

Follow-up to devlog 152 (#338). A `<details>` block inside a list item or a
blockquote showed as raw HTML; only top-level ones opened and closed. Agent
output nests them often: a step of a list with its log folded under it. They
now work there too, with the same summary row, click, find-bar and outline
reveal, and state kept across a reload.

Still plain HTML: `<details>` in table cells (inline HTML there, not an HTML
block), in footnote and definition bodies, and a region in a quote laid out
whole whose body holds a nested quote (see below).

## How

### Pairing per container

`DetailsCollector` paired the HTML blocks at depth 0. It now keeps a stack of
containers: a list item of a list that is a child block of the innermost
container, or a blockquote that is one. An HTML block is collected when it is
a child block of the innermost container (or of the document), tagged with
it, and `finish` pairs each container's blocks on their own (`pair_blocks`,
unchanged rules, into one shared `Pairing`). A region therefore never crosses
a container's edge: its body's events lie inside the item or quote, so a
closed body is skipped with `nth` in whatever stream lays the container out.

`Pairing::finish` then:

- gives a region with no parent from its own container the innermost region
  whose body holds it, so a jump into a region in an item inside another
  region opens both (`regions_holding` sorts by that chain);
- keys regions by summary and occurrence in document order, across all
  containers;
- sorts and dedups the hidden tag spans.

### Renderer dispatch

- **List items** already lay their events out through `process_event` (an
  open top-level item through `item_event`, nested items through
  `item_list_wrapping`), whose `details_block` check now finds the units.
- **A top-level quote with its frame open** (`quote_event`) called
  `self.event` directly; it now hands a unit to `details_block` in the
  frame's ui first. The unit is balanced, so the quote's depth is unchanged.
- **Quotes laid out whole** (inside items, alerts) loop over the events
  `delayed_events` collected: `quote_events` dispatches units there.
  `delayed_events` stops at the first `End(BlockQuote)`, a nested quote's
  included, so a region whose body holds a nested quote can run past what was
  collected. `details_unit_within` dispatches a unit only when it and, closed,
  its body and bare closer fit in the events left; otherwise the block stays
  plain HTML.
- `details_unit_end` (the split point after a unit) is set only for a unit
  outside lists and quotes: inside them the unit is part of the block
  `run_events` is laying out, and its end is not that block's.
- In a tight list item the HTML block follows the item's text with no
  paragraph end between, so the summary row came out on the text's row
  ("Reproduced the failure ▸ Test output"). `details_block` starts a new row
  first when the cursor is not at the ui's left edge.

## Testing

- Backend: regions in a tight item, an item's first block, a nested item, a
  quote and a quote inside an item; blocks of different items or of the top
  level and a quote never pair; a footnote and a definition body stay plain
  (checked to hold HTML blocks that would pair at the top level); a region in
  an item inside another region has it as parent, and a target in the inner
  body opens both.
- Renderer `tests/details.rs`: in a list item, a nested item, a right-to-left
  item, a quote and a quote inside an item, a closed region shows its summary
  and not its body, a click opens and closes it, and a jump target inside it
  opens it; a region around a nested quote in a quote laid out whole stays
  HTML; slices and stepwise measurement lay a long document of nested
  regions out as one pass does.
- App: the find bar skips the tags of regions in items and quotes.
- Xvfb, an agent-style run log with regions in a tight item, a nested item
  and a quote: `main` shows the tags as text; the branch shows summary rows on
  their own lines, and clicking each opens its body under it.
  `scripts/scroll-regression.sh` and `scripts/visual-regression.sh` pass.
- Mutants: pairing at the top level only, no dispatch in the open quote, no
  fit check, and no new row in a tight item each fail these tests.

## Future Improvements

- Inline `<details>` (in a paragraph or a table cell), and footnote and
  definition bodies.
- A region in a quote laid out whole whose body holds a nested quote: lay
  such quotes out from the full event stream instead of `delayed_events`.
