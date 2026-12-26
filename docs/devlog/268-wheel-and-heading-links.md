# Feature: The wheel scrolls a tall diagram; links stand on a heading's line

**Status:** ✅ Complete
**Branch:** `fix/tall-diagrams-scroll`
**Date:** 2026-12-24

## Summary

Two things left over from devlogs 266 and 267. An enlarged picture taller than the
window could only be moved by dragging, as the wheel zoomed. And in a heading the words
after a link stood 1 to 3 pt lower than the link and the words before it.

## Behaviour

- A picture that opens taller than the window: the wheel scrolls, Ctrl+wheel (Cmd on
  macOS) zooms. ↑/↓, Page Up/Down, Space, Home and End scroll it too, and a scroll bar
  shows how much there is. Zoomed out until it fits, the wheel zooms again.
- One that opens whole: the wheel zooms, as before, also once it is larger than the
  window, so a zoom never turns into scrolling halfway.
- The backdrop is darker again: the page's own picture seemed to go on below the
  enlarged one.

## Key Discoveries

- A link has no line height of its own. In a font taller than the heading's line (1.3 em;
  Literata has 1.48, Noto Sans 1.36) it made its row higher, and egui centred the text
  added after it in that row. `BodyRow::limit_rows` gives such a piece the line height
  around it, so rows with a link are as high as the others now.
- egui underlines at the row's bottom, which then touched the feet of p and g.
  `limit_rows` returns the old distance from the baseline, and `underline_rows` draws
  the line there, without the space a wrapped row ends with.
- The first test had passed without this: egui's own fonts are lower than the line. It
  runs with a line height of 1.0 too. The app's picture showed the fault.
- `BodyRow` took the body's font family for the line a piece stands on. Folio's
  headings have a family of their own (`HEADING_FONT_FAMILY`), with another ascent.
  Without a line height it took the body's (3 to 7 pt off). It holds the `FontId` and
  an optional line height now.
- The wheel events that scroll are left in the input: the enlarged view lies over the
  whole window, so its own `ScrollArea` gets them, with egui's smoothing, and the page
  behind does not.

## Architecture

- `LightboxState::wheel_scrolls`, set in `render_lightbox` from `fitting_zoom` and the
  zoom now, read in `raw_input_hook`; `tall_picture_scroll` for the keys.
- `glue::BodyRow { font, line_height: Option<f32>, valign }`.
