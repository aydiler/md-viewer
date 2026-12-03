# Feature: Zoom keeps the reading position

**Status:** ✅ Complete
**Branch:** `feature/zoom-anchor`
**Date:** 2026-12-03

## Summary

Issue #375: zooming (Ctrl++ / Ctrl+-, Ctrl+wheel, View → Zoom) moved the reader to other text. egui's zoom factor
changes the size of a point, so the pane gets shorter and narrower in points, every paragraph rewraps, and the scroll
offset, kept in points, now lands elsewhere. On Xvfb with a 120-section document, reading Section 46 at the middle of
the pane, five zoom-ins and three zoom-outs ended at Section 16. Now the text at the middle of the pane stays there:
the same run keeps Section 46 at the middle after every step.

The issue also proposes other options (no wrapping when zoomed, sideways scrolling, page edges). They are a separate
design question; this is the core: zoom tracks the reading position.

## Architecture

- `MarkdownApp::set_zoom(zoom)`: every document zoom change goes through it (the Ctrl key steps and reset, Ctrl+wheel,
  deferred to after the input closure as `wheel_zoom`, and the three View menu items). Before setting `zoom_level` it
  gives each tab a `pending_zoom_anchor` from `Tab::zoom_anchor(zoom)`.
- `Tab::zoom_anchor`: the measured unit at the middle of the pane (`CommonMarkCache::measured_units` at
  `scroll_offset + last_viewport_height / 2`, picked by `middle_unit`) as `ZoomAnchor { source, into, zoom }`: its
  source byte, how far the middle is into it, and the zoom the anchor waits for. None in Edit mode (the editor scrolls
  on its own), at the very top (the top stays) or while End is followed (`ScrollAnchor::End` stays). A step while one
  waits keeps the waiting anchor's text and takes the new zoom.
- `Tab::apply_zoom_anchor(zoom_factor, pane_height)`, called before `take_scroll_requests` in `render_tab_content`:
  once `ctx.zoom_factor()` equals the anchor's zoom (eframe applies a zoom a frame later), it sets the reload anchor
  `ScrollAnchor::Source { source, delta: into - pane_height / 2 }` (`zoom_scroll_anchor`), the path live reload and
  leaving Edit mode take. Set then, the anchor is fresh under the new layout signature, which the renderer would
  release an older one for, and the pane height is the new one.
- The image view's zoom is its own (`LightboxState::zoom`) and unchanged.

## Key Discoveries

- A source anchor's `delta` is how far the pane's top is below the unit's top, so the middle takes half the pane off
  and is negative near the top of a unit.
- The units are mostly wrapped rows (devlog 167), so after a zoom the byte that started the middle row is inside a row
  that starts earlier: the paragraph rewrapped. A test comparing row starts fails although the same line is at the
  middle; the app test asks for the row holding the byte to be within a line of the middle instead. Each step anchors
  the row at the middle anew, at a new width, so over several steps it may move by up to a line.

## Tests

- `the_unit_at_the_middle_of_the_pane_and_how_far_into_it`, `a_zoom_anchor_puts_its_point_at_the_middle_of_the_new_pane`.
- `a_zoom_step_at_the_top_or_in_edit_mode_has_no_anchor`.
- `a_zoom_step_keeps_the_text_at_the_middle_of_the_pane`: zooms 1.5, 2, 1.25, 1 through passes whose screen is given
  in points at the zoom in effect, as eframe does. With `apply_zoom_anchor` setting no anchor it fails at zoom 2.
- Xvfb: 1200 × 850 window, a 120-section document paged to Section 46, Ctrl+= five times and Ctrl+- three times:
  Section 46 stays at the pane's middle on the branch, and drifts to Section 16 on main.

## Future Improvements

- The other options of #375: no wrapping when zoomed in, with sideways scrolling.
