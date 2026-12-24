# 263: The line the page's width is dragged by

**Status:** Complete
**Branch:** `trial/page-line`
**Date:** 2026-12-24

## Summary

The full-height accent line on both edges was loud for something used now and
then. Now it is one short line (`src/page_line.rs`) that fades at both ends and
is level with the pointer. It comes up faintly as the pointer gets within 90
points and is clear once it can be dragged.

## Key discoveries

- A first version was as faint as a chat app's (2.2 to 1) and showed only over a
  10 point strip. In an ordinary window with both sidebars that strip lies beside
  the sidebar's own handle, whose line is full height and 6.5 to 1: a reader looking
  for the new line never saw it and dragged the sidebar. Try such things at the size
  the window really has.
- The strip is now up to 24 points wide (`page_line::edges`), between the sidebar's
  handle and the text's margin, and leaves the scroll bar alone. It is held where it
  was taken (`page edge` / `taken`), or the text would jump by twice the distance.
- Pictures and tables can reach past the page. Beside one the line stands outside it
  (`Tab::wide_at`, from the measured `wide_block_places`), or it crosses the first
  column and takes its clicks. Dragged, it stays under the pointer.

## Limits

- With notes beside the text only the left line is there (devlog 259).
- Without room beside the text the right line stands between the scroll bar and the
  outline, where the strip is 9 points wide.
