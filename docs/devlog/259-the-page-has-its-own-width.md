# 259: The page has its own width

> The comments described here are no longer part of this version (devlog 269). What they shared with the footnotes beside the text is.

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The sheet filled whatever the sidebars left, so dragging a sidebar resized the
page from one side and nothing in the window changed the text's width. Now the
sheet follows the text, both its edges can be dragged, and comments stand beside
it.

## Key discoveries

- The layout did not have to change: the text was centred in the document area
  already. Only what is painted around it had to be narrower, so scrolling works
  beside the page and the scrollbar stays at the area's edge.
- egui fades a scroll area over its whole width with the colour of the frame
  around it. Beside the sheet that was a stripe in the page's colour, so the
  viewer paints its own fades there.
- An unknown name in the saved settings makes an older version lose all of them.
  A dragged width is saved in a field of its own beside the nearest named one.

- The scrollbar's side needs less margin than the text's, which put the text 8
  points off the middle. While the text's own margin is there anyway, both sides
  get the smaller one.
- Notes are as wide as fits beside text in the middle, down to their narrowest,
  before the page moves for them.

## Limits

- The page moves a little to the left when comments need more than its margin,
  and back in Edit mode, where they are listed below.
- The scrollbar stays at the edge of the document area, not of the sheet.
- With comments beside the text only the left edge can be dragged.
- Split mode's panes fill the room; their divider is the handle there.
