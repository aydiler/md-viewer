# 253: Aligned cells that wrap, tables in lines, real italics

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

Folio's tables have a line under each row and nothing else, and its emphasis is
Literata's own italic. In every look, a table cell that wraps now follows its
column's alignment.

## Key discoveries

- Cells draw one label per piece of text into a wrapping row, which egui can
  only start at the left. Right-to-left cells already collect their text and
  draw it as one galley, so a cell that wraps in a centred or right column takes
  that path with its own alignment (`RtlBlock::align`, `cell_place`). Code chips
  and comment tints are placed by letters there (`letter_rects`).
- egui_extras draws the lines between columns in the ui's
  `noninteractive.bg_stroke`. Set to none in the table's ui they are gone, and
  the one under the pointer still shows, so columns can still be dragged.
- The app asks the installed fonts whether there are italics
  (`system_fonts::has_italics`), not the look: a font the user picked has none,
  and fonts change a frame after the look.
- One strong word made a cell count as strong as a whole, 12 % wider, so its row
  could be two lines too high. `cell_visual_lines` now measures each piece in the
  face it is drawn in; the 12 % only guard the quick check for one-line cells.

## Limits

- A cell that wraps and holds a link, a formula or a picture stays at the left:
  links in one galley cannot be reached with the keyboard.
- Characters Literata lacks (Chinese, Arabic) stand upright in emphasis.
