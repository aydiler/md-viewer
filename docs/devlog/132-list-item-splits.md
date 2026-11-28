# Feature: Long lists lay out only the items near the viewport

**Status:** ✅ Complete
**Branch:** `perf/list-item-splits` (PR #309)
**Date:** 2026-11-28

## Summary

A top-level list was one block for the viewport slice and for progressive
measurement. Split points were recorded only outside lists, tables and
blockquotes, because a slice starts from a fresh renderer with no list state.
So every frame with any part of a long list on screen laid out all of its
items: a 1 MB list cost 54 ms per frame and a 200 KB list 11 ms, against
0.4 ms for prose of the same size. The first frame also measured the whole
list, 0.5 s at 1 MB. Callgrind showed `List::start_item` running for every
item on every frame.

Now the measuring loop also records a split point between two items of a
top-level list, together with the state a pass needs to continue the list
there (`ScrollableCache::item_resumes`). A frame lays out only the items near
the viewport, and measurement can stop between items.

## Features

- [x] Split points between top-level items, with `ItemResume`
- [x] Slice and resumed measurement restore the list state
- [x] Tests: items started per frame, positions against one pass, progressive geometry, stale resumes
- [x] Measured before/after
- [x] Xvfb: document pane identical to main

## Results

Release builds, Xvfb, the block-walk probe (120 frames scrolling 120 px per
frame inside the block, from devlog 131's harness), `main` and the branch run
alternately, 3 rounds, load average about 2:

| document | main, per frame | branch, per frame | main, first frame | branch, first frame |
|---|---|---|---|---|
| one list, 200 KB | 9.9 ms | 0.3 ms | 126 ms | 37 ms |
| one list, 1 MB | 53.9 ms | 0.4 ms | 500 ms | 43 ms |
| prose, 1 MB (control) | 0.5 ms | 0.5 ms | 40 ms | 41 ms |

The 1 MB list is now measured over about 100 frames at 4 ms each instead of
in the first frame.

Xvfb, `main` against the branch on a 113 KB fixture (1,200 bullets with task
items, nested lists, code blocks and right-to-left items; 800 loose numbered
items starting at 7 with a heading in one; a footnote list): the document pane
is pixel-identical after opening, 80 wheel steps, 25 Page Downs, a find-bar
jump to a numbered item, a live edit that wraps that item onto three lines,
outline jumps to the heading inside an item and to the heading after the lists,
and a scrollbar track click.

Seen on the way, the same on `main`: a list item's second paragraph is drawn
on the item's first row, after its text, instead of below it.

## Key Discoveries

### A top-level item is already atomic in the outer loop

`Start(Item)` at depth 1 runs `item_list_wrapping`, which pulls the whole
item, nested lists included, out of the iterator (`delayed_events_list_item`)
and lays it out in its own flow. The outer loop's next event is either the
next item's `Start(Item)` or the list's `End(List)`. That makes the boundary
between items as clean as the one after a table, which is also consumed
whole: the split index is the peeked event.

The state that differs from a fresh renderer at that boundary:
- `List`: one level, the next number, and `has_list_begun` (whether
  `start_item` opens a new row first);
- the newline rules `should_start_newline` / `should_end_newline`, which the
  list turned off. They are recorded as they are, not assumed: a definition
  list or a footnote inside the item can change them;
- `should_not_start_newline_forced`, cleared after the document's first event.

Pending markers are empty: `End(Item)` flushes them.

### The boundary is the top of the next item's row

`start_item` opens the next item's row with a `"\n"` label before anything
else. The measuring loop now does that itself at the boundary
(`List::open_next_item_row`) and leaves `start_item` nothing to open, so the
layout is unchanged.

The first version recorded the boundary the way every other block does, with
`next_widget_position()`. Every slice starting at an item then painted 15 px
low. That position is the bottom of the new, empty row. Other blocks open
their own row with a leading newline, which in one pass lands on that empty
row and in a slice is skipped, so the two agree. An item has no leading
newline: it starts at the row's top, so the boundary records `cursor().top()`.

### Footnote lists need no exception

With the boundary at the row's bottom, the list inside a footnote definition
also came out 15 px off, and I first kept footnote lists whole. Its blocks share
rows: the footnote's paragraph ends mid-row, and a split point was already
recorded there before this change. With the row-top fix the footnote list
resumes like any other, so the exception was removed. A mutation that kept
it changed nothing.

### Stale resumes

`item_resumes` is cleared wherever `split_points` is. Without that, an edit
that turns a list into paragraphs can put a paragraph boundary at an old item
boundary's event index, and a slice starting there continues the list that is
gone: the paragraph lost its leading newline and painted 30 px high. The test
builds exactly that case (same event counts before each boundary).

## Architecture

```rust
// egui_commonmark_backend::pulldown
pub struct ScrollableCache {
    // ...
    pub item_resumes: BTreeMap<usize, ItemResume>,
}

pub struct ItemResume {
    pub current_number: Option<u64>,
    pub should_start_newline: bool,
    pub should_end_newline: bool,
}
```

- `run_events`: `item_boundary` = a top-level `Start(Item)` just processed, at
  depth 1, outside tables and blockquotes, with another `Start(Item)` next.
  Opens the row, records the split point at the row's top and the resume.
- `List::open_next_item_row`, `List::resumed_top_level`, `List::current_number`.
- `CommonMarkViewerInternal::restore_item_resume`, called by the viewport slice
  for its first event and by `measure_from_frontier` for the frontier's event.
- `list_items_started_for_test()`: thread-local count of `start_item` calls.

`ScrollableCache` gained a public field, so the fork's next release is a
minor bump (0.33.0).

## Testing

`tests/list_split_points.rs`, on a fixture with a tight bullet list (task
items, nested lists, code blocks, right-to-left items), a loose ordered list
starting at 7 with a heading in one item, and a list in a footnote:
- a frame deep inside the list starts fewer than 60 items;
- a slice starting inside the list paints every text where one pass from
  the top lays it out (within 1 pt), ordered markers included;
- measuring in steps ends with the one-shot split points, item resumes,
  extent and heading positions; also after a resize and an edit mid-list;
- the first frame stops measuring inside the list;
- an edit that removes the list forgets its item boundaries.

Mutations, each caught: the boundary at the row's bottom, no number restore,
no newline-rule restore, no restore in the measurer, no restore in the slice,
no clearing on invalidation.

## Future Improvements

- Nested lists stay inside their top-level item: one item with thousands of
  sub-items is still laid out whole.
- Blockquotes are still one block (20 ms per frame at 1 MB).
- The 1 MB table's remaining per-frame cost (`parse_table`).
