# Feature: Split points between the nested items of one list item

**Status:** ✅ Complete
**Branch:** `perf/open-list-item`
**Date:** 2026-11-29

## Summary

Item 6 of the open-items plan. A top-level list item is laid out as one block:
`item_list_wrapping` collects all its events (`delayed_events_list_item`) and
lays them out in one wrapping flow (`scope_builder`). A document whose single
item holds thousands of nested items therefore lays out all of them on every
frame that shows any part of it. Measured on `main` (Xvfb, 30 frames of
scrolling):

| Document | Opening frame | Per frame while scrolling |
|---|---|---|
| One item, 2,518 nested items (200 KB) | 145 ms | 13.6 ms median |
| One item, 12,506 nested items (1 MB) | 588 ms | 79 ms median |
| Flat list, 1 MB | 43 ms | 0.36 ms |

## Plan

As #313 did for blockquotes (devlog 136):

- **Open item:** a left-to-right top-level item outside quotes, tables,
  footnotes and definitions keeps its flow open across events
  (`OpenItem`, a child `Ui` from `new_child`, closed with
  `advance_cursor_after_rect`, which is what `scope_builder` does). Its events
  are routed into the flow one at a time; nested items stay atomic (collected
  and laid out as today).
- **Boundaries:** between two nested items of the open item (list depth 2), the
  loop opens the next nested item's row (`open_next_item_row` in the flow) and
  records a split point with what a pass needs to resume there: both levels'
  next numbers, the newline rules and the flow's left edge relative to the
  column.
- **Top-level boundaries** (devlog 132) move from the item's `Start` to its
  `End`, since the item no longer consumes its events at `Start`.
- **Resume:** a slice or measuring pass that starts at such a boundary rebuilds
  the two-level list and reopens the flow at its left edge; a pass that stops
  inside the item closes the flow without ending the item.
- Right-to-left items keep the collected path.

## Results (probe builds, Xvfb, 3 runs; walk = 30 frames of scrolling)

| Document | `main` first frame / walk median | Branch first frame / walk median |
|---|---|---|
| One item, 2,518 nested (200 KB) | 165–451 ms / 17.7–19.5 ms | 50–95 ms / 0.6–0.7 ms |
| One item, 12,506 nested (1 MB) | 620–1131 ms / 87–102 ms | 48–103 ms / 0.4–0.8 ms |
| Flat list, 1 MB | 42–79 ms / 0.4–0.5 ms | 44–47 ms / 0.4–0.6 ms |

## Architecture

- `OpenItem { ui, flow_left }` and `open_item` on the renderer; `open_item_flow`
  (the rect and layout `item_list_wrapping` gives a collected item, from
  `new_child`), `close_item_flow` (`advance_cursor_after_rect`, the rest of
  what `scope_builder` does), `item_event` (routes an event into the flow; the
  first `End(Item)` that reaches it is the open item's own, since nested items
  are still collected whole).
- `item_just_closed`: the top-level boundary (devlog 132) is now recorded when
  an open item closes, not at a `Start(Item)` that consumed the item.
- `nested_item_boundary` in `run_events` and
  `ScrollableCache::nested_item_resumes` (`NestedItemResume`: both levels' next
  numbers, the newline rules, the flow's left edge); `resume_nested_item` and
  `List::resumed_nested` in the slice and measuring passes.
- Right-to-left top-level items, and items inside quotes, tables, footnotes or
  other flows, keep the collected path.

## Testing

- `tests/nested_item_split_points.rs`: a numbered outer list whose first item
  holds 400 nested items (tasks, wrapped text, a deeper level, code blocks, a
  closing paragraph), the second a numbered nested list starting at 3. Scrolling
  lays out fewer than 80 items per frame (`main`: 554); a slice starting inside
  the item paints every text at one pass's x and y, with both lists' markers in
  place; stepped measurement, also after a resize and an edit, ends with the
  one-shot split points, resumes, extent and heading positions. Three of the
  four fail on `main`.
- The existing list tests (`list_split_points`, `list_item_paragraphs`,
  `list_marker_alignment`) pass unchanged.
- Mutations caught: no nested boundary, the flow reopened at the column's left,
  the nested or the outer number lost, `item_just_closed` never set, the next
  row not opened at a boundary. Two are equivalent: not closing the flow when a
  measuring pass stops (the measuring child is dropped right after), and not
  extending the reopened flow down to the frontier's `min_rect_bottom` (the row
  opened at the boundary already reaches it).
- Suites: renderer (default and app features), app tests, clippy (no new
  warnings), `visual-regression.sh`, `scroll-regression.sh`.
- Xvfb against `main`: README, CHANGELOG, ARCHITECTURE, a 200 KB nested item
  and a 200 KB flat list are pixel-identical at the top, and the nested item
  after 40 and 200 wheel steps.

## Key Discoveries

- A probe build that shared `main`'s `target` directory (`CARGO_TARGET_DIR`)
  left `main`'s release build with a stale backend crate: it failed with
  "method `observe_image_size` is private" although the source had it public.
  `cargo clean --release -p egui_commonmark_backend_extended` fixed it.
