# Fix: A table first measured while the pane settles fills the column

**Status:** ✅ Complete
**Branch:** `fix/table-width-race` (PR #342)
**Date:** 2026-11-29

## Summary

Found while comparing screenshots for `<details>` (#338): on
KEYBOARD_SHORTCUTS.md (1600 × 900, the user's 122 % zoom), the Navigation and
Search tables on the second screen came up narrower than the column in most
launches and filled it in a few, `main` against `main`. The first three
tables always filled it. Filling is the designed layout: `fit_column_widths`
scales columns that fit up to the budget. The narrow launches were the
common ones: every launch on one, four or sixteen cores, while pinned to two
cores (`taskset -c 0,1`) about a third filled (5 of 16), as did the first few
launches, which overlapped another session's builds.

## Cause

Logged per table pass (a temporary diagnostic build): a table below the
first screen is laid out only by measuring passes until the reader scrolls
to it, and at startup the pane is still settling. The zoom and the window
size arrive over the first frames, so the bound went 1008 → 819.5 → 1278 pt
in one launch and 1568 → 1278 pt in another.

- `cached_height_aware_widths` keys its widths on the table's content and
  style, and on purpose not on the column budget: once a table is painted,
  a sidebar drag must not re-derive widths a reader arranged
  (`bound_changed` refits them on a real pane change instead).
- Only visible passes store `_last_table_bound`, so before the first paint
  no bound change is noticed.
- In the narrow launches the key last changed at 819.5 pt (the zoom
  arriving), and at 1278 pt the cache answered with the 819.5 pt widths. The
  first visible pass had no stored bound, took those widths, and stored them
  as the table's own.

Not involved, each tried: the window resize after launch (no resize: the
same split), the `font-fallbacks` thread (a CJK character forces the full
font set before the first frame: still narrow and wide), the fontconfig
cache (a fresh `XDG_CACHE_HOME`: unchanged).

## Fix

`HeightAwareTableLayout` records the budget its widths were fitted to, and
`cached_height_aware_widths` takes `painted` (the table has a
`_last_table_bound`). A painted table keeps its widths across budget changes
as before; a table not painted yet fits them again when the budget moved by
more than a point, and the refit resets egui_extras' state like any other
layout change. Markdown and HTML tables both go through it.

An HTML table cannot show this race: its id comes from the pass's
`scope_id`, so its measuring passes and the painted one keep separate
entries, and the painted one never reads a measuring pass's widths. Its
measuring passes could keep widths of a passing width the same way, which
measured heights at that width; they fit again now as well.

## Testing

- `tests/table_width_settle.rs`: a document whose Markdown and HTML tables lie
  below the first screen, laid out at 500 pt and then 900 pt before they are
  painted, against one only ever 900 pt wide. With the old rule the Markdown
  table's second column starts at x 212.8 instead of 382.8 (its widths fitted
  to 500 pt); with the fix they match. The HTML table is a guard (see above).
- Unit test `an_unpainted_table_fits_its_widths_to_a_new_budget`; the two
  existing cache tests now say which case they are: the same budget
  unpainted, and a painted table across budgets (still a hit).
- On Xvfb, launches of KEYBOARD_SHORTCUTS.md pinned to two cores, paged down
  once (scratchpad `table-race.sh`): a build of `main` at 5b4c3f9 (with #340)
  drew the second screen's tables narrow in 12 of 12 launches; this branch
  filled the column in 12 of 12, the same layout as the earlier launches of
  `main` that filled it (within 268 px of the screen, the same difference as
  between two such launches of `main`).
- Against that build of `main`, both sidebars hidden: README (7 screens) and
  CHANGELOG (5) are pixel-identical; on KEYBOARD_SHORTCUTS only the second
  and third screens differ, where the tables now fill the column.
- `scripts/scroll-regression.sh` and `scripts/visual-regression.sh` pass. The
  scroll fixture is shorter now (its bottom reached at frame 56 of 150, on
  `main` at 68): its first screen holds no table, so `main` fitted every
  table in it to a width of the settling pane, narrower than the column.
  They fill the pane now, as tables have since #211 wherever the window had
  settled, and wrap less.

## Future Improvements

- An HTML table's state is keyed on the pass's scope, so a reader's column
  drag on a painted HTML table is not what its measuring passes lay out.
  Key it on the source position, as Markdown tables are (`markdown_table_id`).
