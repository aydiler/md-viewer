# Feature: Split points between the nested items of one list item

**Status:** 🚧 In Progress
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

All list test files pass (list_split_points, list_item_paragraphs,
list_marker_alignment, nested_item_split_points). Still to do: full suites,
mutations, Xvfb pixel comparison, docs, PR.
