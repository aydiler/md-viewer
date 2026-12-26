# 258: Small windows and comment details

> The comments described here are no longer part of this version (devlog 269). What they shared with the footnotes beside the text is.

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

Six findings of a review of the whole app: cramped small windows, the edit box
over the comment it edits, closed comments that looked like a statistic, changed
comments without the old text, stray bars at the page's right edge, and wrapped
table cells with a link that ignored their column's alignment.

## Key discoveries

- A sidebar that may be opened can also be hidden: the toggles already bring one
  back in a window too narrow for it (`sidebar_asked`), so only the limits moved.
- The edit box is an area over the page. The notes beside the text leave room of
  its height, so it stands in the row of notes like the note it replaces.
- A wrapped cell is drawn as one galley, which had cost its links the keyboard
  (devlog 253). A stop per link that takes the focus but no clicks
  (`Sense::focusable_noninteractive`) gives it back and leaves selecting and
  clicking to the text. Right-to-left paragraphs gain it too.
- The bar of a comment gives way to the bar of a change at the same block.

## Limits

- Split in a phone-sized window still has two narrow panes.
- A wrapped cell that holds a formula or a picture stays left-aligned.
- The line under a link runs on under the space where its row breaks.
