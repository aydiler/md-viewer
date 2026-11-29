# Feature: A new table measures its rows once

**Status:** 🚧 In Progress
**Branch:** `perf/table-first-frame`
**Date:** 2026-11-29

## Summary

Item 5 of the open-items plan: opening a 1 MB table (8,536 rows) took about
1.7 s before scrolling was smooth. A callgrind profile of the first three frames
and a log of the row-height cache's misses showed that a third of it was the
same work done again:

| Frame | Cost (native, Xvfb) | What it did |
|---|---|---|
| 1 | 1.1 s | column optimizer; the reserved heights (98 ms); the body heights at the same widths again (98 ms) |
| 2 | 22 ms | |
| 3 | 463 ms | every row measured again: egui_extras' widths came back one float ulp off (113.23887 → 113.23886) |
| 4 | 100 ms | the reserved heights again, for the same reason |
| 5+ | 0.4 ms | |

A headless 300-row table shows the same: 1,204 cells measured in frame 1 and
602 more in each of frames 3 and 4, for 602 cells.

## Changes

- `row_keys_match`: row heights are reused when the item spacing is the same
  and every column width is within `ROW_HEIGHT_WIDTH_TOLERANCE` (0.01 pt) of the
  width they were measured at. The key was compared bit for bit.
- `TableMeasurements::reuse_reserved_for_body`: the body takes the reserved
  heights when they were measured at the body's widths, as on a table's first
  frame.

A new table now measures each cell once while it settles.

## Key Discoveries

- egui_extras hands back the stored column widths a float ulp off on a table's
  third and fourth frames (the "widths still move on its second and third
  painted frames" that `settle` in `table_measure_cache.rs` already mentioned).
  An exact key turned that drift into two full measurements of every row.
- The reserved and body heights are two cache slots because they differ during
  a column drag; on every other frame they are measured at the same widths.
- Most of frame 1 is the column-width optimizer (`natural_text_width`,
  `replay_wrap`; 31 % and more of the instructions), which this change leaves
  alone.

## Testing

- `a_new_table_measures_each_cell_once` (`tests/table_measure_cache.rs`): 602
  cells while a 300-row table settles, rows stacked, height equal to a fresh
  layout. `main` measures 2,408.
- `row_heights_survive_a_width_change_below_the_tolerance` (unit).

## Future Improvements

- The column optimizer's first-frame cost on a huge table.
