# Fix: a list item's second paragraph starts on its own row

**Status:** ✅ Complete
**Branch:** `fix/list-item-paragraphs` (PR #310)
**Date:** 2026-11-28

## Summary

In a loose list item with more than one paragraph, the second paragraph was
drawn on the same row as the first, right after it. The same happened to a
paragraph that follows a nested list in the item: it sat beside the nested
items instead of below them. Found while building #309; `main` had it too.

```markdown
- First paragraph of the item.

  Second paragraph of the same item.
```

## Cause

An item's content is laid out in one wrapping row (`item_list_wrapping`, a
`left_to_right` scope with `with_main_wrap(true)`). `Tag::List` turns
`line.should_start_newline` and `should_end_newline` off, so inside a list a
paragraph's opening and closing newlines are skipped, and
`paragraph_end_spacing` adds *horizontal* space in that row. Nothing ended the
row between two paragraphs. Code blocks had the same problem (#44) and end the
row themselves.

## Fix

`start_tag`, `Tag::Paragraph`: inside a list, when the cursor is not at the
left edge of the item's flow, call `newline(ui)` twice: the closing newline
that ends the row and the opening newline that leaves the blank row, the same
pair two top-level paragraphs get. The cursor test needs no per-item state:

- an item's first paragraph starts at the flow's left edge;
- a paragraph after a code block does too, because the code block ends its row;
- a paragraph after another paragraph or a nested list does not.

The list gate keeps footnote definitions as they were: their text belongs on
the number's row.

## Tests

`crates/egui_commonmark/egui_commonmark/tests/list_item_paragraphs.rs` (8):
two paragraphs in a bullet, ordered and task item; the gap equals the
top-level paragraph gap; a paragraph after a nested list returns to the outer
column below it; a paragraph after a code block; a right-to-left item; tight
and one-paragraph loose lists keep the item tops measured on `main`; a
footnote's text stays on its number's row.

Mutations, all caught: no cursor gate (loose lists move), one newline instead
of two (gap test), no list gate (footnote test).

## Verification

- Renderer suites with default features and with the app's feature set, app
  tests, clippy (no new warnings), `visual-regression.sh` and
  `scroll-regression.sh`: all pass.
- Xvfb, release builds of `main` and the branch: on a document without
  multi-paragraph items (tight, loose, task, numbered and nested lists, a code
  block in an item, a right-to-left item, a footnote, a 300-item list) the
  document pane is pixel-identical after opening, wheel scrolling and Page
  Down. Only the tab name and the Explorer's file list differ. On a document
  with multi-paragraph items, each paragraph starts on its own row at the
  item's text column, including the one after a nested list.

## Key Discoveries

- Only an item's lead text takes the right-to-left path (`rtl_block_starts`).
  A later paragraph of a right-to-left item is laid out left to right, now on
  its own row. Right-aligning it needs its own right edge next to the marker:
  a follow-up.
- `footnote()` paints its number with `painter().text`, not a label, so a
  footnote's text continues on that row by design.

## Future Improvements

- Right-to-left continuation paragraphs in list items.
