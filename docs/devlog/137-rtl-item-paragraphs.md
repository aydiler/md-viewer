# Fix: right-to-left paragraphs after a list item's first paragraph

**Status:** ✅ Complete
**Branch:** `fix/rtl-item-paragraphs` (PR #314)
**Date:** 2026-11-29

## Summary

Only a list item's lead text took the right-to-left path (`rtl_block_starts`
recorded items and top-level paragraphs). A later paragraph of a
right-to-left item, and a right-to-left paragraph in a left-to-right item,
was laid out left to right at the item's left edge (devlog 133).

## Fix

- `rtl_block_starts` also records a right-to-left paragraph inside a list
  item, unless it is the item's lead (the event before it is `Start(Item)`),
  which the item covers.
- The renderer keeps a stack of open items and whether each is right to left
  (`item_rtl`, pushed at `Start(Item)`, popped at `End(Item)`).
- At `TagEnd::Paragraph`, such a paragraph is drawn with `render_rtl_block`
  against the item text's edge in a right-to-left item, the column's edge in a
  left-to-right one. `rtl_item_text_right` is the edge `render_rtl_item` used
  for the lead (marker slot left of the column's edge, stepped in per depth,
  minus the gap), now shared. A later paragraph of a task item ends at the
  marker's gap, not left of the checkbox, as a left-to-right task item's
  later paragraph starts at the marker's gap.

## Tests

`tests/rtl_item_paragraphs.rs` (5): an RTL item's second and third paragraphs
end at the lead's edge, below it; a nested RTL item's later paragraph ends at
its own edge; a task item's later paragraph ends a checkbox's width right of
the lead text; an RTL paragraph in an LTR item ends at the column's edge; a
paragraph after a nested RTL item belongs to its LTR parent. All fail on
`main`. The unit test of `rtl_block_starts` now covers later item paragraphs.

Mutations, all caught: lead paragraph not excluded, item edge unused, stack
not popped, depth ignored.

## Verification

- Renderer suites with default features and with the app's feature set,
  backend unit tests, app tests, clippy (no new warnings),
  `visual-regression.sh` and `scroll-regression.sh`: all pass.
- Xvfb, release builds of `main` (e6326ac) and the branch: on a document with
  RTL and LTR items of several paragraphs, a task item, a numbered item and a
  nested RTL item, the RTL later paragraphs end at the item text's edge (the
  column's edge in an LTR item); every row keeps its height and position, and
  the English text is unchanged.

## Key Discoveries

- In a mutation runner, `cargo test --test a --lib name` applies `name` as a
  filter to every target: the integration tests ran zero tests and three
  mutations looked uncaught. The runner now counts the tests that ran.
