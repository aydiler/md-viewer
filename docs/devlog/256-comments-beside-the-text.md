# 256: Comments beside the text

> The comments described here are no longer part of this version (devlog 269). What they shared with the footnotes beside the text is.

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

In Preview, comments stand in the right margin next to the text they are about.
The bottom panel keeps the buttons that are for all of them. Where there is no
room (a pane under about 780 pt, Edit, Split, or more notes than the document is
high) the list of devlog 245 stays.

## Key discoveries

- The notes are drawn over the preview's scroll area, not beside it: the wheel
  works over them and the scrollbar stays at the window's edge. The viewer only
  has to leave room, which its scrollbar gutter already did (`side_room`).
- Room is taken only as far as needed: a wide window's margin holds the notes and
  nothing is laid out again; else the column moves left, then narrows.
- The note clicked last stands exactly at its text and the others move, up or
  down. Without that, the second of two comments on one line can never be there.
- The bars beside commented text (devlog 245) stood between text and notes and read
  as borders of the wrong note. They are left out here; the text is coloured
  anyway, and pointing at a note draws a line to its text.
- egui's `add_space` with a negative value moves the ui's left edge too, so the
  rows below started 9 pt further left.

## Limits

- A comment on text not laid out yet, far down a long document just opened, shows
  once the measurement has reached it.
- A note or answer shows 4 rows until **Show All** opens it, one at a time.
- A comment whose text changed has no colour in the text, only its note and the
  change's green bar.
