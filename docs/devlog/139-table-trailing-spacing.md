# Fix: the block after a long table has one position at every scroll offset

**Status:** 🚧 In progress
**Branch:** `fix/table-trailing-spacing`
**Date:** 2026-11-29

## Summary

Text after a long table moved by 3 pt with the scroll position (found in
devlog 135). egui_extras' `heterogeneous_rows` adds one `item_spacing.y` after
the last row when it skips that row (`add_buffer` of `height + spacing` for
every row below the visible range) and none when it lays it out. The table's
scope advanced the cursor by whatever its content took, so the table was
3 pt taller whenever its last row was off screen, in a slice and in every
measuring pass laid out below the window.

## Measured first

A probe printed the reserved height (`reserved_height`: the rows plus the
spacing between them) and what the scope allocated, for a 400-row and a
2-row table at four scroll offsets: allocated equalled reserved in all 24
passes that laid out the last row, and was exactly 3 pt more in all 25 that
skipped it.

## Fix

The table is laid out in `ui.new_child` (what `scope_builder` does) and the
cursor is advanced by the child's rect, less one `item_spacing.y` when the
last row was not laid out (`last_row_laid_out`, set in the row callback).
`scope_builder` also restores the parent's private auto-id counter, which this
cannot; that only changes the auto ids of widgets after a table, not their
layout.

## Tests

`tests/table_trailing_spacing.rs`: the paragraph after a 400-row table records
the same position at offsets 0, 2000, 5000 and 8200 (8480 vs 8477 on `main`).
`table_search_jump`'s after-the-table check, which allowed 3.5 pt for this, now
allows 1.

Mutations, all caught: no correction, correction always, flag never set.
