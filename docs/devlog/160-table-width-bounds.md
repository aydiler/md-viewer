# Feature: Table cells measured from width bounds

**Status:** ✅ Complete
**Branch:** `perf/table-shape-bound`
**Date:** 2026-11-29

## Summary

The follow-up devlog 142 left open: a huge table's first frame. Opening a
1 MB table still took about 0.6 s, against 40 ms for 1 MB of prose. A probe
of the table's measuring pass (release build, Xvfb, `one_table_1m`) split
it into the column widths (`natural_text_width` for every cell: ~400 ms),
the table digest (~20 ms) and the reserved row heights (~100 ms, cheap only
because the width pass had just shaped every cell into egui's galley cache).
The height optimizer does not run on such a table: 4,096 measured cells
divided by 8,536 rows is less than one per column.

So the cost is shaping each cell once. An upper bound on a text's unwrapped
width, from the advances of its characters, answers most of what the table
asks without shaping:

- a column's desired width is the widest cell's: a cell whose bound is below
  the widest width found so far cannot be it;
- a cell whose bound fits its column is one line high.

## Changes

- `WidthBound` (per font, per table pass): `bound(text)` sums
  `FontsView::glyph_width` over the characters, memoized (an array for
  ASCII), times `1 + WIDTH_BOUND_SLACK` (1 %) plus `WIDTH_BOUND_MARGIN`
  (1 pt) for kerning and pixel rounding. `None` for a newline, a character
  outside `shapes_one_glyph_per_char` (Latin, Greek, Cyrillic, CJK, kana,
  Hangul syllables, punctuation; no marks, right-to-left, Indic, Thai,
  symbols or emoji, which shaping may widen, join or move to another face),
  or a character without a glyph (tofu is wider than nothing).
  `TableWidthBounds` holds one for body text and one for code.
- `max_by_bounds`: visits the items in descending bound order and shapes one
  only while its bound exceeds the largest exact width so far. Used for the
  desired widths and the short-code floors. Same result as shaping all.
- `bounded_desired_widths`: a table too large for the height optimizer
  takes the largest bound as a column's desired width, shaping only cells
  without one. Pruning cannot help a column of dates or amounts: every
  bound sits a hair above the widest exact width.
- `bounded_table_cell_height` / `one_line_cell`: a cell of text and short
  code (no breaks, HTML, footnote references, task markers, formulas,
  images, code long enough to be split) whose bounds fit the column, as one
  text and as its labels with item spacing, is `line_height +
  item_spacing.y` high: what `wrapped_text_height` and `cell_visual_lines`
  give one row. `table_cell_height` remains for tests.
- Test hooks: `set_table_width_bounds_for_test`, `table_texts_shaped_for_test`.

## Key Discoveries

- The win depends on the table. Cells that wrap must still be shaped for
  their line count (`replay_wrap` needs the glyphs), and in `one_table_1m`
  most cells wrap: its width pass fell from ~400 ms to ~15 ms, but the row
  heights then did the shaping (~470 ms) and the frame stayed near 600 ms.
- An exact maximum cannot skip a uniform column: bounds are above the exact
  widths by design, so every date's bound beats the widest date. Only
  taking the bound as the width (very large tables) spares those.
- egui's `__run_test_ui` installs no fonts (`FontDefinitions::empty()`), so
  every character lacks a glyph there and every bound is `None`; the tests
  use a context with egui's default fonts. Those lack most non-Latin
  scripts, so the refusal test also checks `shapes_one_glyph_per_char`
  itself.
- A bounded desired width moves the fitted columns by about a point, which
  can move a line break in a wrapping column: a 1,000-row test table came
  out 11 % shorter with bounded widths. Rows still stack; only tables past
  the optimizer's budget are affected, and a smaller table lays out exactly
  as before.

## Testing

- Unit (`pulldown.rs`): `width_bound_is_at_least_the_unwrapped_width`
  (ASCII with kerning pairs, accents, Greek, Cyrillic, punctuation, a long
  line, code font; at 1, 1.25, 1.5 and 2 pixels per point; bound at most
  20 % + 2 pt above), `width_bound_refuses_text_shaping_may_widen`,
  `max_by_bounds_is_the_full_maximum`,
  `bounded_cells_measure_like_shaped_cells` (21 cells of every kind, widths
  20–820 pt, bounded height equal to shaped; most settled without shaping).
- `tests/table_width_bounds.rs`: a 200-row table lays out identically with
  and without bounds over 8 frames scrolled to the end, shaping less than
  half as many texts; a 1,000-row table with bounded widths stacks its rows;
  a 2,100-row column of dates shapes nothing.
- Mutations, each caught: no slack and margin, a bound 10 % low, labels
  without item spacing, long code taken as one line, rows without item
  spacing, every character accepted, a missing glyph counted as zero width,
  breaks and other events skipped, a prune window 20 pt wide, no bounded
  widths for large tables.

## Results

Release build on Xvfb (1600×1000), first frame, interleaved runs: (the branch's 1 MB rows with the bound widths; the final rule, the optimizer's budget, selects the same tables as the measured 256-row one)

| Table | `main` | Branch |
|---|---|---|
| `data_table_1m` (11,851 rows of ids, dates, names, amounts, code) | 580–613 ms | ~400 ms |
| `data_table_200k` (2,374 rows) | 176–182 ms | 158–163 ms (measured before the bound widths, which also apply here) |
| `one_table_1m` (lorem cells that wrap) | 616–633 ms | 590–613 ms |
| `one_table_200k` | 175–183 ms | 167–173 ms |

Screenshots of small tables in many scripts (CJK, emoji, Hebrew, Arabic,
Devanagari, math, code, a line break) are pixel-identical to `main` with the
app's real fonts; `visual-regression.sh` and `scroll-regression.sh` pass.

## Future Improvements

- Tables of wrapping cells: measure rows over several frames (split points
  between table rows, like list items and quote blocks), estimating the
  rows not measured yet.
- The digest hashes every event of the table on first sight (~20–60 ms at
  1 MB).
