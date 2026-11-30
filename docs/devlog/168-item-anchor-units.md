# Feature: A reload keeps the line being read inside a long bullet point

**Status:** ✅ Complete
**Branch:** `feature/item-anchor-units` (PR #353)
**Date:** 2026-11-30

## Summary

Follow-up to devlog 167. A tight list item (no blank lines between items,
which is how agents write plans and logs) has no `Paragraph` event: its text
sits directly in the item. Devlog 167 recorded the wrapped rows of
paragraphs only, so a long bullet stayed one anchor unit, and text added
early in it moved the line being read.

## Features

- [x] A left-to-right list item's lead text records its wrapped rows, keyed
      at the item's start, as a paragraph does (`ParagraphRows`).
- [x] Any block's `Start` finishes the record first, with the block's start
      as the text's end: an item's lead text ends at its first nested
      list, code block or paragraph. A loose item's lead paragraph finishes
      the item's empty record (nothing stored) and records its own.
- [x] `End(Item)` finishes a tight item's lead text that ran to the end.
- [x] Top-level items, nested items, and items whose text a nested list
      follows.

## Key Discoveries

### A paragraph holds no block, so the cut is safe

Finishing the open record at every block `Start` changes nothing for
paragraphs: only inline tags occur inside one. For items it gives the lead
text its end without tracking which item opened the record: the nested
list's first item cuts the outer item's text, and opens its own.

### One-row nested items record nothing

The nested items in the tests are one row each, so they record no rows and
the list after the lead text is one unit, as the text after a code block is
(devlog 165). The rule "two rows or more" from devlog 167 applies to items
too: a list of short bullets has the same units as before.

### An equivalent mutant

Not cutting at `Start(List)` alone changes nothing: the list's first
`Start(Item)` cuts the outer item's text a few bytes later. Not cutting at
any block makes the nested item's record replace the outer's, and the test
fails.

## Architecture

- `finish_paragraph_rows(cache, end: Option<usize>)`: a given end shortens
  the record (and drops rows past it).
- `event()`: `!is_inline_tag(&tag)` finishes the open record at the tag's
  start; `Tag::Item` (not right to left) opens a record like
  `Tag::Paragraph`. `TagEnd::Item` finishes one.

## Testing

- Renderer `a_long_list_item_keeps_the_row_being_read`, for a top-level
  item, a nested item and an item with a nested list after its text: more
  than 20 row units that tile and follow one another, the last ending at the
  text's end; the nested list a unit apart from the lead's rows; four rows
  of text added at the item's start keep the row being read within 1 pt.
- Renderer `a_list_of_short_items_keeps_its_units`: units equal blocks.
- App `a_sentence_added_earlier_in_a_long_bullet_keeps_the_line_being_read`,
  through `Tab::reload`.
- Mutants: no record at `Start(Item)` and an end taken from the item each
  fail a test; no cut at any block fails one; no cut at `Start(List)` alone
  is equivalent (above).
- Xvfb (`scratchpad/item/scenario.sh`): a three-screen bullet read deep
  inside, sentences added near its start; `main` and the branch compared
  side by side.
- `scripts/scroll-regression.sh`, `scripts/visual-regression.sh`.

## Future Improvements

- ~~Right-to-left items' lead text, drawn by `render_rtl_item`, records no
  rows.~~ It does since devlog 172. Headings still record none.
