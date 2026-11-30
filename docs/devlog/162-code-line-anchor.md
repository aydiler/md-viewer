# Feature: A reload keeps the code line being read

**Status:** ✅ Complete
**Branch:** `fix/code-line-anchor` (PR #343)
**Date:** 2026-11-29

## Summary

Follow-up to devlog 157, from the #335 review. A live reload keeps the
reader's table row, but a long code block was one unit: lines an agent added
inside it above the reader moved what they read, while the anchor reported
`Placed` on the block. A code block's lines are now units too, so the line
at the top of the pane stays there.

## How

- The row record of devlog 157 is generalized: `TableRows` →
  `BlockRows`, `ScrollableCache::table_rows` → `block_rows` (unreleased API),
  keyed by the block's source start. `measured_units` and
  `measured_unit_span` split any block with recorded rows, unchanged.
- While a code block is open, the renderer collects each text event's lines
  with their source bytes (`CodeLines::add_text`; a line split over two
  events is joined). Code text maps to its source byte for byte, and an
  indented block's indentation lies outside each line's span.
- `elements::code_block` returns the rect of the code's text, and
  `CodeBlock::end` passes it on (`None` for a mermaid diagram). Code never
  wraps, so the lines split the rect evenly; `end_code_block` records their
  tops once per layout, as the table body does for its rows.
- The units tile the block: the first line from the block's top (fence and
  padding), the last to its bottom.

## Testing

- Renderer `a_code_block_edited_above_the_line_being_read_keeps_that_line`,
  fenced and indented: a 200-line block gives 200 units tiling it, each the
  source of its line; 20 lines inserted above line 4 with the reader on line
  120 keep line 120 at its screen y. Resolving per block, or recording no
  lines, fails it.
- App `lines_added_inside_a_code_block_keep_the_line_being_read`, through
  `Tab::reload`; fails without the lines.

## Future Improvements

- ~~Long paragraphs (wrapped, so source lines are not rows) are still one
  unit~~: their wrapped rows are units since devlog 167. A table or code
  block inside a list item or quote is split since devlog 165.
