# 265: Prices, nested quotes and other text shown wrong

> The comments described here are no longer part of this version (devlog 269). What they shared with the footnotes beside the text is.

**Status:** Complete
**Branch:** `fix/text-display`
**Date:** 2026-12-24

## Summary

A look through the open faults of the page. Most are older than the redesign.

- [x] Several prices on a line keep their dollar signs; `$a+b$` and `\(a+b\)` are formulas, in a list without blank lines too
- [x] A quote inside a quote is indented with a bar of its own, and the outer one goes on after it
- [x] A quote in a list item stands below the item's text
- [x] A formula in a line of text stands on that line, in table cells too
- [x] Inline code in a table cell keeps the space before it
- [x] A picture that cannot be loaded says which one it is
- [x] Keep All and Restore All show in a narrow review
- [x] Edit and Delete of a comment cover no part of the next one

## Key discoveries

- pulldown-cmark takes `$50 and $60` for a formula. Judging the finished event is
  too late: the signs are gone and the pairs shifted. `parsers/dollars.rs` decides
  on the text which signs are money, and they are escaped before the parser reads
  it, the way `\(…\)` is already rewritten. `(~$3) or (~$4)` is struck out by the
  parser, so the `~` of such a price is escaped too.
- The app parsed the text a second time on its own for the outline, the word
  count, the export and the links, and so read it differently from the page.
  `ReadText` is the one way to read a document now; its ranges are the document's.
- A list without blank lines has no paragraphs: its text stands directly in the
  `Item`. `context_ranges` found no block there and rewrote nothing.
- The first `End(BlockQuote)` ended a quote whichever quote it belonged to.
  `whole_quote` counts the depth.
- A formula's picture has 9 pt of empty room below it for ink outside its box.
  That room was not allowed to hang below the line, which raised every formula
  without a descender by 2 to 3 pt. A root was off by its sign: typst sets the
  sign by its middle, and its position went into the average for the line.
- Table cells centre what is lower than the row, so a formula's box is at least a
  line high.
- `one_line_cell`, the wanted column widths, the row counts and `cell_place` all
  have to know the space beside code (`code_gaps`), or rows are cut.
- The review asked twice whether its buttons fit, with two widths; between them
  neither place showed Keep All.

## Architecture

- Renderer: `parsers/dollars.rs`, `ReadText`, `whole_quote`, `code_gap` /
  `code_gaps`, `Image::name_missing`; `render_math_in_table` is gone.
- App: `make_room_below` in `src/comments.rs`: the comments after the one pointed
  at move down for its buttons. Keeping that room all the time pushed crowded
  comments up to 30 pt away from their lines.

## Future improvements

- A formula in a heading is drawn above the heading's text.
- `commonmark!` (the macros crate) still ends a quote at the first inner end.
- Not rendered: definition lists, `==mark==`, `H~2~O`, `x^2^`.
