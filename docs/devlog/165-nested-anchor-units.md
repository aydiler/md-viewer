# Fix: A reload keeps the row or line being read inside list items and quotes

**Status:** ✅ Complete
**Branch:** `fix/nested-anchor-units` (PR #348)
**Date:** 2026-11-30

## Summary

Follow-up to devlogs 157 and 162. A live reload kept the reader's table row
or code line only when the table or code block was a measured block of its
own: at the top level, or a top-level block of a quote with its frame open.
Inside a list item, a nested item or a quote laid out whole, the measured
block is the item or the quote, and it was one anchor unit: lines an agent
added inside a code block under a list step moved the line being read.
Agent output puts code and tables under list steps all the time.

## Cause

The renderer already recorded the rows of every table and the lines of every
code block it laid out, nested ones included (`ScrollableCache::block_rows`,
keyed by the block's source start). The lookup was the narrow part:
`rows_of` took the record keyed at the measured block's own start, so a
record that starts inside an item was never used.

## Fix

- `BlockRows` records where its block ends: `end` (source) and `bottom`
  (content y). Code blocks take the end from their `Start(CodeBlock)` span
  (`start_tag` now gets the whole span) and the bottom from the text rect; a
  table stashes its row record while its body is laid out and inserts it
  once the table's rect is known.
- `ScrollableCache::segments` splits a measured block around every record in
  its source range, in order: text before, between and after the records is
  a unit of its own when it has source bytes and height, else its space goes
  to the next record's first row (or the last record's last row), so a table
  or code block that is a block of its own spans it from top to bottom as
  before. `measured_units` and `measured_unit_span` both go through it; the
  span still finds its row by binary search, since it runs on every pass
  while an anchor is held.

## Testing

- Renderer `a_code_block_in_a_list_item_or_quote_keeps_the_line_being_read`,
  for a list item, a nested item, a quote inside an item and a top-level
  quote: every line is a unit, the units tile, the text before and after the
  code are units of their own, and line 120 stays at its screen y when 20
  lines are added above line 4.
- Renderer `a_table_in_a_list_item_keeps_the_row_being_read`.
- App `lines_added_inside_a_code_block_in_a_list_item_keep_the_line_being_read`,
  through `Tab::reload`.
- The top-level table and code tests pass unchanged.
- Mutants: the old key lookup, no lead unit, and no trail unit each fail the
  tests.
- Xvfb (`scratchpad/anchor/scenario-nested.sh`): a 300-line code block under
  a list step and a 300-row table in a list item, read deep inside, with 20
  lines or rows inserted near their tops. On `main` the top of the pane
  jumps from line 213 to line 193, and from row 155 to row 135; on the branch
  it stays on line 213 and row 155. The remaining differing pixels are the
  change bar beside the changed item.

## Key Discoveries

- `start_tag` took only the span's start; a code block's record needs its
  end too, so it now takes the span (one call site and one unit test).
- An earlier crop of the scenario script's screenshots lay inside the code
  block's background: 0 differing pixels for both binaries. Check that a
  pixel comparison covers text before trusting a zero.

## Future Improvements

- ~~Long paragraphs: their source lines are not display rows, so a unit per
  wrapped row needs the galley's row breaks mapped to source bytes.~~ Done
  in devlog 167.
