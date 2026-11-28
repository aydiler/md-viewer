# Fix: a find-bar jump reaches a match deep inside a large table

**Status:** ✅ Complete
**Branch:** `fix/table-search-jump` (PR #312)
**Date:** 2026-11-28

## Summary

Found while verifying #311, also on `main`: searching "for row 350" in a
400-row table showed "1/1", but the view stayed at the table's top.

md-viewer's jump (`resolve_search_jump`) reveals a match once the renderer
has recorded its y (`CommonMarkCache::active_search_y`); until then it scrolls
to the match's measured block top and stops there. Text records the y when it
is laid out. A table is one block, and egui_extras' `heterogeneous_rows`
skips every row outside the clip rect, so a match deep in a table was never
laid out and never got a position.

## Fix

The table records the matching row's top itself, at the start of its body,
before the rows: `table_row_top` sums `heights[k] + item_spacing.y` over the
rows above it from the body's top
(`body.ui_mut().available_rect_before_wrap().top()`), the way egui_extras
places its rows. A row that is laid out then overwrites the value with its
text's own position, as before.

`table_row_at` finds the row: `ParsedTable` gained `row_starts` (each row's
first source offset) and `source_range` (the table's span), filled in
`parsed_table()`. A match outside `source_range` is not the table's.

## Tests

`tests/table_search_jump.rs` (5), each following the app's jump (measure
toward the match, scroll to its block top) with and without progressive
measurement, then scrolling to the computed position and requiring the
match's text to be painted there within 1 px: a deep row and the last row of
a 400-row table with rows of different heights; the header and first rows; a
row in the second of two tables; a paragraph right after the table; a match
screens below a table.

Mutations, all caught: no row spacing, row off by one, nothing recorded, the
table's source range ignored.

## Verification

- Renderer suites with default features and with the app's feature set,
  backend unit tests, app tests, clippy (no new warnings),
  `visual-regression.sh` and `scroll-regression.sh`: all pass.
- Xvfb, release builds of `main` (2633ccd) and the branch on a 400-row table:
  opening, dragging a column narrower, wheel scrolling and Page Down are
  pixel-identical (0 px). Searching "for row 350": `main` stays at the
  table's top, the branch shows row 350 highlighted about a third of the way
  down the pane; the live edit of row 352 that follows shows the taller row.

## Key Discoveries

- A test that reads `active_search_y` after scrolling must check the match was
  painted: otherwise it reads the table's computed value again and compares
  it with itself. The first version of the deep-row test passed with the row
  spacing left out for that reason.
- Text after a long table moves by one item spacing (3 px) with the scroll
  position: egui_extras adds the spacing after the last row when it skips
  that row, not when it lays it out. Predates this fix; not changed.
