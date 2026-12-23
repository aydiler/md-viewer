# 260: A comment is written beside the text

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The box for a new comment opened over the text it was about. Where comments fit
beside the text, it now stands there from the start, at the place the comment
takes once it is added.

## Key discoveries

- The box is one more entry in the notes' stack, with a top held within the view.
  The stack expects its entries from top to bottom, so they are sorted by top
  each frame: a comment on the whole document, written far down, belongs at the
  top of the document but its box does not.
- Room for the notes is made while a comment is written even with the comments
  closed. Else the page would move at Enter instead of at Ctrl+M.
- A click in the bottom panel starts a comment after the page was laid out. The
  box waits a frame (`Draft::seen`), or it would flash over the text.
- Making room narrows the page, which moved the selected line just as the reader
  began to type. `Tab::keep_side_room` anchors that line (`Comments::kept_place`)
  instead of the one at the top of the pane.
- The selection may be gone while the box is open, so its text is underlined
  (`NoteMark::active`) and a line leads from the box to its row.

## Limits

- Where the margin is too narrow the page moves a little to the left when writing
  starts, and back on Cancel.
- At the very top of a document the selected line can still move a little: there is
  nothing above it to scroll.
- A narrow window, Edit and Split keep the box over the text.
