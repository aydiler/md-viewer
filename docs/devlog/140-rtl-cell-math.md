# Feature: inline math in right-to-left table cells; formulas on striped rows

**Status:** ✅ Complete
**Branch:** `fix/rtl-cell-math` (PR #321)
**Date:** 2026-11-29

## Summary

A right-to-left table cell with an inline formula took the left-to-right
path: left-aligned, its words in typed order. #305 (devlog 129) brought inline
math to right-to-left paragraphs, headings and list items, but kept table
cells out: the formula is painted over a patch that hides its placeholder
glyphs when selected, and that patch was the page background, while table rows
are striped.

## Fix

- `rtl_block_starts` lets inline math into right-to-left cells
  (`block_is_rtl(rest, true)`).
- `RtlBlock::stripe`: a cell in a striped row (egui_extras stripes every other
  row from the first, `row_ui.index() % 2 == 0`) carries `faint_bg_color`.
- `paint_rtl_math` paints the stripe over the page-background patch, as
  egui_extras paints it under the cell, then the formula.

## Found on screen: every formula was an opaque box

On Xvfb the striped rows still showed a dark box behind each formula, in this
branch's right-to-left cells and in a left-to-right table on `main` alike.
`render_math_formula` composited the formula's ink onto `bg`, the page colour,
so the image was opaque everywhere: on a striped row its empty pixels were the
page colour. The image is now transparent where it has no ink, and the ink is
the foreground colour at the boosted alpha. egui blends it over whatever lies
under the formula; over the page itself that gives the composite's pixels.
The headless test had passed: it seeds a formula size without a real image.

## Tests

`rtl_inline_math_in_a_table_cell_is_painted_over_the_rows_background`: the
header row (striped) gets a page-background patch and then a stripe-coloured
one under its formula, before the image; the first body row (not striped) only
the page background. Fails on `main` (no patch: the cell is laid out left to
right). The `rtl_block_starts` unit test now expects math in cells.

`a_formula_image_is_transparent_where_it_has_no_ink` (backend): the corner is
transparent, most pixels are, and the densest ink is the foreground colour.
The backend tests that found ink by comparing with white now look at alpha.

Mutations, all caught: stripe not painted, every row striped, math in cells
excluded, the old page-colour composite.

## Verification

- Renderer suites with default features and with the app's feature set,
  backend unit tests, app tests, clippy (no new warnings),
  `visual-regression.sh` and `scroll-regression.sh`: all pass.
- Xvfb, release builds of `main` (5b7e14e) and the branch:
  - a right-to-left table with formulas in striped and plain rows: on `main`
    the cells were laid out left to right with their text drawn over itself;
    on the branch they sit at the cell's right edge, formulas in place, and
    the pixels around a formula in a striped row are the stripe's (23 against
    the page's 18; it read 18 before the transparency fix);
  - a left-to-right table with formulas: `main` shows a dark box behind the
    formula in the striped row, the branch none;
  - prose with inline and display formulas and a quote: 2 pixels differ, 0
    with a 1 % colour tolerance;
  - a right-to-left table without formulas: unchanged.
