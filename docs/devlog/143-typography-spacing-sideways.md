# Feature: Heading and paragraph spacing no longer moves the cursor sideways

**Status:** 🚧 In Progress
**Branch:** `fix/heading-spacing-overflow`
**Date:** 2026-11-29

## Summary

Found while testing #322 (devlog 141): in md-viewer, a table after a
right-to-left `##` heading was 14 px wider than the column and reached past its
right edge. An English heading did not do it, and a headless test with the
renderer's default options did not either.

## Cause

md-viewer sets `paragraph_spacing(2.0)`, `heading_spacing_above(2.0)` and
`heading_spacing_below(0.75)`. `typography_spacing` applies them with
`ui.add_space`, documented as vertical spacing. The document is laid out in a
wrapping left-to-right layout, where `add_space` advances the cursor sideways:

- **Before a heading**, 2 em to the right of the row's start. The
  left-to-right heading path ignores the cursor (`left_edge =
  ui.min_rect().left()`), but `render_rtl_block` starts at `ui.cursor().left()`,
  so a right-to-left heading wrapped 2 em narrower than the column (563 instead
  of 600 pt in the test).
- **After a heading**, 0.75 em to the right of where it ended. A right-to-left
  heading ends at the column's right edge, so the cursor went past it, and
  egui grows a layout's `max_rect` to include anything placed beyond it. A
  table's width is capped at `ui.max_rect().right()` when the scrollbar gutter
  is reserved (devlog 111), so the table grew with it (808 → 824.3 pt in the
  app).

A probe build logged `max_rect`, the cursor and the table's bound; the offsets
match the settings exactly (2.0 × 21.8 = 43.6, 0.75 × 21.8 = 16.3).

## Fix

`typography_spacing` adds nothing when the layout's main direction is
horizontal. In vertical layouts (table cells, quotes laid out top-down) it
still adds vertical space. Making the spacing vertical in the document layout,
as documented, would change every document's spacing (2 em between paragraphs)
and is a separate design decision.

## Testing

`tests/typography_spacing.rs`, with md-viewer's spacing settings and
`table_max_width` at the pane's width:

- a table after a right-to-left heading stays in the column (fails on `main`:
  207..806.8 against 200..800);
- a long right-to-left heading wraps at the column's width (fails on `main`:
  563);
- a table after a right-to-left paragraph and after an English heading stays in
  the column.
