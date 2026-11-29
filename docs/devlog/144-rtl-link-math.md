# Feature: Formulas inside links in right-to-left text

**Status:** ✅ Complete
**Branch:** `fix/rtl-link-math`
**Date:** 2026-11-29

## Summary

Item 4b of the open-items plan. A Hebrew or Arabic paragraph, heading or list
item with a formula inside a link (`[see $x^2$](a.md)`) fell back to the
left-to-right layout: `block_is_rtl` refused a formula inside a link, because
the formula's box is painted over placeholder glyphs (devlog 129) and the
link's click target is a character range of the galley that would not cover it.

## Changes

- `block_is_rtl` accepts a formula inside a link.
- `RtlMath::in_link`: a formula inside a link records how many of the link's
  text pieces precede it; `links` is the index the link gets when it ends.
- `render_rtl_block` hands each link its formulas, and `push_link` appends their
  placeholders among the link's text, so the link's character range, which
  clicks are hit-tested against, covers them.
- `link_has_math`: a link of nothing but a formula is kept at `TagEnd::Link`
  (an empty link used to be dropped).

The shared `Link` type is unchanged.

## Key Discoveries

- A headless test cannot check the click: egui's default fonts have no Hebrew,
  and the replacement glyphs they lay out do not map one to one to the
  characters (24 glyphs for 22 characters in the test paragraph), so
  `cursor_from_pos` lands on the wrong character. The click is checked in the
  app on Xvfb, which has Hebrew fonts.

## Test hook

`rtl_link_spans_for_test` returns the galley text and link character ranges of
the latest right-to-left blocks with links (at most 32), so a test can check
what a click would be hit-tested against without hit-testing a galley.

## Testing

- `rtl_blocks_take_inline_math_only_over_the_page_background`: a formula in a
  link, or a link of only a formula, is now an RTL block.
- `rtl_inline_math_inside_a_link_is_part_of_the_link`: one galley at the
  column's right edge, the placeholder between the link's words, the formula
  painted inside the paragraph, and every placeholder inside the link's
  character range (`rtl_link_spans_for_test`); also for a link of only a
  formula and for a heading.
- Mutations, each caught: the old `links == 0` gate, formulas appended after
  the link's text, every formula at the link's start, the heading path not
  recording the link, a formula-only link dropped.
- In the app on Xvfb: clicking the formula inside `[קישור $x^2$ כאן](b.md)`,
  and the formula of `[$y^3$](b.md)`, each opens `b.md`.
