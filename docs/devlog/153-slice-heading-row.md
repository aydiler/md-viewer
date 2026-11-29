# Feature: A slice that starts with a heading lays it out where one pass does

**Status:** ✅ Complete
**Branch:** `fix/slice-heading`
**Date:** 2026-11-29

## Summary

From the 2026-11-28 code review: headings in a viewport slice that starts at a
heading were drawn, and recorded for outline jumps, lower than one pass from
the top lays them out. Confirmed on `main` (0fcdcc8) with md-viewer's
typography: 314 texts painted off by 7.5 pt in a 120-heading document, the
recorded heading positions off by up to 15 pt.

## Cause

A heading starts with `ui.end_row()`, which adds the height of the row the
cursor is on. A measuring child starts on a row of no height
(`set_row_height(0.0)`), but the viewport slice set its first row to the body
font's height (`set_row_height(text_style_height(Body))`). Text is
bottom-aligned in its row, so for a paragraph the first row's height makes no
difference; for a heading it moved the heading, and everything after it in the
slice, down by that height relative to the measurement.

## Fix

A slice whose first event is a heading, past the document's first event,
starts on a row of no height, as the measuring child does. A slice at the
document's top keeps the body-height row: the top of every document lays out
as before.

Tried first and rejected: recording the split point's end at the row's top
instead of `next_widget_position` when a heading follows. That moved the
heading 7.5 pt too high, because the measuring pass's row there is not the
slice's first row.

## Testing

`tests/slice_headings.rs`, with md-viewer's typography: slices starting at
every seventh split point (after paragraphs, lists, code blocks, quotes with
headings inside) paint every unique text where one pass does, and the heading
positions they record equal one pass's. Fails on `main` (314 texts differ).

## Verification

- Mutations, each caught: the body-height row restored for heading-first
  slices; the guard for the document's top removed (the top of every document
  then moves).
- Suites: renderer (default and app features), app tests, clippy (no new
  warnings), `visual-regression.sh`, `scroll-regression.sh`.
- Xvfb against `main`: CHANGELOG and ARCHITECTURE pixel-identical at the top
  and after 25 and 80 wheel steps (none of those slices starts at a heading).
  On a document of alternating headings and paragraphs, slices that start at a
  heading now sit about 11 pt higher, where one pass lays them out; spacing
  inside the slice is unchanged.

## Known, not fixed here

A code block in a slice sits 1.5 pt above one pass's position, on `main` as
well; the test skips code blocks.
