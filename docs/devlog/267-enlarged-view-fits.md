# Feature: The enlarged view opens fitted to the window

**Status:** ✅ Complete
**Branch:** `fix/enlarged-view-fits`
**Date:** 2026-12-24

## Summary

A click on a wide diagram or picture showed it at 100 %, cut off at the sides. It
opens as large as the window allows now, never enlarged, and stays fitted while the
window changes.

## Behaviour

- The view covers the whole window. Over the document alone, between the sidebars, a
  wide picture had no more room than on the page, and at 760 pt a little less.
- `fitting_zoom`: the picture whole. A diagram that would come out smaller than on
  the page, and an image that would be under half as wide, fit the width only and
  start at their top. A picture that can be dragged shows the grab cursor.
- A double-click goes to 100 % where the pointer is, and back. Ctrl+0 fits it again.
- Ctrl++ / Ctrl+- keep the middle of the view; before, the picture's place slid.
- The backdrop is darker, as it lies over the bars and lists as well, and the close
  button has a ground of its own.

## Key Discoveries

- egui counts a double-click across widgets: when a reader double-clicks a picture on
  the page, the first click opens the view and the second is `double_clicked()` in
  it. `LightboxState::was_clicked` keeps that one from zooming or closing.
- The zoom can change outside `render_lightbox` (keys, the window's size), so the
  offset is computed from the zoom the last frame drew (`drawn_zoom`).
- `Bench::settle` takes 0.4 s of egui time, longer than a double-click may.

## Architecture

- `LightboxState`: `fitted`, `drawn_zoom`, `zoom_at_pointer`, `was_clicked`; `show`,
  `picture_area`, `zoom_by`, `toggle_fit`. `fitting_zoom` in `src/main.rs`.
- Window check: screens "image view" and "image view tall". It found the text
  "Rendering diagram…" too faint; it takes the weak text colour now.

## Limits

- A very long picture is moved by dragging: the wheel zooms. (Changed in devlog 268.)
